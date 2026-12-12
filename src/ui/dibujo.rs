//! HUD flotante ultra-minimalista:
//! - Sin barra de título ni tarjetas ni rejillas: solo los datos esenciales y un sparkline limpio.
//! - Controles discretos (`─ □ ×`) en la esquina superior derecha que se iluminan al pasar el ratón.
//! - Mínimo repintado GDI (0 polígonos complejos, ~1/3 del área de una ventana tradicional).

use fltk::draw;
use fltk::enums::{Color, Font};

use crate::config::{
    ALTO_BARRA_TITULO, ANCHO_BOTON_BARRA, ANCHO_GRIP_REDIMENSION, COLOR_BORDE_VENTANA,
    COLOR_CONTROL_DISCRETO, COLOR_FONDO, COLOR_GRIP_REDIMENSION, COLOR_HOVER_BOTON,
    COLOR_HOVER_CERRAR, COLOR_ROJO, COLOR_SEPARADOR, COLOR_TEXTO, COLOR_TEXTO_SECUNDARIO,
    COLOR_TEXTO_SUAVE, COLOR_VERDE, MARGEN, UMBRAL_BATERIA_BAJA, UMBRAL_CPU_ALTO, UMBRAL_RAM_ALTA,
    UMBRAL_TEMP_ALTA,
};
use crate::sensores::{InfoBateria, InfoRam};

use super::grafica::BufferHistorial;

const ALTO_PIE: i32 = 26;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BotonBarra {
    Ninguno,
    Minimizar,
    Maximizar,
    Cerrar,
}

pub struct VistaDatos {
    pub ghz_txt: String,
    pub uso_pct: f64,
    pub uso_txt: String,
    pub temp_c: Option<f64>,
    pub temp_txt: String,
    pub temp_detalle_txt: &'static str,
    pub ram: InfoRam,
    pub ram_pct_txt: String,
    pub ram_detalle_txt: String,
    pub bateria: InfoBateria,
    pub bat_pct_txt: String,
    pub bat_detalle_txt: String,
    pub historial: BufferHistorial,
    pub maximizada: bool,
    pub hover_boton: BotonBarra,
}

impl VistaDatos {
    pub fn nueva(temp_detalle_txt: &'static str) -> Self {
        Self {
            ghz_txt: "--.--".to_string(),
            uso_pct: 0.0,
            uso_txt: "--%".to_string(),
            temp_c: None,
            temp_txt: "--°C".to_string(),
            temp_detalle_txt,
            ram: InfoRam::sin_datos(),
            ram_pct_txt: "--".to_string(),
            ram_detalle_txt: String::new(),
            bateria: InfoBateria::sin_bateria(),
            bat_pct_txt: "AC".to_string(),
            bat_detalle_txt: String::new(),
            historial: BufferHistorial::nuevo(),
            maximizada: false,
            hover_boton: BotonBarra::Ninguno,
        }
    }
}

pub fn detectar_boton_barra(mx: i32, my: i32, w: i32) -> BotonBarra {
    if !(0..=ALTO_BARRA_TITULO).contains(&my) {
        return BotonBarra::Ninguno;
    }
    let x_cerrar = w - ANCHO_BOTON_BARRA;
    let x_max = x_cerrar - ANCHO_BOTON_BARRA;
    let x_min = x_max - ANCHO_BOTON_BARRA;
    if mx >= x_cerrar && mx < w {
        BotonBarra::Cerrar
    } else if mx >= x_max && mx < x_cerrar {
        BotonBarra::Maximizar
    } else if mx >= x_min && mx < x_max {
        BotonBarra::Minimizar
    } else {
        BotonBarra::Ninguno
    }
}

pub fn esta_en_esquina_redimension(mx: i32, my: i32, w: i32, h: i32, maximizada: bool) -> bool {
    !maximizada && mx >= w - ANCHO_GRIP_REDIMENSION && my >= h - ANCHO_GRIP_REDIMENSION
}

