//! Sensores nativos de Windows con mínimo consumo real:
//! - Si PawnIO está activo: frecuencia (APERF/MPERF) y temperatura (MSR 0x1B1/0x19C) directas.
//! - Uso de CPU vía contador nativo PDH `\Processor Information(_Total)\% Processor Utility`
//!   (el mismo contador exacto del Administrador de tareas de Windows), con respaldo en `GetSystemTimes`.
//! - Solo añade el contador PDH de frecuencia cuando PawnIO no está disponible.

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterValue,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE,
};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD,
};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetSystemTimes;

use crate::config::{BYTES_POR_GB, FRECUENCIA_BASE_POR_DEFECTO_MHZ};
use crate::sistema::a_utf16;

use super::temp_windows::LectorTemperaturaWindows;
use super::{calcular_porcentaje_cpu, escalar_utilidad_cpu, InfoBateria, InfoRam};

type PdhHQuery = isize;
type PdhHCounter = isize;

pub struct SensoresWindows {
    ghz_base: f64,
    ultimo_ghz: f64,
    query_pdh: Option<PdhHQuery>,
    counter_util: Option<PdhHCounter>,
    counter_perf: Option<PdhHCounter>,
    pdh_recolectado_en_tick: bool,
    prev_total: u64,
    prev_ocioso: u64,
    tiene_prev: bool,
    lector_temp: LectorTemperaturaWindows,
}

impl SensoresWindows {
    pub fn nuevo() -> Self {
        let ghz_base = leer_frecuencia_base_mhz() / 1000.0;
        let lector_temp = LectorTemperaturaWindows::nuevo();

        // Abrimos una única consulta PDH ligera para `% Processor Utility` (idéntico al
        // Administrador de tareas) y, si PawnIO no está activo, también `% Processor Performance`.
        let (query_pdh, counter_util, counter_perf) = abrir_pdh_cpu(!lector_temp.tiene_pawnio());

        let mut s = Self {
            ghz_base,
            ultimo_ghz: ghz_base,
            query_pdh,
            counter_util,
            counter_perf,
            pdh_recolectado_en_tick: false,
            prev_total: 0,
            prev_ocioso: 0,
            tiene_prev: false,
            lector_temp,
        };

        if let Some((total, ocioso)) = leer_tiempos_sistema() {
            s.prev_total = total;
            s.prev_ocioso = ocioso;
            s.tiene_prev = true;
        }
        s
    }

    pub fn leer_ghz(&mut self) -> f64 {
        self.pdh_recolectado_en_tick = false;
        if let Some(ghz) = self.lector_temp.leer_ghz(self.ghz_base) {
            self.ultimo_ghz = ghz;
            return ghz;
        }

        if let (Some(q), Some(counter)) = (self.query_pdh, self.counter_perf) {
            // SAFETY: `q` y `counter` son handles PDH válidos mientras viva `self`.
            unsafe {
                let _ = PdhCollectQueryData(q);
            }
            self.pdh_recolectado_en_tick = true;
            if let Some(rendimiento) = leer_valor_pdh(counter) {
                let ghz = (rendimiento / 100.0) * self.ghz_base;
                if ghz.is_finite() && ghz > 0.0 {
                    self.ultimo_ghz = ghz;
                    return ghz;
                }
            }
        }
        self.ultimo_ghz = self.ghz_base;
        self.ghz_base
    }

    pub fn leer_uso_cpu(&mut self) -> f64 {
        let respaldo_tiempo = self.leer_porcentaje_get_system_times();

        if let (Some(q), Some(counter)) = (self.query_pdh, self.counter_util) {
            if !self.pdh_recolectado_en_tick {
                // SAFETY: `q` es un handle PDH válido mientras viva `self`.
                unsafe {
                    let _ = PdhCollectQueryData(q);
                }
            }
            self.pdh_recolectado_en_tick = false;
            if let Some(utilidad) = leer_valor_pdh(counter) {
                return utilidad.clamp(0.0, 100.0);
            }
        }

        escalar_utilidad_cpu(respaldo_tiempo, self.ultimo_ghz, self.ghz_base)
    }

    fn leer_porcentaje_get_system_times(&mut self) -> f64 {
        let Some((total, ocioso)) = leer_tiempos_sistema() else {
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
        self.lector_temp.leer_c()
    }

    pub fn detalle_temperatura(&self) -> &'static str {
        self.lector_temp.detalle_estado()
    }

