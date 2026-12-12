//! Renderizado minimalista con distribución tabular limpia:
//! - Sin barra de título recargada: controles discretos (`─ □ ×`) en la esquina superior derecha.
//! - Encabezado con frecuencia (`GHz`) a la izquierda y carga (`CPU %`) a la derecha sobre la misma base.
//! - Gráfica limpia en el centro y métricas inferiores ordenadas (`TEMP | RAM` + pie `BATERÍA`).

use fltk::draw;
use fltk::enums::{Align, Color, Font};

use crate::config::{
    ALTO_BARRA_TITULO, ANCHO_BOTON_BARRA, ANCHO_GRIP_REDIMENSION, ANCHO_UMBRAL_COMPACTO,
    COLOR_BORDE_VENTANA, COLOR_CONTROL_DISCRETO, COLOR_FONDO, COLOR_GRIP_REDIMENSION,
    COLOR_HOVER_BOTON, COLOR_HOVER_CERRAR, COLOR_ROJO, COLOR_SEPARADOR, COLOR_TEXTO,
    COLOR_TEXTO_SECUNDARIO, COLOR_TEXTO_SUAVE, COLOR_VERDE, MARGEN, UMBRAL_BATERIA_BAJA,
    UMBRAL_CPU_ALTO, UMBRAL_RAM_ALTA, UMBRAL_TEMP_ALTA,
};
use crate::sensores::{InfoBateria, InfoRam};

use super::grafica::BufferHistorial;

const ALTO_CELDA_METRICA: i32 = 42;
const ALTO_PIE_BATERIA: i32 = 28;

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
            temp_txt: "-- °C".to_string(),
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

