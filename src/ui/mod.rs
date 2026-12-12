//! Interfaz minimalista oscura sin barra del SO:
//! - Controles discretos (`─ □ ×`) en la esquina superior derecha; arrastre nativo multi-DPI en Windows.
//! - Bucle de eventos resistente a ocultar en bandeja (`app::wait_for`) y sin re-entradas de `RefCell`.
//! - Mínimo consumo: 100% CPU (0 GPU), 1 s visible / 5 s minimizada, 0 polling de bandeja.

mod bandeja;
mod dibujo;
mod grafica;

use std::cell::RefCell;
use std::rc::Rc;

use fltk::app;
use fltk::enums::{Color, Cursor, Event, Font, FrameType};
use fltk::frame::Frame;
use fltk::prelude::*;
use fltk::window::Window;

use crate::config::{
    ALTO_BARRA_TITULO, ALTO_INICIAL, ALTO_MINIMO, ANCHO_INICIAL, ANCHO_MINIMO,
    CADA_CUANTOS_TICKS_BATERIA, COLOR_FONDO, INTERVALO_OCULTO_SEG, INTERVALO_VISIBLE_SEG,
    LONGITUD_MAXIMA_TOOLTIP, NOMBRE_APP,
};
use crate::sensores::{InfoBateria, InfoRam, MonitorSensores};
use crate::sistema;

