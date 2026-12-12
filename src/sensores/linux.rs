//! Sensores nativos para Linux usando /proc y /sys (sin dependencias ni root).

use std::fs;
use std::path::PathBuf;

use super::{
    calcular_porcentaje_cpu, parsear_meminfo, parsear_proc_stat_cpu, InfoBateria, InfoRam,
};

pub struct SensoresLinux {
    prev_total: u64,
    prev_ocioso: u64,
    tiene_prev: bool,
    rutas_freq: Vec<PathBuf>,
    ruta_temp: Option<PathBuf>,
    ruta_bateria: Option<PathBuf>,
}

impl SensoresLinux {
    pub fn nuevo() -> Self {
        let mut s = Self {
            prev_total: 0,
            prev_ocioso: 0,
            tiene_prev: false,
            rutas_freq: detectar_rutas_frecuencia(),
            ruta_temp: detectar_sensor_temperatura(),
            ruta_bateria: detectar_bateria(),
        };
        // Primera lectura de /proc/stat para tener delta desde el primer tick.
        if let Ok(contenido) = fs::read_to_string("/proc/stat") {
            if let Some((total, ocioso)) = parsear_proc_stat_cpu(&contenido) {
                s.prev_total = total;
                s.prev_ocioso = ocioso;
                s.tiene_prev = true;
            }
        }
        s
    }

    pub fn leer_ghz(&mut self) -> f64 {
        if !self.rutas_freq.is_empty() {
            let mut suma_khz: f64 = 0.0;
            let mut n: usize = 0;
            for ruta in &self.rutas_freq {
                if let Ok(txt) = fs::read_to_string(ruta) {
                    if let Ok(khz) = txt.trim().parse::<f64>() {
                        if khz > 0.0 {
                            suma_khz += khz;
                            n += 1;
                        }
                    }
                }
            }
            if n > 0 {
                return (suma_khz / n as f64) / 1_000_000.0;
            }
        }

        // Respaldo: /proc/cpuinfo (cpu MHz)
        if let Ok(contenido) = fs::read_to_string("/proc/cpuinfo") {
            let mut suma_mhz = 0.0;
            let mut n = 0usize;
            for linea in contenido.lines() {
                if linea.starts_with("cpu MHz") {
                    if let Some((_, val)) = linea.split_once(':') {
                        if let Ok(mhz) = val.trim().parse::<f64>() {
                            suma_mhz += mhz;
                            n += 1;
                        }
                    }
                }
            }
            if n > 0 {
                return (suma_mhz / n as f64) / 1000.0;
            }
        }
        0.0
    }

    pub fn leer_uso_cpu(&mut self) -> f64 {
        let Ok(contenido) = fs::read_to_string("/proc/stat") else {
            return 0.0;
        };
        let Some((total, ocioso)) = parsear_proc_stat_cpu(&contenido) else {
            return 0.0;
        };
        if !self.tiene_prev {
            self.prev_total = total;
            self.prev_ocioso = ocioso;
            self.tiene_prev = true;
            return 0.0;
        }
        let pct = calcular_porcentaje_cpu(self.prev_total, self.prev_ocioso, total, ocioso);
        self.prev_total = total;
        self.prev_ocioso = ocioso;
        pct
    }

    pub fn leer_temperatura_c(&mut self) -> Option<f64> {
        let ruta = self.ruta_temp.as_ref()?;
        let txt = fs::read_to_string(ruta).ok()?;
        let miligrados: f64 = txt.trim().parse().ok()?;
        let c = miligrados / 1000.0;
        if (-20.0..=150.0).contains(&c) {
            Some(c)
        } else {
            None
        }
    }

    pub fn detalle_temperatura(&self) -> &'static str {
        ""
    }

    pub fn leer_ram(&self) -> InfoRam {
        match fs::read_to_string("/proc/meminfo") {
            Ok(contenido) => parsear_meminfo(&contenido),
            Err(_) => InfoRam::sin_datos(),
        }
    }

    pub fn leer_bateria(&self) -> InfoBateria {
        let Some(base) = self.ruta_bateria.as_ref() else {
            return InfoBateria::sin_bateria();
        };
        let Ok(cap_txt) = fs::read_to_string(base.join("capacity")) else {
            return InfoBateria::sin_bateria();
        };
        let Ok(pct) = cap_txt.trim().parse::<u8>() else {
            return InfoBateria::sin_bateria();
        };
        let estado = fs::read_to_string(base.join("status")).unwrap_or_default();
        let estado = estado.trim();
        let esta_cargando =
            estado.eq_ignore_ascii_case("Charging") || estado.eq_ignore_ascii_case("Full");
        InfoBateria {
            porcentaje: pct.min(100),
            esta_cargando,
            tiene_bateria: true,
        }
    }
}

fn detectar_rutas_frecuencia() -> Vec<PathBuf> {
    let mut rutas = Vec::new();
    if let Ok(entries) = fs::read_dir("/sys/devices/system/cpu") {
        for entry in entries.flatten() {
            let nombre = entry.file_name();
            let s = nombre.to_string_lossy();
            if let Some(num) = s.strip_prefix("cpu") {
                if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                    let p = entry.path().join("cpufreq/scaling_cur_freq");
                    if p.exists() {
                        rutas.push(p);
                    }
                }
            }
        }
    }
    rutas
}

fn detectar_sensor_temperatura() -> Option<PathBuf> {
    // Prioridad 1: hwmon de CPU conocidos (Intel coretemp, AMD k10temp/zenpower, ARM cpu_thermal).
    const PRIORIDAD: &[&str] = &["coretemp", "k10temp", "zenpower", "cpu_thermal", "acpitz"];
    if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
        let mut candidatos: Vec<(usize, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let dir = entry.path();
            let nombre = fs::read_to_string(dir.join("name"))
                .unwrap_or_default()
                .trim()
                .to_lowercase();
            if let Some(prio) = PRIORIDAD.iter().position(|&p| nombre.contains(p)) {
                let temp1 = dir.join("temp1_input");
                if temp1.exists() {
                    candidatos.push((prio, temp1));
                }
            }
        }
        candidatos.sort_by_key(|(prio, _)| *prio);
        if let Some((_, ruta)) = candidatos.into_iter().next() {
            return Some(ruta);
        }
    }

    // Prioridad 2: primera zona termica disponible.
    if let Ok(entries) = fs::read_dir("/sys/class/thermal") {
        for entry in entries.flatten() {
            let p = entry.path().join("temp");
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

fn detectar_bateria() -> Option<PathBuf> {
    let entries = fs::read_dir("/sys/class/power_supply").ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        let tipo = fs::read_to_string(dir.join("type")).unwrap_or_default();
        if tipo.trim().eq_ignore_ascii_case("Battery") && dir.join("capacity").exists() {
            return Some(dir);
        }
    }
    None
}
