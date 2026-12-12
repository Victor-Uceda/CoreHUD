//! Buffer circular de 60 puntos y sparkline sin marco (0 asignaciones por frame, 0 polígonos).

use fltk::draw;
use fltk::enums::{Align, Color, Font};

use crate::config::{
    CAPACIDAD_HISTORIAL, COLOR_ACENTO, COLOR_TEXTO_SUAVE, MARGEN_GRAFICA_FACTOR,
    RANGO_MINIMO_GRAFICA,
};

pub struct BufferHistorial {
    datos: [f64; CAPACIDAD_HISTORIAL],
    inicio: usize,
    cantidad: usize,
    etiqueta_rango: String,
    ultima_clave_rango: Option<(i32, i32)>,
}

impl BufferHistorial {
    pub const fn nuevo() -> Self {
        Self {
            datos: [0.0; CAPACIDAD_HISTORIAL],
            inicio: 0,
            cantidad: 0,
            etiqueta_rango: String::new(),
            ultima_clave_rango: None,
        }
    }

    pub fn agregar(&mut self, valor: f64) {
        if !valor.is_finite() {
            return;
        }
        if self.cantidad < CAPACIDAD_HISTORIAL {
            let idx = (self.inicio + self.cantidad) % CAPACIDAD_HISTORIAL;
            self.datos[idx] = valor;
            self.cantidad += 1;
        } else {
            self.datos[self.inicio] = valor;
            self.inicio = (self.inicio + 1) % CAPACIDAD_HISTORIAL;
        }
        self.actualizar_etiqueta_rango();
    }

    pub fn len(&self) -> usize {
        self.cantidad
    }

    pub fn obtener(&self, i: usize) -> f64 {
        self.datos[(self.inicio + i) % CAPACIDAD_HISTORIAL]
    }

    /// Devuelve `(min_real, max_real)` sin margen.
    pub fn rango_real(&self) -> Option<(f64, f64)> {
        if self.cantidad < 1 {
            return None;
        }
        let mut min_v = f64::INFINITY;
        let mut max_v = f64::NEG_INFINITY;
        for i in 0..self.cantidad {
            let v = self.obtener(i);
            if v < min_v {
                min_v = v;
            }
            if v > max_v {
                max_v = v;
            }
        }
        Some((min_v, max_v))
    }

    /// Calcula `(min, max)` con margen vertical para evitar división por cero en línea plana.
    pub fn rango_escalado(&self) -> Option<(f64, f64)> {
        if self.cantidad < 2 {
            return None;
        }
        let (mut min_v, mut max_v) = self.rango_real()?;
        let rango = max_v - min_v;
        if rango < RANGO_MINIMO_GRAFICA {
            min_v -= RANGO_MINIMO_GRAFICA / 2.0;
            max_v += RANGO_MINIMO_GRAFICA / 2.0;
        } else {
            let margen = rango * MARGEN_GRAFICA_FACTOR;
            min_v -= margen;
            max_v += margen;
        }
        Some((min_v, max_v))
    }

    fn actualizar_etiqueta_rango(&mut self) {
        if let Some((rmin, rmax)) = self.rango_real() {
            let clave = ((rmin * 100.0).round() as i32, (rmax * 100.0).round() as i32);
            if self.ultima_clave_rango != Some(clave) {
                self.etiqueta_rango = format!("{rmin:.2}–{rmax:.2} GHz");
                self.ultima_clave_rango = Some(clave);
            }
        }
    }

    /// Sparkline minimalista sin marco ni rejilla: solo el trazo limpio de frecuencia.
    /// En ventana ancha/maximizada muestra discretamente el rango min–max arriba a la derecha.
    pub fn dibujar(&self, x: i32, y: i32, w: i32, h: i32, mostrar_rango: bool) {
        if w < 30 || h < 12 {
            return;
        }

        if mostrar_rango && !self.etiqueta_rango.is_empty() {
            draw::set_font(Font::Helvetica, 10);
            draw::set_draw_color(Color::from_hex(COLOR_TEXTO_SUAVE));
            draw::draw_text2(
                &self.etiqueta_rango,
                x,
                y,
                w,
                14,
                Align::Right | Align::Inside,
            );
        }

        let Some((min_v, max_v)) = self.rango_escalado() else {
            return;
        };

        let gy = y + 2;
        let gh = (h - 4).max(6);
        let cantidad = self.len();
        let span_v = max_v - min_v;

        draw::set_draw_color(Color::from_hex(COLOR_ACENTO));
        draw::set_line_style(draw::LineStyle::Solid, 2);

        let mut prev_x = x;
        let mut prev_y = gy + gh / 2;
        for i in 0..cantidad {
            let frac_x =
                ((CAPACIDAD_HISTORIAL - cantidad + i) as f64) / ((CAPACIDAD_HISTORIAL - 1) as f64);
            let frac_y = ((self.obtener(i) - min_v) / span_v).clamp(0.0, 1.0);
            let px = x + (frac_x * (w as f64)).round() as i32;
            let py = gy + gh - (frac_y * (gh as f64)).round() as i32;
            if i > 0 {
                draw::draw_line(prev_x, prev_y, px, py);
            }
            prev_x = px;
            prev_y = py;
        }
        draw::set_line_style(draw::LineStyle::Solid, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_circular_mantiene_ultimos_60() {
        let mut b = BufferHistorial::nuevo();
        for i in 0..80 {
            b.agregar(i as f64);
        }
        assert_eq!(b.len(), CAPACIDAD_HISTORIAL);
        assert_eq!(b.obtener(0), 20.0);
        assert_eq!(b.obtener(CAPACIDAD_HISTORIAL - 1), 79.0);
    }

    #[test]
    fn linea_plana_no_divide_por_cero() {
        let mut b = BufferHistorial::nuevo();
        b.agregar(2.5);
        b.agregar(2.5);
        b.agregar(2.5);
        let (min_v, max_v) = b.rango_escalado().unwrap();
        assert!(max_v > min_v);
        assert!((max_v - min_v - RANGO_MINIMO_GRAFICA).abs() < 1e-6);
    }
}