struct CeldaMetrica<'a> {
    x: i32,
    y: i32,
    w: i32,
    etiqueta: &'a str,
    valor: &'a str,
    detalle: &'a str,
    color_valor: u32,
    color_detalle: u32,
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
    if w < 20 || h < 20 {
        return;
    }
    draw::push_clip(0, 0, w, h);

    // 1) Fondo neutro plano y borde exterior de 1 px
    draw::draw_rect_fill(0, 0, w, h, Color::from_hex(COLOR_FONDO));
    draw::set_draw_color(Color::from_hex(COLOR_BORDE_VENTANA));
    draw::draw_rect(0, 0, w, h);

    // 2) Controles discretos en esquina superior derecha (sin barra de título)
    dibujar_controles_ventana(w, v);

    let ancho_util = (w - MARGEN * 2).max(20);
    let compacto = w < ANCHO_UMBRAL_COMPACTO;

    // 3) Encabezado principal: GHz a la izquierda y CPU % a la derecha sobre la misma línea base
    let base_hero = if compacto { 48 } else { 56 };
    let tam_ghz = if compacto { 26 } else { 34 };

    draw::set_font(Font::HelveticaBold, tam_ghz);
    draw::set_draw_color(Color::from_hex(COLOR_TEXTO));
    draw::draw_text(&v.ghz_txt, MARGEN, base_hero);
    let ancho_ghz = draw::width(&v.ghz_txt).ceil() as i32;

    draw::set_font(Font::Helvetica, if compacto { 11 } else { 13 });
    draw::set_draw_color(Color::from_hex(COLOR_TEXTO_SUAVE));
    draw::draw_text("GHz", MARGEN + ancho_ghz + 4, base_hero);

    let color_uso = if v.uso_pct >= UMBRAL_CPU_ALTO {
        COLOR_ROJO
    } else {
        COLOR_TEXTO
    };
    draw::set_font(Font::HelveticaBold, if compacto { 19 } else { 24 });
    let ancho_uso = draw::width(&v.uso_txt).ceil() as i32;
    let x_uso = w - MARGEN - ancho_uso;
    draw::set_draw_color(Color::from_hex(color_uso));
    draw::draw_text(&v.uso_txt, x_uso, base_hero);

    draw::set_font(Font::Helvetica, 10);
    draw::set_draw_color(Color::from_hex(COLOR_TEXTO_SUAVE));
    let ancho_lbl_cpu = draw::width("CPU").ceil() as i32;
    draw::draw_text("CPU", x_uso - ancho_lbl_cpu - 5, base_hero);

    // 4) Gráfica flexible en el centro
    let alto_bloque_metricas = if compacto {
        ALTO_CELDA_METRICA + 1 + ALTO_PIE_BATERIA
    } else {
        ALTO_CELDA_METRICA + 6
    };
    let y_grafica = base_hero + 10;
    let y_metricas = (h - alto_bloque_metricas).max(y_grafica + 8);
    let alto_grafica = y_metricas - y_grafica - 8;

    if alto_grafica >= 38 {
        v.historial
            .dibujar(MARGEN, y_grafica, ancho_util, alto_grafica);
    }

    // 5) Banda de métricas inferiores ordenadas con separadores finos de 1 px
    draw::set_draw_color(Color::from_hex(COLOR_SEPARADOR));
    draw::draw_line(1, y_metricas, w - 2, y_metricas);

    let color_temp = match v.temp_c {
        Some(t) if t >= UMBRAL_TEMP_ALTA => COLOR_ROJO,
        Some(_) => COLOR_TEXTO,
        None => COLOR_TEXTO_SUAVE,
    };
    let detalle_temp = if v.temp_c.is_some() {
        ""
    } else {
        v.temp_detalle_txt
    };

    let color_ram = if v.ram.tiene_datos && v.ram.porcentaje >= UMBRAL_RAM_ALTA {
        COLOR_ROJO
    } else {
        COLOR_TEXTO
    };

    let color_bat = if !v.bateria.tiene_bateria {
        COLOR_TEXTO_SUAVE
    } else if v.bateria.porcentaje <= UMBRAL_BATERIA_BAJA && !v.bateria.esta_cargando {
        COLOR_ROJO
    } else {
        COLOR_TEXTO_SECUNDARIO
    };
    let color_bat_det = if v.bateria.tiene_bateria && v.bateria.esta_cargando {
        COLOR_VERDE
    } else {
        COLOR_TEXTO_SUAVE
    };

    if compacto {
        let mitad = w / 2;
        dibujar_celda_metrica(&CeldaMetrica {
            x: MARGEN,
            y: y_metricas,
            w: mitad - MARGEN - 8,
            etiqueta: "TEMP",
            valor: &v.temp_txt,
            detalle: detalle_temp,
            color_valor: color_temp,
            color_detalle: COLOR_TEXTO_SUAVE,
        });

        draw::set_draw_color(Color::from_hex(COLOR_SEPARADOR));
        draw::draw_line(
            mitad,
            y_metricas + 8,
            mitad,
            y_metricas + ALTO_CELDA_METRICA - 8,
        );

        dibujar_celda_metrica(&CeldaMetrica {
            x: mitad + 10,
            y: y_metricas,
            w: w - mitad - 10 - MARGEN,
            etiqueta: "RAM",
            valor: &v.ram_pct_txt,
            detalle: &v.ram_detalle_txt,
            color_valor: color_ram,
            color_detalle: COLOR_TEXTO_SUAVE,
        });

        let y_bat = y_metricas + ALTO_CELDA_METRICA;
        draw::set_draw_color(Color::from_hex(COLOR_SEPARADOR));
        draw::draw_line(1, y_bat, w - 2, y_bat);
        dibujar_pie_bateria(
            w,
            y_bat + 1,
            ALTO_PIE_BATERIA - 1,
            v,
            color_bat,
            color_bat_det,
        );
    } else {
        let col_w = (w - MARGEN * 2) / 3;
        let x1 = MARGEN;
        let x2 = MARGEN + col_w;
        let x3 = MARGEN + col_w * 2;
        let y_fila = y_metricas + 3;

        dibujar_celda_metrica(&CeldaMetrica {
            x: x1,
            y: y_fila,
            w: col_w - 14,
            etiqueta: "TEMP",
            valor: &v.temp_txt,
            detalle: detalle_temp,
            color_valor: color_temp,
            color_detalle: COLOR_TEXTO_SUAVE,
        });

        draw::set_draw_color(Color::from_hex(COLOR_SEPARADOR));
        draw::draw_line(x2 - 8, y_fila + 8, x2 - 8, y_fila + ALTO_CELDA_METRICA - 8);

        dibujar_celda_metrica(&CeldaMetrica {
            x: x2 + 4,
            y: y_fila,
            w: col_w - 18,
            etiqueta: "RAM",
            valor: &v.ram_pct_txt,
            detalle: &v.ram_detalle_txt,
            color_valor: color_ram,
            color_detalle: COLOR_TEXTO_SUAVE,
        });

        draw::set_draw_color(Color::from_hex(COLOR_SEPARADOR));
        draw::draw_line(x3 - 8, y_fila + 8, x3 - 8, y_fila + ALTO_CELDA_METRICA - 8);

        dibujar_celda_metrica(&CeldaMetrica {
            x: x3 + 4,
            y: y_fila,
            w: w - (x3 + 4) - MARGEN,
            etiqueta: "BATERÍA",
            valor: &v.bat_pct_txt,
            detalle: &v.bat_detalle_txt,
            color_valor: color_bat,
            color_detalle: color_bat_det,
        });
    }

    // 6) Grip sutil de redimensionado
    if !v.maximizada {
        draw::set_draw_color(Color::from_hex(COLOR_GRIP_REDIMENSION));
        draw::draw_line(w - 8, h - 3, w - 3, h - 8);
        draw::draw_line(w - 5, h - 3, w - 3, h - 5);
    }

    draw::pop_clip();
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

