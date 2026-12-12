//! Sensores del sistema: tipos planos `Copy` (0 asignaciones en heap por tick)
//! y delegacion a la implementacion nativa de cada sistema operativo.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod temp_windows;
#[cfg(windows)]
mod windows;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InfoRam {
    pub porcentaje: f64,
    pub usada_gb: f64,
    pub total_gb: f64,
    pub tiene_datos: bool,
}

impl InfoRam {
    pub const fn sin_datos() -> Self {
        Self {
            porcentaje: 0.0,
            usada_gb: 0.0,
            total_gb: 0.0,
            tiene_datos: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InfoBateria {
    pub porcentaje: u8,
    pub esta_cargando: bool,
    pub tiene_bateria: bool,
}

impl InfoBateria {
    pub const fn sin_bateria() -> Self {
        Self {
            porcentaje: 0,
            esta_cargando: false,
            tiene_bateria: false,
        }
    }
}

/// Calcula el % de uso de CPU a partir de dos lecturas consecutivas de tiempos
/// acumulados (total y ocioso). Se comparte entre pruebas y backends.
pub fn calcular_porcentaje_cpu(
    prev_total: u64,
    prev_ocioso: u64,
    actual_total: u64,
    actual_ocioso: u64,
) -> f64 {
    let dif_total = actual_total.saturating_sub(prev_total);
    let dif_ocioso = actual_ocioso.saturating_sub(prev_ocioso);
    if dif_total == 0 {
        return 0.0;
    }
    let ocupado = dif_total.saturating_sub(dif_ocioso);
    let pct = (ocupado as f64) * 100.0 / (dif_total as f64);
    pct.clamp(0.0, 100.0)
}

/// Escala el % de tiempo ocupado al equivalente de `% Processor Utility` del Administrador
/// de tareas de Windows: `% tiempo × (frecuencia efectiva / frecuencia base)`, acotado a `[0, 100]`.
#[cfg(any(windows, test))]
pub fn escalar_utilidad_cpu(pct_tiempo: f64, ghz_actual: f64, ghz_base: f64) -> f64 {
    if !pct_tiempo.is_finite()
        || !ghz_actual.is_finite()
        || !ghz_base.is_finite()
        || ghz_base <= 0.0
    {
        return pct_tiempo.clamp(0.0, 100.0);
    }
    let factor = (ghz_actual / ghz_base).clamp(0.1, 10.0);
    (pct_tiempo * factor).clamp(0.0, 100.0)
}

/// Parsea el contenido de `/proc/meminfo` (Linux) en `InfoRam`.
/// Se expone para pruebas unitarias en cualquier plataforma.
#[cfg(any(target_os = "linux", test))]
pub fn parsear_meminfo(contenido: &str) -> InfoRam {
    let mut total_kb: Option<u64> = None;
    let mut disponible_kb: Option<u64> = None;
    let mut libre_kb: Option<u64> = None;

    for linea in contenido.lines() {
        if let Some(resto) = linea.strip_prefix("MemTotal:") {
            total_kb = extraer_primer_u64(resto);
        } else if let Some(resto) = linea.strip_prefix("MemAvailable:") {
            disponible_kb = extraer_primer_u64(resto);
        } else if let Some(resto) = linea.strip_prefix("MemFree:") {
            libre_kb = extraer_primer_u64(resto);
        }
        if total_kb.is_some() && disponible_kb.is_some() {
            break;
        }
    }

    let total = match total_kb {
        Some(v) if v > 0 => v,
        _ => return InfoRam::sin_datos(),
    };
    let disp = disponible_kb.or(libre_kb).unwrap_or(0).min(total);
    let usada = total - disp;

    let total_gb = (total as f64) * 1024.0 / crate::config::BYTES_POR_GB;
    let usada_gb = (usada as f64) * 1024.0 / crate::config::BYTES_POR_GB;
    let porcentaje = ((usada as f64) * 100.0 / (total as f64)).clamp(0.0, 100.0);

    InfoRam {
        porcentaje,
        usada_gb,
        total_gb,
        tiene_datos: true,
    }
}

/// Parsea la primera línea `cpu  ...` de `/proc/stat` y devuelve `(total, ocioso)`.
#[cfg(any(target_os = "linux", test))]
pub fn parsear_proc_stat_cpu(contenido: &str) -> Option<(u64, u64)> {
    let linea = contenido.lines().find(|l| l.starts_with("cpu "))?;
    let mut nums = linea
        .split_whitespace()
        .skip(1)
        .filter_map(|s| s.parse::<u64>().ok());
    let user = nums.next()?;
    let nice = nums.next()?;
    let system = nums.next()?;
    let idle = nums.next()?;
    let iowait = nums.next().unwrap_or(0);
    let irq = nums.next().unwrap_or(0);
    let softirq = nums.next().unwrap_or(0);
    let steal = nums.next().unwrap_or(0);

    let ocioso = idle.saturating_add(iowait);
    let total = user
        .saturating_add(nice)
        .saturating_add(system)
        .saturating_add(ocioso)
        .saturating_add(irq)
        .saturating_add(softirq)
        .saturating_add(steal);
    Some((total, ocioso))
}

#[cfg(any(target_os = "linux", test))]
fn extraer_primer_u64(texto: &str) -> Option<u64> {
    texto.split_whitespace().next()?.parse::<u64>().ok()
}

/// Indica si PawnIO está instalado en Windows (en Linux no se necesita).
pub fn pawnio_instalado() -> bool {
    #[cfg(windows)]
    {
        temp_windows::pawnio_instalado()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Fachada multiplataforma de sensores.
pub struct MonitorSensores {
    #[cfg(windows)]
    inner: windows::SensoresWindows,
    #[cfg(target_os = "linux")]
    inner: linux::SensoresLinux,
}

impl MonitorSensores {
    pub fn nuevo() -> Self {
        Self {
            #[cfg(windows)]
            inner: windows::SensoresWindows::nuevo(),
            #[cfg(target_os = "linux")]
            inner: linux::SensoresLinux::nuevo(),
        }
    }

    pub fn leer_ghz(&mut self) -> f64 {
        self.inner.leer_ghz()
    }

    pub fn leer_uso_cpu(&mut self) -> f64 {
        self.inner.leer_uso_cpu()
    }

    pub fn leer_temperatura_c(&mut self) -> Option<f64> {
        self.inner.leer_temperatura_c()
    }

    pub fn detalle_temperatura(&self) -> &'static str {
        self.inner.detalle_temperatura()
    }

    pub fn leer_ram(&self) -> InfoRam {
        self.inner.leer_ram()
    }

    pub fn leer_bateria(&self) -> InfoBateria {
        self.inner.leer_bateria()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_delta_normal_y_limites() {
        assert!((calcular_porcentaje_cpu(100, 50, 200, 75) - 75.0).abs() < 1e-6);
        assert_eq!(calcular_porcentaje_cpu(100, 50, 100, 50), 0.0);
        assert_eq!(calcular_porcentaje_cpu(100, 50, 200, 200), 0.0);
        assert_eq!(calcular_porcentaje_cpu(100, 50, 200, 50), 100.0);
    }

    #[test]
    fn utilidad_cpu_escala_con_turbo_y_tope_100() {
        // Base 1.20 GHz, turbo 3.00 GHz (2.5x): 20% tiempo => 50% utilidad
        assert!((escalar_utilidad_cpu(20.0, 3.0, 1.2) - 50.0).abs() < 1e-6);
        // Nunca supera 100%
        assert_eq!(escalar_utilidad_cpu(60.0, 3.0, 1.2), 100.0);
        // Base inválida mantiene el porcentaje original
        assert_eq!(escalar_utilidad_cpu(25.0, 3.0, 0.0), 25.0);
    }

    #[test]
    fn parseo_meminfo_valido_y_vacio() {
        let muestra = "MemTotal:       16777216 kB\nMemFree:         2097152 kB\nMemAvailable:    8388608 kB\n";
        let ram = parsear_meminfo(muestra);
        assert!(ram.tiene_datos);
        assert!((ram.total_gb - 16.0).abs() < 1e-6);
        assert!((ram.usada_gb - 8.0).abs() < 1e-6);
        assert!((ram.porcentaje - 50.0).abs() < 1e-6);

        let vacio = parsear_meminfo("");
        assert!(!vacio.tiene_datos);
    }

    #[test]
    fn parseo_proc_stat_cpu() {
        let muestra = "cpu  100 10 40 800 50 0 0 0 0 0\ncpu0 50 5 20 400 25 0 0 0 0 0\n";
        let (total, ocioso) = parsear_proc_stat_cpu(muestra).unwrap();
        assert_eq!(ocioso, 850);
        assert_eq!(total, 1000);
    }
}