pub fn dibujar_todo(w: i32, h: i32, v: &VistaDatos) {
    // 1) Superficie plana neutra y borde exterior de 1 px
    draw::draw_rect_fill(0, 0, w, h, Color::from_hex(COLOR_FONDO));
    draw::set_draw_color(Color::from_hex(COLOR_BORDE_VENTANA));
    draw::draw_rect(0, 0, w, h);

    // 2) Controles discretos en esquina superior derecha (sin barra de título)
    dibujar_controles_ventana(w, v);

    let grande = w >= 460 && h >= 220;

    // 3) Línea principal: GHz a la izquierda, % CPU · °C a la derecha sobre la misma línea base
    let tam_ghz = if grande { 36 } else { 24 };
    let tam_sec = if grande { 22 } else { 14 };
    let base_hero = if grande { 56 } else { 42 };

    draw::set_font(Font::HelveticaBold, tam_ghz);
    draw::set_draw_color(Color::from_hex(COLOR_TEXTO));
    draw::draw_text(&v.ghz_txt, MARGEN, base_hero);
    let ancho_ghz = draw::width(&v.ghz_txt).ceil() as i32;

    draw::set_font(Font::Helvetica, if grande { 13 } else { 10 });
    draw::set_draw_color(Color::from_hex(COLOR_TEXTO_SUAVE));
    draw::draw_text("GHz", MARGEN + ancho_ghz + 4, base_hero);

    // Derecha: "<uso%> · <temp°C>"
    let color_temp = match v.temp_c {
        Some(t) if t >= UMBRAL_TEMP_ALTA => COLOR_ROJO,
        Some(_) => COLOR_TEXTO_SECUNDARIO,
        None => COLOR_TEXTO_SUAVE,
    };
    let color_uso = if v.uso_pct >= UMBRAL_CPU_ALTO {
        COLOR_ROJO
    } else {
        COLOR_TEXTO_SECUNDARIO
    };

    let mut x_der = w - MARGEN;
    draw::set_font(Font::HelveticaBold, tam_sec);
    let ancho_temp = draw::width(&v.temp_txt).ceil() as i32;
    x_der -= ancho_temp;
    draw::set_draw_color(Color::from_hex(color_temp));
    draw::draw_text(&v.temp_txt, x_der, base_hero);

    draw::set_font(Font::Helvetica, tam_sec);
    let ancho_sep = draw::width("·").ceil() as i32;
    x_der -= ancho_sep + 6;
    draw::set_draw_color(Color::from_hex(COLOR_CONTROL_DISCRETO));
    draw::draw_text("·", x_der, base_hero);

    draw::set_font(Font::HelveticaBold, tam_sec);
    let ancho_uso = draw::width(&v.uso_txt).ceil() as i32;
    x_der -= ancho_uso + 6;
    draw::set_draw_color(Color::from_hex(color_uso));
    draw::draw_text(&v.uso_txt, x_der, base_hero);

    // Si no hay temperatura, mostrar el motivo discreto justo debajo a la derecha
    if v.temp_c.is_none() && !v.temp_detalle_txt.is_empty() {
        draw::set_font(Font::Helvetica, 9);
        let ancho_hint = draw::width(v.temp_detalle_txt).ceil() as i32;
        draw::set_draw_color(Color::from_hex(COLOR_TEXTO_SUAVE));
        draw::draw_text(v.temp_detalle_txt, w - MARGEN - ancho_hint, base_hero + 12);
    }

    // 4) Sparkline sin marco en el espacio central
    let y_pie = h - ALTO_PIE;
    let y_graf = base_hero
        + if v.temp_c.is_none() && !v.temp_detalle_txt.is_empty() {
            16
        } else {
            10
        };
    let h_graf = (y_pie - y_graf - 6).max(12);
    v.historial
        .dibujar(MARGEN, y_graf, w - MARGEN * 2, h_graf, grande);

    // 5) Único separador fino y pie de estado en una sola línea (RAM | Batería)
    draw::set_draw_color(Color::from_hex(COLOR_SEPARADOR));
    draw::draw_line(MARGEN, y_pie, w - MARGEN, y_pie);
    dibujar_pie(w, y_pie, ALTO_PIE, v);

    // 6) Grip sutil de redimensionado
    if !v.maximizada {
        draw::set_draw_color(Color::from_hex(COLOR_GRIP_REDIMENSION));
        draw::draw_line(w - 8, h - 3, w - 3, h - 8);
        draw::draw_line(w - 5, h - 3, w - 3, h - 5);
    }
}