use bandeja::{AccionBandeja, Bandeja};
use dibujo::{
    detectar_boton_barra, dibujar_todo, esta_en_esquina_redimension, BotonBarra, VistaDatos,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModoArrastre {
    Ninguno,
    #[cfg(not(windows))]
    Mover {
        offset_x: i32,
        offset_y: i32,
    },
    Redimensionar {
        inicio_x: i32,
        inicio_y: i32,
        inicio_w: i32,
        inicio_h: i32,
    },
}

enum OperacionVentana {
    Ninguna,
    Ocultar,
    Mostrar {
        encima: bool,
    },
    Redimensionar {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        encima: bool,
    },
    Cerrar,
}

struct EstadoUi {
    ventana: Window,
    vista: Rc<RefCell<VistaDatos>>,
    sensores: MonitorSensores,
    bandeja: Bandeja,
    contador_ticks: u64,
    bateria_cache: InfoBateria,
    tiene_bateria_cache: bool,
    ultimo_tooltip: String,
    // Caché por valor redondeado (evita format! cuando nada visible cambió).
    ultimo_ghz_100: Option<i32>,
    ultimo_uso_int: Option<i32>,
    ultima_temp_int: Option<Option<i32>>,
    ultima_ram_key: Option<(bool, i32, i32, i32)>,
    ultima_bat_key: Option<InfoBateria>,
    acciones_buf: Vec<AccionBandeja>,
    // Geometría previa antes de maximizar para restaurar exactamente donde estaba.
    rect_normal: (i32, i32, i32, i32),
    cerrando: bool,
}

impl EstadoUi {
    fn tick(&mut self) -> (f64, bool, OperacionVentana) {
        let op_bandeja = self.recoger_operacion_bandeja();
        if self.cerrando {
            return (INTERVALO_VISIBLE_SEG, false, op_bandeja);
        }

        let oculta = !self.ventana.shown() || !self.ventana.visible();
        self.contador_ticks = self.contador_ticks.wrapping_add(1);

        let ghz = self.sensores.leer_ghz();
        let uso_cpu = self.sensores.leer_uso_cpu();
        let temp_c = self.sensores.leer_temperatura_c();
        let ram = self.sensores.leer_ram();

        if !self.tiene_bateria_cache
            || self
                .contador_ticks
                .is_multiple_of(CADA_CUANTOS_TICKS_BATERIA)
        {
            self.bateria_cache = self.sensores.leer_bateria();
            self.tiene_bateria_cache = true;
        }
        let bateria = self.bateria_cache;

        let mut cambio_visual = false;
        if let Ok(mut v) = self.vista.try_borrow_mut() {
            v.historial.agregar(ghz);

            if !oculta {
                cambio_visual = true;

                let ghz_100 = (ghz * 100.0).round() as i32;
                if self.ultimo_ghz_100 != Some(ghz_100) {
                    v.ghz_txt = format!("{ghz:.2}");
                    self.ultimo_ghz_100 = Some(ghz_100);
                }

                let uso_int = uso_cpu.round() as i32;
                if self.ultimo_uso_int != Some(uso_int) {
                    v.uso_pct = uso_cpu;
                    v.uso_txt = format!("{uso_int}%");
                    self.ultimo_uso_int = Some(uso_int);
                }

                let temp_int = temp_c.map(|t| t.round() as i32);
                if self.ultima_temp_int != Some(temp_int) {
                    v.temp_c = temp_c;
                    v.temp_txt = match temp_int {
                        Some(t) => format!("{t} °C"),
                        None => "-- °C".to_string(),
                    };
                    self.ultima_temp_int = Some(temp_int);
                }

                let ram_key = (
                    ram.tiene_datos,
                    ram.porcentaje.round() as i32,
                    (ram.usada_gb * 10.0).round() as i32,
                    (ram.total_gb * 10.0).round() as i32,
                );
                if self.ultima_ram_key != Some(ram_key) {
                    v.ram = ram;
                    if ram.tiene_datos {
                        v.ram_pct_txt = format!("{:.0}%", ram.porcentaje);
                        v.ram_detalle_txt = format!("{:.1} / {:.1} GB", ram.usada_gb, ram.total_gb);
                    } else {
                        v.ram_pct_txt = "--".to_string();
                        v.ram_detalle_txt.clear();
                    }
                    self.ultima_ram_key = Some(ram_key);
                }

                if self.ultima_bat_key != Some(bateria) {
                    v.bateria = bateria;
                    if !bateria.tiene_bateria {
                        v.bat_pct_txt = "AC".to_string();
                        v.bat_detalle_txt.clear();
                    } else if bateria.esta_cargando {
                        v.bat_pct_txt = format!("{}%", bateria.porcentaje);
                        v.bat_detalle_txt = "Cargando".to_string();
                    } else {
                        v.bat_pct_txt = format!("{}%", bateria.porcentaje);
                        v.bat_detalle_txt.clear();
                    }
                    self.ultima_bat_key = Some(bateria);
                }
            }
        }

        // Actualiza el tooltip de bandeja solo cuando la ventana está oculta (evita IPC con Explorer).
        if oculta {
            self.actualizar_tooltip(ghz, uso_cpu, temp_c, ram);
        }

        let siguiente = if oculta {
            INTERVALO_OCULTO_SEG
        } else {
            INTERVALO_VISIBLE_SEG
        };
        (siguiente, cambio_visual, op_bandeja)
    }

    fn actualizar_tooltip(&mut self, ghz: f64, uso_cpu: f64, temp_c: Option<f64>, ram: InfoRam) {
        let txt_temp = match temp_c {
            Some(t) => format!("{t:.0}°C"),
            None => "--°C".to_string(),
        };
        let txt_ram = if ram.tiene_datos {
            format!("RAM {:.0}%", ram.porcentaje)
        } else {
            "RAM --".to_string()
        };
        let mut tooltip = format!("{ghz:.1} GHz | {uso_cpu:.0}% | {txt_temp} | {txt_ram}");
        if tooltip.chars().count() > LONGITUD_MAXIMA_TOOLTIP {
            tooltip = tooltip.chars().take(LONGITUD_MAXIMA_TOOLTIP).collect();
        }
        if tooltip != self.ultimo_tooltip {
            self.bandeja.actualizar_tooltip(&tooltip);
            self.ultimo_tooltip = tooltip;
        }
    }

    fn recoger_operacion_bandeja(&mut self) -> OperacionVentana {
        self.acciones_buf.clear();
        self.bandeja.recoger_acciones(&mut self.acciones_buf);

        let mut op = OperacionVentana::Ninguna;
        for i in 0..self.acciones_buf.len() {
            match self.acciones_buf[i] {
                AccionBandeja::Mostrar => {
                    let max = self
                        .vista
                        .try_borrow()
                        .map(|v| v.maximizada)
                        .unwrap_or(false);
                    op = OperacionVentana::Mostrar { encima: !max };
                }
                AccionBandeja::AlternarVisible => {
                    if self.ventana.shown() && self.ventana.visible() {
                        op = OperacionVentana::Ocultar;
                    } else {
                        let max = self
                            .vista
                            .try_borrow()
                            .map(|v| v.maximizada)
                            .unwrap_or(false);
                        op = OperacionVentana::Mostrar { encima: !max };
                    }
                }
                AccionBandeja::AlternarAutoarranque => {
                    if sistema::autoarranque_activado() {
                        sistema::desactivar_autoarranque();
                    } else {
                        sistema::activar_autoarranque();
                    }
                    self.bandeja
                        .sincronizar_autoarranque(sistema::autoarranque_activado());
                }
                AccionBandeja::ReiniciarComoAdmin => {
                    if sistema::relanzar_como_administrador() {
                        return self.marcar_cerrar();
                    }
                }
                AccionBandeja::Salir => {
                    return self.marcar_cerrar();
                }
            }
        }
        op
    }

    fn preparar_alternar_maximizar(&mut self) -> OperacionVentana {
        let ya_max = self
            .vista
            .try_borrow()
            .map(|v| v.maximizada)
            .unwrap_or(false);
        if ya_max {
            let (x, y, w, h) = self.rect_normal;
            if let Ok(mut v) = self.vista.try_borrow_mut() {
                v.maximizada = false;
            }
            OperacionVentana::Redimensionar {
                x,
                y,
                w: w.max(ANCHO_MINIMO),
                h: h.max(ALTO_MINIMO),
                encima: true,
            }
        } else {
            let cur_w = self.ventana.w().max(ANCHO_MINIMO);
            let cur_h = self.ventana.h().max(ALTO_MINIMO);
            self.rect_normal = (self.ventana.x(), self.ventana.y(), cur_w, cur_h);
            let pantalla =
                app::screen_num(self.ventana.x() + cur_w / 2, self.ventana.y() + cur_h / 2);
            let (wx, wy, ww, wh) = app::screen_work_area(pantalla);
            if let Ok(mut v) = self.vista.try_borrow_mut() {
                v.maximizada = true;
            }
            OperacionVentana::Redimensionar {
                x: wx,
                y: wy,
                w: ww.max(ANCHO_MINIMO),
                h: wh.max(ALTO_MINIMO),
                encima: false,
            }
        }
    }

    fn marcar_cerrar(&mut self) -> OperacionVentana {
        self.cerrando = true;
        self.bandeja.ocultar();
        OperacionVentana::Cerrar
    }
}

/// Ejecuta mutaciones de ventana **fuera** del préstamo mutable de `EstadoUi`
/// para evitar pánicos por re-entrada cuando Windows despacha mensajes sincrónicos.
fn aplicar_operacion_ventana(ventana: &mut Window, lienzo: &mut Frame, op: OperacionVentana) {
    match op {
        OperacionVentana::Ninguna => {}
        OperacionVentana::Ocultar => {
            ventana.hide();
        }
        OperacionVentana::Mostrar { encima } => {
            ventana.show();
            asegurar_geometria_valida(ventana, lienzo);
            poner_siempre_encima(ventana, encima);
            lienzo.redraw();
        }
        OperacionVentana::Redimensionar { x, y, w, h, encima } => {
            poner_siempre_encima(ventana, encima);
            ventana.resize(x, y, w, h);
            asegurar_geometria_valida(ventana, lienzo);
            lienzo.redraw();
        }
        OperacionVentana::Cerrar => {
            ventana.hide();
            app::program_should_quit(true);
            app::awake();
        }
    }
}

/// Protege contra tamaños colapsados, recorte por cambio de DPI entre monitores
/// y desincronización del lienzo respecto al `HWND` físico.
fn asegurar_geometria_valida(ventana: &mut Window, lienzo: &mut Frame) {
    if !ventana.shown() || !ventana.visible() {
        return;
    }

    let vw = ventana.w();
    let vh = ventana.h();
    if vw < ANCHO_MINIMO || vh < ALTO_MINIMO {
        ventana.set_size(vw.max(ANCHO_MINIMO), vh.max(ALTO_MINIMO));
    }

    #[cfg(windows)]
    sincronizar_hwnd_dpi(ventana);

    let nw = ventana.w();
    let nh = ventana.h();
    if lienzo.x() != 0 || lienzo.y() != 0 || lienzo.w() != nw || lienzo.h() != nh {
        lienzo.resize(0, 0, nw, nh);
    }
}

/// En Windows, una ventana sin bordes (`WS_POPUP`) en FLTK puede cambiar de escala al pasar
/// a otro monitor sin que `WM_DPICHANGED` se aplique ni que `Fl_Double_Window::resize()`
/// destruya su backbuffer offscreen (`other_xid`), recortando el 25% derecho e inferior.
/// Esta función detecta cualquier cambio de escala o desfase del `HWND` físico y fuerza la
/// recreación limpia del backbuffer y del tamaño físico del `HWND`.
#[cfg(windows)]
fn sincronizar_hwnd_dpi(ventana: &mut Window) {
    use std::sync::atomic::{AtomicI32, Ordering};
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowLongW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOZORDER, WS_EX_TOPMOST,
    };

    static ULTIMA_ESCALA_X100: AtomicI32 = AtomicI32::new(0);

    let escala = app::screen_scale(ventana.screen_num());
    if !escala.is_finite() || escala <= 0.1 {
        return;
    }

    let w = ventana.w();
    let h = ventana.h();
    let esperado_w = ((w as f32) * escala).round() as i32;
    let esperado_h = ((h as f32) * escala).round() as i32;
    if esperado_w <= 0 || esperado_h <= 0 {
        return;
    }

    let hwnd = ventana.raw_handle() as _;
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `ventana` está visible y `raw_handle()` devuelve su `HWND` válido.
    let ok = unsafe { GetClientRect(hwnd, &mut rect) != 0 };
    if !ok {
        return;
    }
    let fis_w = rect.right - rect.left;
    let fis_h = rect.bottom - rect.top;

    let escala_x100 = (escala * 100.0).round() as i32;
    let prev_escala_x100 = ULTIMA_ESCALA_X100.swap(escala_x100, Ordering::Relaxed);
    let cambio_escala = prev_escala_x100 != escala_x100;
    let desfase_hwnd = (fis_w - esperado_w).abs() > 2 || (fis_h - esperado_h).abs() > 2;

    if cambio_escala || desfase_hwnd {
        // Recordar si estaba siempre encima porque `set_size` en FLTK puede limpiar `WS_EX_TOPMOST`.
        // SAFETY: `hwnd` es el handle válido de la ventana visible.
        let era_topmost =
            unsafe { (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST) != 0 };

        // `Fl_Double_Window::resize` solo libera `other_xid` cuando `ow < w() || oh < h()`.
        // Incrementar temporalmente +1 px y restaurar obliga a FLTK a recrear el backbuffer
        // al tamaño físico real del nuevo DPI.
        ventana.set_size(w + 1, h + 1);
        ventana.set_size(w, h);

        let (z_order, z_flags) = if era_topmost {
            (HWND_TOPMOST, SWP_NOMOVE | SWP_NOACTIVATE)
        } else {
            (
                std::ptr::null_mut(),
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        // SAFETY: Redimensiona el tamaño físico del `HWND` preservando `TOPMOST` sin robar foco.
        unsafe {
            SetWindowPos(hwnd, z_order, 0, 0, esperado_w, esperado_h, z_flags);
        }
        ventana.redraw();
    }
}

#[cfg(windows)]
fn iniciar_arrastre_nativo(ventana: &Window, hit_test: u32) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_NCLBUTTONDOWN};
    let hwnd = ventana.raw_handle() as _;
    // SAFETY: `ventana` está creada y visible, por lo que `raw_handle()` devuelve su `HWND` válido.
    // Llamar esto sin préstamos activos de `RefCell` permite a DWM gestionar el arrastre y
    // los cambios de DPI multi-monitor de forma completamente nativa.
    unsafe {
        ReleaseCapture();
        SendMessageW(hwnd, WM_NCLBUTTONDOWN, hit_test as usize, 0);
    }
}

