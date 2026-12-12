//! Interfaz moderna oscura sin barra blanca del SO:
//! - Barra superior oscura propia con botones vectoriales: minimizar, maximizar/restaurar y cerrar.
//! - Arrastrar ventana desde la barra o el fondo; redimensionar desde la esquina inferior derecha.
//! - Tipografía Segoe UI (Windows) / Sans (Linux), tarjetas con barras de progreso y gráfica viva.
//! - Mínimo consumo: 100% CPU (0 GPU), 1 s visible / 5 s minimizada, sin redibujar si nada cambió.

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

struct EstadoUi {
    ventana: Window,
    lienzo: Frame,
    vista: Rc<RefCell<VistaDatos>>,
    sensores: MonitorSensores,
    bandeja: Bandeja,
    contador_ticks: u64,
    bateria_cache: InfoBateria,
    tiene_bateria_cache: bool,
    ultimo_tooltip: String,
    // Caché por valor redondeado (evita format! y redraw cuando nada visible cambió).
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
    fn tick(&mut self) -> f64 {
        self.procesar_bandeja();
        if self.cerrando {
            return INTERVALO_VISIBLE_SEG;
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
        {
            let mut v = self.vista.borrow_mut();
            v.historial.agregar(ghz);

            if !oculta {
                // La gráfica siempre avanza 1 punto por segundo al estar visible.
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

        if cambio_visual {
            self.lienzo.redraw();
        }

        // Actualiza el tooltip de bandeja solo cuando la ventana está oculta (evita IPC con Explorer).
        if oculta {
            self.actualizar_tooltip(ghz, uso_cpu, temp_c, ram);
        }

        if oculta {
            INTERVALO_OCULTO_SEG
        } else {
            INTERVALO_VISIBLE_SEG
        }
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

    fn procesar_bandeja(&mut self) {
        self.acciones_buf.clear();
        self.bandeja.recoger_acciones(&mut self.acciones_buf);

        for i in 0..self.acciones_buf.len() {
            match self.acciones_buf[i] {
                AccionBandeja::Mostrar => self.mostrar_ventana(),
                AccionBandeja::AlternarVisible => {
                    if self.ventana.shown() && self.ventana.visible() {
                        self.minimizar_ventana();
                    } else {
                        self.mostrar_ventana();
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
                        self.cerrar();
                        return;
                    }
                }
                AccionBandeja::Salir => {
                    self.cerrar();
                    return;
                }
            }
        }
    }

    fn minimizar_ventana(&mut self) {
        self.ventana.hide();
    }

    fn mostrar_ventana(&mut self) {
        self.ventana.show();
        self.lienzo.redraw();
    }

    fn alternar_maximizar(&mut self) {
        let ya_max = self.vista.borrow().maximizada;
        if ya_max {
            let (x, y, w, h) = self.rect_normal;
            self.vista.borrow_mut().maximizada = false;
            self.ventana.resize(x, y, w, h);
            poner_siempre_encima(&self.ventana, true);
        } else {
            self.rect_normal = (
                self.ventana.x(),
                self.ventana.y(),
                self.ventana.w(),
                self.ventana.h(),
            );
            let pantalla = app::screen_num(
                self.ventana.x() + self.ventana.w() / 2,
                self.ventana.y() + self.ventana.h() / 2,
            );
            let (wx, wy, ww, wh) = app::screen_work_area(pantalla);
            self.vista.borrow_mut().maximizada = true;
            poner_siempre_encima(&self.ventana, false);
            self.ventana.resize(wx, wy, ww, wh);
        }
        self.lienzo.redraw();
    }

    fn cerrar(&mut self) {
        self.cerrando = true;
        self.bandeja.ocultar();
        self.ventana.hide();
        app::quit();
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
    let aplicacion = app::App::default();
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
        let v = vista_draw.borrow();
        dibujar_todo(f.w(), f.h(), &v);
    });

    let bandeja = Bandeja::crear(sistema::autoarranque_activado());
    let rect_inicial = (ventana.x(), ventana.y(), ventana.w(), ventana.h());

    let estado = Rc::new(RefCell::new(EstadoUi {
        ventana: ventana.clone(),
        lienzo: lienzo.clone(),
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

    // Eventos de ratón: botones de barra, doble clic para maximizar, arrastre y redimensionar.
    let estado_ev = Rc::clone(&estado);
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
                {
                    let mut st = estado_ev.borrow_mut();
                    let es_esquina = {
                        let mut v = st.vista.borrow_mut();
                        if v.hover_boton != nuevo_hover {
                            v.hover_boton = nuevo_hover;
                            cambio = true;
                        }
                        esta_en_esquina_redimension(mx, my, w, h, v.maximizada)
                    };
                    st.ventana.set_cursor(if es_esquina {
                        Cursor::NWSE
                    } else if nuevo_hover != BotonBarra::Ninguno {
                        Cursor::Hand
                    } else {
                        Cursor::Default
                    });
                }
                if cambio {
                    f.redraw();
                }
                true
            }
            Event::Leave => {
                let mut cambio = false;
                {
                    let mut st = estado_ev.borrow_mut();
                    {
                        let mut v = st.vista.borrow_mut();
                        if v.hover_boton != BotonBarra::Ninguno {
                            v.hover_boton = BotonBarra::Ninguno;
                            cambio = true;
                        }
                    }
                    st.ventana.set_cursor(Cursor::Default);
                }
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
                        estado_ev.borrow_mut().minimizar_ventana();
                        return true;
                    }
                    BotonBarra::Maximizar => {
                        estado_ev.borrow_mut().alternar_maximizar();
                        return true;
                    }
                    BotonBarra::Cerrar => {
                        estado_ev.borrow_mut().cerrar();
                        return true;
                    }
                    BotonBarra::Ninguno => {}
                }

                // Doble clic en la barra superior alterna maximizar/restaurar
                if my <= ALTO_BARRA_TITULO && app::event_clicks() {
                    estado_ev.borrow_mut().alternar_maximizar();
                    return true;
                }

                let (maximizada, win_x, win_y) = {
                    let st = estado_ev.borrow();
                    let m = st.vista.borrow().maximizada;
                    (m, st.ventana.x(), st.ventana.y())
                };

                if esta_en_esquina_redimension(mx, my, w, h, maximizada) {
                    modo_arrastre = ModoArrastre::Redimensionar {
                        inicio_x: app::event_x_root(),
                        inicio_y: app::event_y_root(),
                        inicio_w: w,
                        inicio_h: h,
                    };
                } else if !maximizada {
                    modo_arrastre = ModoArrastre::Mover {
                        offset_x: app::event_x_root() - win_x,
                        offset_y: app::event_y_root() - win_y,
                    };
                }
                true
            }
            Event::Drag => {
                match modo_arrastre {
                    ModoArrastre::Mover { offset_x, offset_y } => {
                        let nx = app::event_x_root() - offset_x;
                        let ny = app::event_y_root() - offset_y;
                        estado_ev.borrow_mut().ventana.set_pos(nx, ny);
                    }
                    ModoArrastre::Redimensionar {
                        inicio_x,
                        inicio_y,
                        inicio_w,
                        inicio_h,
                    } => {
                        let nw = (inicio_w + (app::event_x_root() - inicio_x)).max(ANCHO_MINIMO);
                        let nh = (inicio_h + (app::event_y_root() - inicio_y)).max(ALTO_MINIMO);
                        let mut st = estado_ev.borrow_mut();
                        let (vx, vy) = (st.ventana.x(), st.ventana.y());
                        st.ventana.resize(vx, vy, nw, nh);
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
    ventana.set_callback(move |_| {
        if let Ok(mut st) = estado_cerrar.try_borrow_mut() {
            st.cerrar();
        } else {
            app::quit();
        }
    });

    // Primera lectura inmediata
    let intervalo_inicial = estado.borrow_mut().tick();

    // Timer adaptativo: 1 s visible, 5 s minimizada/oculta.
    let estado_tick = Rc::clone(&estado);
    app::add_timeout3(intervalo_inicial, move |handle| {
        let mut st = estado_tick.borrow_mut();
        let siguiente = st.tick();
        if !st.cerrando {
            app::repeat_timeout3(siguiente, handle);
        }
    });

    // Bucle guiado por eventos (0 polling): `app::awake()` despierta al instante
    // cuando llega un clic o menú desde la bandeja del sistema.
    while aplicacion.wait() {
        if let Ok(mut st) = estado.try_borrow_mut() {
            st.procesar_bandeja();
            if st.cerrando {
                break;
            }
        }
    }
}