fn dibujar_controles_ventana(w: i32, v: &VistaDatos) {
    let x_cerrar = w - ANCHO_BOTON_BARRA;
    let x_max = x_cerrar - ANCHO_BOTON_BARRA;
    let x_min = x_max - ANCHO_BOTON_BARRA;
    let bh = ALTO_BARRA_TITULO - 1;

    match v.hover_boton {
        BotonBarra::Minimizar => {
            draw::draw_rect_fill(
                x_min,
                1,
                ANCHO_BOTON_BARRA,
                bh,
                Color::from_hex(COLOR_HOVER_BOTON),
            );
        }
        BotonBarra::Maximizar => {
            draw::draw_rect_fill(
                x_max,
                1,
                ANCHO_BOTON_BARRA,
                bh,
                Color::from_hex(COLOR_HOVER_BOTON),
            );
        }
        BotonBarra::Cerrar => {
            draw::draw_rect_fill(
                x_cerrar,
                1,
                ANCHO_BOTON_BARRA - 1,
                bh,
                Color::from_hex(COLOR_HOVER_CERRAR),
            );
        }
        BotonBarra::Ninguno => {}
    }

    let cy = ALTO_BARRA_TITULO / 2;
    draw::set_line_style(draw::LineStyle::Solid, 1);

    // Minimizar (—)
    let cx_min = x_min + ANCHO_BOTON_BARRA / 2;
    draw::set_draw_color(Color::from_hex(if v.hover_boton == BotonBarra::Minimizar {
        COLOR_TEXTO
    } else {
        COLOR_CONTROL_DISCRETO
    }));
    draw::draw_line(cx_min - 3, cy, cx_min + 3, cy);

    // Maximizar (□) / Restaurar (❐)
    let cx_max = x_max + ANCHO_BOTON_BARRA / 2;
    let color_max = if v.hover_boton == BotonBarra::Maximizar {
        COLOR_TEXTO
    } else {
        COLOR_CONTROL_DISCRETO
    };
    draw::set_draw_color(Color::from_hex(color_max));
    if v.maximizada {
        draw::draw_rect(cx_max - 2, cy - 4, 6, 6);
        let fondo_icono = if v.hover_boton == BotonBarra::Maximizar {
            COLOR_HOVER_BOTON
        } else {
            COLOR_FONDO
        };
        draw::draw_rect_fill(cx_max - 4, cy - 2, 6, 6, Color::from_hex(fondo_icono));
        draw::set_draw_color(Color::from_hex(color_max));
        draw::draw_rect(cx_max - 4, cy - 2, 6, 6);
    } else {
        draw::draw_rect(cx_max - 3, cy - 3, 7, 7);
    }

    // Cerrar (×)
    let cx_cerrar = x_cerrar + ANCHO_BOTON_BARRA / 2;
    draw::set_draw_color(Color::from_hex(if v.hover_boton == BotonBarra::Cerrar {
        COLOR_TEXTO
    } else {
        COLOR_CONTROL_DISCRETO
    }));
    draw::draw_line(cx_cerrar - 3, cy - 3, cx_cerrar + 3, cy + 3);
    draw::draw_line(cx_cerrar + 3, cy - 3, cx_cerrar - 3, cy + 3);
    draw::set_line_style(draw::LineStyle::Solid, 0);
}

fn dibujar_pie(w: i32, y: i32, h: i32, v: &VistaDatos) {
    let base_y = y + (h + 8) / 2;

    // Izquierda: "RAM <pct> <gb>"
    let mut x = MARGEN;
    draw::set_font(Font::Helvetica, 10);
    draw::set_draw_color(Color::from_hex(COLOR_TEXTO_SUAVE));
    draw::draw_text("RAM", x, base_y);
    x += draw::width("RAM").ceil() as i32 + 5;

    let color_ram = if v.ram.tiene_datos && v.ram.porcentaje >= UMBRAL_RAM_ALTA {
        COLOR_ROJO
    } else {
        COLOR_TEXTO_SECUNDARIO
    };
    draw::set_font(Font::HelveticaBold, 11);
    draw::set_draw_color(Color::from_hex(color_ram));
    draw::draw_text(&v.ram_pct_txt, x, base_y);
    x += draw::width(&v.ram_pct_txt).ceil() as i32 + 6;

    if w >= 260 && !v.ram_detalle_txt.is_empty() {
        draw::set_font(Font::Helvetica, 10);
        draw::set_draw_color(Color::from_hex(COLOR_TEXTO_SUAVE));
        draw::draw_text(&v.ram_detalle_txt, x, base_y);
    }

    // Derecha: "<bat%> <estado>"
    let color_bat = if !v.bateria.tiene_bateria {
        COLOR_TEXTO_SUAVE
    } else if v.bateria.porcentaje <= UMBRAL_BATERIA_BAJA && !v.bateria.esta_cargando {
        COLOR_ROJO
    } else {
        COLOR_TEXTO_SECUNDARIO
    };
    let color_det = if v.bateria.tiene_bateria && v.bateria.esta_cargando {
        COLOR_VERDE
    } else {
        COLOR_TEXTO_SUAVE
    };

    let mut x_der = w - MARGEN - 4;
    if !v.bat_detalle_txt.is_empty() {
        draw::set_font(Font::Helvetica, 10);
        let ancho_det = draw::width(&v.bat_detalle_txt).ceil() as i32;
        x_der -= ancho_det;
        draw::set_draw_color(Color::from_hex(color_det));
        draw::draw_text(&v.bat_detalle_txt, x_der, base_y);
        x_der -= 5;
    }

    draw::set_font(Font::HelveticaBold, 11);
    let ancho_pct = draw::width(&v.bat_pct_txt).ceil() as i32;
    x_der -= ancho_pct;
    draw::set_draw_color(Color::from_hex(color_bat));
    draw::draw_text(&v.bat_pct_txt, x_der, base_y);
}