    pub fn leer_ram(&self) -> InfoRam {
        // SAFETY: `MEMORYSTATUSEX` es POD inicializado en cero con `dwLength` correcto.
        unsafe {
            let mut estado: MEMORYSTATUSEX = zeroed();
            estado.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut estado) != 0 && estado.ullTotalPhys > 0 {
                let usada = estado.ullTotalPhys.saturating_sub(estado.ullAvailPhys);
                return InfoRam {
                    porcentaje: estado.dwMemoryLoad as f64,
                    usada_gb: (usada as f64) / BYTES_POR_GB,
                    total_gb: (estado.ullTotalPhys as f64) / BYTES_POR_GB,
                    tiene_datos: true,
                };
            }
        }
        InfoRam::sin_datos()
    }

    pub fn leer_bateria(&self) -> InfoBateria {
        // SAFETY: `SYSTEM_POWER_STATUS` es POD inicializado en cero y pasado como puntero válido.
        unsafe {
            let mut estado: SYSTEM_POWER_STATUS = zeroed();
            if GetSystemPowerStatus(&mut estado) == 0 {
                return InfoBateria::sin_bateria();
            }
            // BatteryFlag bit 128 = NoSystemBattery; BatteryLifePercent == 255 = desconocido.
            let sin_bateria = (estado.BatteryFlag & 128) != 0 || estado.BatteryLifePercent > 100;
            if sin_bateria {
                return InfoBateria::sin_bateria();
            }
            InfoBateria {
                porcentaje: estado.BatteryLifePercent,
                esta_cargando: estado.ACLineStatus == 1,
                tiene_bateria: true,
            }
        }
    }
}

impl Drop for SensoresWindows {
    fn drop(&mut self) {
        if let Some(q) = self.query_pdh {
            // SAFETY: `q` pertenece en exclusiva a esta instancia.
            unsafe {
                PdhCloseQuery(q);
            }
        }
    }
}

fn abrir_pdh_cpu(
    incluir_frecuencia: bool,
) -> (Option<PdhHQuery>, Option<PdhHCounter>, Option<PdhHCounter>) {
    // SAFETY: Las rutas UTF-16 terminan en nulo y los handles de salida son locales válidos.
    unsafe {
        let mut query: PdhHQuery = 0;
        if PdhOpenQueryW(null(), 0, &mut query) != 0 {
            return (None, None, None);
        }

        let mut c_util: PdhHCounter = 0;
        let util_ok = PdhAddEnglishCounterW(
            query,
            a_utf16(r"\Processor Information(_Total)\% Processor Utility").as_ptr(),
            0,
            &mut c_util,
        ) == 0;
        let counter_util = util_ok.then_some(c_util);

        let counter_perf = if incluir_frecuencia {
            let mut c_perf: PdhHCounter = 0;
            let perf_ok = PdhAddEnglishCounterW(
                query,
                a_utf16(r"\Processor Information(_Total)\% Processor Performance").as_ptr(),
                0,
                &mut c_perf,
            ) == 0;
            perf_ok.then_some(c_perf)
        } else {
            None
        };

        if counter_util.is_none() && counter_perf.is_none() {
            PdhCloseQuery(query);
            return (None, None, None);
        }

        // Primera muestra de cebado (PDH requiere 2 muestras para calcular deltas).
        let _ = PdhCollectQueryData(query);
        (Some(query), counter_util, counter_perf)
    }
}

fn leer_valor_pdh(counter: PdhHCounter) -> Option<f64> {
    // SAFETY: `counter` proviene de una consulta PDH activa y `val` se solicita como `PDH_FMT_DOUBLE`.
    unsafe {
        let mut val: PDH_FMT_COUNTERVALUE = zeroed();
        if PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, null_mut(), &mut val) == 0
            && val.CStatus <= 1
            && val.Anonymous.doubleValue.is_finite()
        {
            Some(val.Anonymous.doubleValue)
        } else {
            None
        }
    }
}

fn leer_frecuencia_base_mhz() -> f64 {
    // SAFETY: Los buffers UTF-16 terminan en nulo, `valor` tiene tamaño `u32` y `hkey` se cierra siempre.
    unsafe {
        let mut hkey: HKEY = null_mut();
        let subclave = a_utf16(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            subclave.as_ptr(),
            0,
            KEY_READ,
            &mut hkey,
        ) != 0
        {
            return FRECUENCIA_BASE_POR_DEFECTO_MHZ;
        }
        let nombre = a_utf16("~MHz");
        let mut tipo: u32 = 0;
        let mut valor: u32 = 0;
        let mut tam: u32 = size_of::<u32>() as u32;
        let ok = RegQueryValueExW(
            hkey,
            nombre.as_ptr(),
            null_mut(),
            &mut tipo,
            (&mut valor as *mut u32).cast::<u8>(),
            &mut tam,
        ) == 0
            && tipo == REG_DWORD
            && valor > 0;
        RegCloseKey(hkey);
        if ok {
            valor as f64
        } else {
            FRECUENCIA_BASE_POR_DEFECTO_MHZ
        }
    }
}

fn filetime_a_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn leer_tiempos_sistema() -> Option<(u64, u64)> {
    // SAFETY: Los tres `FILETIME` son locales POD válidos.
    unsafe {
        let mut ocioso: FILETIME = zeroed();
        let mut kernel: FILETIME = zeroed();
        let mut usuario: FILETIME = zeroed();
        if GetSystemTimes(&mut ocioso, &mut kernel, &mut usuario) == 0 {
            return None;
        }
        let o = filetime_a_u64(ocioso);
        let k = filetime_a_u64(kernel);
        let u = filetime_a_u64(usuario);
        Some((k.saturating_add(u), o))
    }
}