fn dibujar_celda_metrica(c: &CeldaMetrica<'_>) {
    draw::set_font(Font::Helvetica, 9);
    draw::set_draw_color(Color::from_hex(COLOR_TEXTO_SUAVE));
    draw::draw_text2(
        c.etiqueta,
        c.x,
        c.y + 4,
        c.w,
        12,
        Align::Left | Align::Inside,
    );

    let base_y = c.y + ALTO_CELDA_METRICA - 8;
    draw::set_font(Font::HelveticaBold, 15);
    draw::set_draw_color(Color::from_hex(c.color_valor));
    draw::draw_text(c.valor, c.x, base_y);

    if !c.detalle.is_empty() {
        draw::set_font(Font::Helvetica, 10);
        let ancho_det = draw::width(c.detalle).ceil() as i32;
        draw::set_draw_color(Color::from_hex(c.color_detalle));
        draw::draw_text(c.detalle, c.x + c.w - ancho_det, base_y);
    }
}

fn dibujar_pie_bateria(w: i32, y: i32, h: i32, v: &VistaDatos, color_pct: u32, color_det: u32) {
    let base_y = y + (h + 8) / 2;

    draw::set_font(Font::Helvetica, 9);
    draw::set_draw_color(Color::from_hex(COLOR_TEXTO_SUAVE));
    draw::draw_text("BATERÍA", MARGEN, base_y);

    let mut x_der = w - MARGEN - 6;
    if !v.bat_detalle_txt.is_empty() {
        draw::set_font(Font::Helvetica, 10);
        let ancho_det = draw::width(&v.bat_detalle_txt).ceil() as i32;
        x_der -= ancho_det;
        draw::set_draw_color(Color::from_hex(color_det));
        draw::draw_text(&v.bat_detalle_txt, x_der, base_y);
        x_der -= 6;
    }

    draw::set_font(Font::HelveticaBold, 11);
    let ancho_pct = draw::width(&v.bat_pct_txt).ceil() as i32;
    x_der -= ancho_pct;
    draw::set_draw_color(Color::from_hex(color_pct));
    draw::draw_text(&v.bat_pct_txt, x_der, base_y);
}
