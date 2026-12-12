use std::fs;
use std::path::PathBuf;

/// Constantes globales de la aplicación (intervalos, umbrales, colores y geometría).
pub const NOMBRE_APP: &str = "Monitor CPU";
pub const NOMBRE_MUTEX: &str = "MonitorCpu_UnicaInstancia";
pub const NOMBRE_TAREA_WINDOWS: &str = "MonitorCpu_Autoarranque";

/// Muestreo: 1 vez por segundo cuando la ventana es visible.
pub const INTERVALO_VISIBLE_SEG: f64 = 1.0;

/// Cuando está minimizada u oculta, se mide cada 5 segundos para gastar ~0% CPU.
pub const INTERVALO_OCULTO_SEG: f64 = 5.0;

/// La batería cambia lento: se consulta 1 de cada 30 ticks (~30 s).
pub const CADA_CUANTOS_TICKS_BATERIA: u64 = 30;

/// Tooltip de la bandeja: se actualiza solo cuando la ventana está oculta.
pub const LONGITUD_MAXIMA_TOOLTIP: usize = 63;

/// Historial de 60 puntos (~60 segundos de gráfica).
pub const CAPACIDAD_HISTORIAL: usize = 60;

/// Tamaño inicial compacto y límites al redimensionar.
pub const ANCHO_INICIAL: i32 = 316;
pub const ALTO_INICIAL: i32 = 240;
pub const ANCHO_MINIMO: i32 = 276;
pub const ALTO_MINIMO: i32 = 206;
pub const ANCHO_UMBRAL_COMPACTO: i32 = 520;
pub const ALTO_BARRA_TITULO: i32 = 24;
pub const ANCHO_BOTON_BARRA: i32 = 26;
pub const MARGEN: i32 = 14;
pub const ANCHO_GRIP_REDIMENSION: i32 = 12;

/// Umbrales visuales de alerta.
pub const UMBRAL_CPU_ALTO: f64 = 80.0;
pub const UMBRAL_TEMP_ALTA: f64 = 80.0;
pub const UMBRAL_RAM_ALTA: f64 = 90.0;
pub const UMBRAL_BATERIA_BAJA: u8 = 20;

/// Conversión y límites de gráfica.
pub const BYTES_POR_GB: f64 = 1024.0 * 1024.0 * 1024.0;
pub const RANGO_MINIMO_GRAFICA: f64 = 0.05;
pub const MARGEN_GRAFICA_FACTOR: f64 = 0.2;
pub const FRECUENCIA_BASE_POR_DEFECTO_MHZ: f64 = 2600.0;

/// Paleta monocroma oscura minimalista.
pub const COLOR_FONDO: u32 = 0x111111;
pub const COLOR_BORDE_VENTANA: u32 = 0x222222;
pub const COLOR_SEPARADOR: u32 = 0x1E1E1E;
pub const COLOR_FONDO_GRAFICA: u32 = 0x0C0C0C;
pub const COLOR_BORDE_GRAFICA: u32 = 0x1F1F1F;
pub const COLOR_GUIA_GRAFICA: u32 = 0x171717;
pub const COLOR_CONTROL_DISCRETO: u32 = 0x4A4A4A;
pub const COLOR_GRIP_REDIMENSION: u32 = 0x383838;
pub const COLOR_HOVER_BOTON: u32 = 0x222222;
pub const COLOR_HOVER_CERRAR: u32 = 0xC42B1C;
pub const COLOR_TEXTO: u32 = 0xF2F2F2;
pub const COLOR_TEXTO_SECUNDARIO: u32 = 0xC8C8C8;
pub const COLOR_TEXTO_SUAVE: u32 = 0x6B6B6B;
pub const COLOR_ACENTO: u32 = 0x3898EC;
pub const COLOR_VERDE: u32 = 0x3FB950;
pub const COLOR_ROJO: u32 = 0xE5534B;

/// Preferencias persistentes del usuario guardadas en `config.ini`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigUsuario {
    /// Si `true` en Windows y PawnIO está instalado, solicita elevación al abrir para leer temperatura.
    pub elevar_al_abrir: bool,
    /// Evita volver a crear la tarea de autoarranque si el usuario decide desactivarla luego.
    pub autoarranque_inicializado: bool,
}

impl Default for ConfigUsuario {
    fn default() -> Self {
        Self {
            elevar_al_abrir: true,
            autoarranque_inicializado: false,
        }
    }
}

impl ConfigUsuario {
    pub fn cargar() -> Self {
        let Some(ruta) = ruta_config() else {
            return Self::default();
        };
        match fs::read_to_string(ruta) {
            Ok(contenido) => Self::parsear(&contenido),
            Err(_) => Self::default(),
        }
    }

    pub fn guardar(&self) {
        let Some(ruta) = ruta_config() else {
            return;
        };
        if let Some(dir) = ruta.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _ = fs::write(ruta, self.serializar());
    }

    pub fn parsear(contenido: &str) -> Self {
        let mut cfg = Self::default();
        for linea in contenido.lines() {
            let linea = linea.trim();
            if linea.is_empty() || linea.starts_with('#') {
                continue;
            }
            if let Some((clave, valor)) = linea.split_once('=') {
                let v = valor.trim().eq_ignore_ascii_case("true");
                match clave.trim() {
                    "elevar_al_abrir" => cfg.elevar_al_abrir = v,
                    "autoarranque_inicializado" => cfg.autoarranque_inicializado = v,
                    _ => {}
                }
            }
        }
        cfg
    }

    pub fn serializar(&self) -> String {
        format!(
            "elevar_al_abrir={}\nautoarranque_inicializado={}\n",
            self.elevar_al_abrir, self.autoarranque_inicializado
        )
    }
}

fn ruta_config() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .map(|base| PathBuf::from(base).join("MonitorCpu").join("config.ini"))
    }
    #[cfg(not(windows))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("monitor-cpu").join("config.ini"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_y_valores_por_defecto() {
        assert_eq!(ConfigUsuario::parsear(""), ConfigUsuario::default());

        let original = ConfigUsuario {
            elevar_al_abrir: false,
            autoarranque_inicializado: true,
        };
        let texto = original.serializar();
        assert_eq!(ConfigUsuario::parsear(&texto), original);
    }
}