fn poner_siempre_encima(ventana: &Window, encima: bool) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        };
        let hwnd = ventana.raw_handle() as _;
        let z = if encima { HWND_TOPMOST } else { HWND_NOTOPMOST };
        // SAFETY: `ventana` ya fue mostrada (`show()`), por lo que `raw_handle()` devuelve un `HWND` válido.
        unsafe {
            SetWindowPos(
                hwnd,
                z,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (ventana, encima);
    }
}

fn configurar_fuentes() {
    #[cfg(windows)]
    {
        Font::set_font(Font::Helvetica, " Segoe UI");
        Font::set_font(Font::HelveticaBold, "BSegoe UI");
    }
    #[cfg(target_os = "linux")]
    {
        Font::set_font(Font::Helvetica, " Sans");
        Font::set_font(Font::HelveticaBold, "BSans");
    }
}

pub fn ejecutar() {
    let _aplicacion = app::App::default();
    configurar_fuentes();

    let mut ventana = Window::default()
        .with_size(ANCHO_INICIAL, ALTO_INICIAL)
        .center_screen()
        .with_label(NOMBRE_APP);
    ventana.set_border(false);
    ventana.set_color(Color::from_hex(COLOR_FONDO));
    ventana.make_resizable(true);
    ventana.size_range(ANCHO_MINIMO, ALTO_MINIMO, 0, 0);

    let mut lienzo = Frame::new(0, 0, ANCHO_INICIAL, ALTO_INICIAL, None);
    lienzo.set_frame(FrameType::FlatBox);
    lienzo.set_color(Color::from_hex(COLOR_FONDO));

    ventana.resizable(&lienzo);
    ventana.end();
    ventana.show();
    poner_siempre_encima(&ventana, true);

    let sensores = MonitorSensores::nuevo();
    let vista = Rc::new(RefCell::new(VistaDatos::nueva(
        sensores.detalle_temperatura(),
    )));
    let vista_draw = Rc::clone(&vista);
    lienzo.draw(move |f| {
        if let Ok(v) = vista_draw.try_borrow() {
            dibujar_todo(f.w(), f.h(), &v);
        }
    });

    let bandeja = Bandeja::crear(sistema::autoarranque_activado());
    let rect_inicial = (ventana.x(), ventana.y(), ventana.w(), ventana.h());

    let estado = Rc::new(RefCell::new(EstadoUi {
        ventana: ventana.clone(),
        vista: Rc::clone(&vista),
        sensores,
        bandeja,
        contador_ticks: 0,
        bateria_cache: InfoBateria::sin_bateria(),
        tiene_bateria_cache: false,
        ultimo_tooltip: String::new(),
        ultimo_ghz_100: None,
        ultimo_uso_int: None,
        ultima_temp_int: None,
        ultima_ram_key: None,
        ultima_bat_key: None,
        acciones_buf: Vec::with_capacity(4),
        rect_normal: rect_inicial,
        cerrando: false,
    }));

    // Eventos de ratón: controles discretos, doble clic para maximizar y arrastre/redimensionado.
    let estado_ev = Rc::clone(&estado);
    let mut win_ev = ventana.clone();
    let mut lienzo_ev = lienzo.clone();
    let mut modo_arrastre = ModoArrastre::Ninguno;

    lienzo.handle(move |f, ev| {
        let mx = app::event_x();
        let my = app::event_y();
        let w = f.w();
        let h = f.h();

        match ev {
            Event::Enter => true,
            Event::Move => {
                let nuevo_hover = detectar_boton_barra(mx, my, w);
                let mut cambio = false;
                let mut cursor = Cursor::Default;
                if let Ok(st) = estado_ev.try_borrow() {
                    if let Ok(mut v) = st.vista.try_borrow_mut() {
                        if v.hover_boton != nuevo_hover {
                            v.hover_boton = nuevo_hover;
                            cambio = true;
                        }
                        let es_esquina = esta_en_esquina_redimension(mx, my, w, h, v.maximizada);
                        cursor = if es_esquina {
                            Cursor::NWSE
                        } else if nuevo_hover != BotonBarra::Ninguno {
                            Cursor::Hand
                        } else {
                            Cursor::Default
                        };
                    }
                }
                win_ev.set_cursor(cursor);
                if cambio {
                    f.redraw();
                }
                true
            }
            Event::Leave => {
                let mut cambio = false;
                if let Ok(st) = estado_ev.try_borrow() {
                    if let Ok(mut v) = st.vista.try_borrow_mut() {
                        if v.hover_boton != BotonBarra::Ninguno {
                            v.hover_boton = BotonBarra::Ninguno;
                            cambio = true;
                        }
                    }
                }
                win_ev.set_cursor(Cursor::Default);
                if cambio {
                    f.redraw();
                }
                true
            }
            Event::Push => {
                if app::event_button() != 1 {
                    return false;
                }
                let boton = detectar_boton_barra(mx, my, w);
                match boton {
                    BotonBarra::Minimizar => {
                        aplicar_operacion_ventana(
                            &mut win_ev,
                            &mut lienzo_ev,
                            OperacionVentana::Ocultar,
                        );
                        return true;
                    }
                    BotonBarra::Maximizar => {
                        let op = estado_ev
                            .try_borrow_mut()
                            .map(|mut st| st.preparar_alternar_maximizar())
                            .unwrap_or(OperacionVentana::Ninguna);
                        aplicar_operacion_ventana(&mut win_ev, &mut lienzo_ev, op);
                        return true;
                    }
                    BotonBarra::Cerrar => {
                        let op = estado_ev
                            .try_borrow_mut()
                            .map(|mut st| st.marcar_cerrar())
                            .unwrap_or(OperacionVentana::Cerrar);
                        aplicar_operacion_ventana(&mut win_ev, &mut lienzo_ev, op);
                        return true;
                    }
                    BotonBarra::Ninguno => {}
                }

                // Doble clic en la franja superior alterna maximizar/restaurar
                if my <= ALTO_BARRA_TITULO && app::event_clicks() {
                    let op = estado_ev
                        .try_borrow_mut()
                        .map(|mut st| st.preparar_alternar_maximizar())
                        .unwrap_or(OperacionVentana::Ninguna);
                    aplicar_operacion_ventana(&mut win_ev, &mut lienzo_ev, op);
                    return true;
                }

                let maximizada = estado_ev
                    .try_borrow()
                    .ok()
                    .and_then(|st| st.vista.try_borrow().ok().map(|v| v.maximizada))
                    .unwrap_or(false);

                if esta_en_esquina_redimension(mx, my, w, h, maximizada) {
                    modo_arrastre = ModoArrastre::Redimensionar {
                        inicio_x: app::event_x_root(),
                        inicio_y: app::event_y_root(),
                        inicio_w: w.max(ANCHO_MINIMO),
                        inicio_h: h.max(ALTO_MINIMO),
                    };
                } else if !maximizada {
                    #[cfg(windows)]
                    {
                        use windows_sys::Win32::UI::WindowsAndMessaging::HTCAPTION;
                        iniciar_arrastre_nativo(&win_ev, HTCAPTION);
                        asegurar_geometria_valida(&mut win_ev, &mut lienzo_ev);
                        lienzo_ev.redraw();
                    }
                    #[cfg(not(windows))]
                    {
                        let (win_x, win_y) = (win_ev.x(), win_ev.y());
                        modo_arrastre = ModoArrastre::Mover {
                            offset_x: app::event_x_root() - win_x,
                            offset_y: app::event_y_root() - win_y,
                        };
                    }
                }
                true
            }
            Event::Drag => {
                match modo_arrastre {
                    #[cfg(not(windows))]
                    ModoArrastre::Mover { offset_x, offset_y } => {
                        let nx = app::event_x_root() - offset_x;
                        let ny = app::event_y_root() - offset_y;
                        win_ev.set_pos(nx, ny);
                    }
                    ModoArrastre::Redimensionar {
                        inicio_x,
                        inicio_y,
                        inicio_w,
                        inicio_h,
                    } => {
                        let nw = (inicio_w + (app::event_x_root() - inicio_x)).max(ANCHO_MINIMO);
                        let nh = (inicio_h + (app::event_y_root() - inicio_y)).max(ALTO_MINIMO);
                        let (vx, vy) = (win_ev.x(), win_ev.y());
                        win_ev.resize(vx, vy, nw, nh);
                        asegurar_geometria_valida(&mut win_ev, &mut lienzo_ev);
                    }
                    ModoArrastre::Ninguno => {}
                }
                true
            }
            Event::Released => {
                modo_arrastre = ModoArrastre::Ninguno;
                true
            }
            _ => false,
        }
    });

    // Alt+F4 o cierre del sistema: termina la app limpiamente.
    let estado_cerrar = Rc::clone(&estado);
    let mut win_cerrar = ventana.clone();
    let mut lienzo_cerrar = lienzo.clone();
    ventana.set_callback(move |_| {
        let op = estado_cerrar
            .try_borrow_mut()
            .map(|mut st| st.marcar_cerrar())
            .unwrap_or(OperacionVentana::Cerrar);
        aplicar_operacion_ventana(&mut win_cerrar, &mut lienzo_cerrar, op);
    });

    // Primera lectura inmediata
    let mut win_loop = ventana.clone();
    let mut lienzo_loop = lienzo.clone();
    let intervalo_inicial = {
        let (sig, redibujar, op) = estado.try_borrow_mut().map(|mut st| st.tick()).unwrap_or((
            INTERVALO_VISIBLE_SEG,
            false,
            OperacionVentana::Ninguna,
        ));
        aplicar_operacion_ventana(&mut win_loop, &mut lienzo_loop, op);
        if redibujar {
            asegurar_geometria_valida(&mut win_loop, &mut lienzo_loop);
            lienzo_loop.redraw();
        }
        sig
    };

    // Timer adaptativo: 1 s visible, 5 s minimizada/oculta.
    let estado_tick = Rc::clone(&estado);
    let mut win_tick = ventana.clone();
    let mut lienzo_tick = lienzo.clone();
    app::add_timeout3(intervalo_inicial, move |handle| {
        let resultado = estado_tick.try_borrow_mut().map(|mut st| {
            let res = st.tick();
            (res, st.cerrando)
        });
        match resultado {
            Ok(((siguiente, redibujar, op), cerrando)) => {
                aplicar_operacion_ventana(&mut win_tick, &mut lienzo_tick, op);
                if redibujar {
                    asegurar_geometria_valida(&mut win_tick, &mut lienzo_tick);
                    lienzo_tick.redraw();
                }
                if !cerrando {
                    app::repeat_timeout3(siguiente, handle);
                }
            }
            Err(_) => {
                // Si el estado está prestado en un evento re-entrante, reintentar en el siguiente tick.
                app::repeat_timeout3(INTERVALO_VISIBLE_SEG, handle);
            }
        }
    });

    // Bucle guiado por eventos con `app::wait_for`: NO termina cuando se oculta la ventana
    // a la bandeja (a diferencia de `App::wait()`/`App::run()`), y duerme a 0% CPU hasta
    // que llega un timer, un evento de ventana o `app::awake()` desde la bandeja.
    loop {
        let _ = app::wait_for(10.0);
        let (op, cerrando) = estado
            .try_borrow_mut()
            .map(|mut st| {
                let op = st.recoger_operacion_bandeja();
                (op, st.cerrando)
            })
            .unwrap_or((OperacionVentana::Ninguna, false));
        aplicar_operacion_ventana(&mut win_loop, &mut lienzo_loop, op);
        if cerrando || app::should_program_quit() {
            break;
        }
    }
}
