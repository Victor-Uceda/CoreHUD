//! Lectura de temperatura de CPU en Windows con enfoque de mínimo consumo:
//! 1) PawnIO (`PawnIOLib.dll` + módulo firmado `IntelMSR.bin` embebido) para leer
//!    directamente el sensor digital de CPU Intel (`MSR_IA32_PACKAGE_THERM_STATUS` / `MSR_IA32_THERM_STATUS`).
//! 2) Respaldo PDH `\Thermal Zone Information(*)\High Precision Temperature` o `Temperature`
//!    usando `PdhGetFormattedCounterArrayW` (compatible con wildcards `(*)` y sin WMI).
//! 3) Si no hay sensor disponible, devuelve `None` sin gastar CPU en reintentos y expone
//!    un texto corto de diagnóstico (`Instalar PawnIO` / `Requiere Admin`) para la UI.

use std::borrow::Cow;
use std::ffi::c_char;
use std::fs;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ,
};
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadAffinityMask};

use crate::sistema::{self, a_utf16};

type PdhHQuery = isize;
type PdhHCounter = isize;

type FnPawnioOpen = unsafe extern "system" fn(*mut isize) -> i32;
type FnPawnioLoad = unsafe extern "system" fn(isize, *const u8, usize) -> i32;
type FnPawnioExecute = unsafe extern "system" fn(
    isize,
    *const c_char,
    *const u64,
    usize,
    *mut u64,
    usize,
    *mut usize,
) -> i32;
type FnPawnioClose = unsafe extern "system" fn(isize) -> i32;

const MSR_IA32_MPERF: u64 = 0xE7;
const MSR_IA32_APERF: u64 = 0xE8;
const MSR_IA32_PERF_STATUS: u64 = 0x198;
const MSR_IA32_THERM_STATUS: u64 = 0x19C;
const MSR_IA32_PACKAGE_THERM_STATUS: u64 = 0x1B1;
const MSR_TEMPERATURE_TARGET: u64 = 0x1A2;
const TJ_MAX_POR_DEFECTO: f64 = 100.0;

/// Módulo oficial firmado de `namazso/PawnIO.Modules` (LGPL-2.1-or-later).
/// Puede sobrescribirse colocando `IntelMSR.bin` junto al ejecutable o en la carpeta de PawnIO.
const INTEL_MSR_EMBEBIDO: &[u8] = include_bytes!("../../assets/IntelMSR.bin");

#[derive(Clone, Copy, PartialEq, Eq)]
enum MotivoSinTemp {
    Ninguno,
    FaltaPawnIo,
    RequiereAdmin,
}

enum ResultadoPawnIo {
    Ok(LectorPawnIoIntel),
    NoInstalado,
    SinPermisos,
    NoCompatible,
}

struct LectorPawnIoIntel {
    lib: HMODULE,
    handle: isize,
    fn_execute: FnPawnioExecute,
    fn_close: FnPawnioClose,
    tj_max: f64,
    msr_temp: u64,
    prev_aperf_mperf: Option<(u64, u64)>,
}

impl LectorPawnIoIntel {
    fn intentar_abrir() -> ResultadoPawnIo {
        let Some((lib, dir_dll)) = cargar_pawnio_dll() else {
            return ResultadoPawnIo::NoInstalado;
        };

        // SAFETY: `lib` fue cargado con `LoadLibraryW`; se valida cada puntero devuelto por
        // `GetProcAddress` y los nombres coinciden con la ABI `extern "system"` de `PawnIOLib.h`.
        let (fn_open, fn_load, fn_execute, fn_close) = unsafe {
            let open_ptr = GetProcAddress(lib, c"pawnio_open".as_ptr().cast::<u8>());
            let load_ptr = GetProcAddress(lib, c"pawnio_load".as_ptr().cast::<u8>());
            let exec_ptr = GetProcAddress(lib, c"pawnio_execute".as_ptr().cast::<u8>());
            let close_ptr = GetProcAddress(lib, c"pawnio_close".as_ptr().cast::<u8>());

            let (Some(open_p), Some(load_p), Some(exec_p), Some(close_p)) =
                (open_ptr, load_ptr, exec_ptr, close_ptr)
            else {
                FreeLibrary(lib);
                return ResultadoPawnIo::NoCompatible;
            };

            (
                std::mem::transmute::<unsafe extern "system" fn() -> isize, FnPawnioOpen>(open_p),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, FnPawnioLoad>(load_p),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, FnPawnioExecute>(
                    exec_p,
                ),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, FnPawnioClose>(close_p),
            )
        };

        let mut handle: isize = 0;
        // SAFETY: `fn_open` es un puntero válido obtenido de `PawnIOLib.dll` y `&mut handle` es válido.
        let status_open = unsafe { fn_open(&mut handle) };
        if status_open < 0 || handle == 0 {
            // SAFETY: `lib` fue cargado con éxito y no se usa después de `FreeLibrary`.
            unsafe { FreeLibrary(lib) };
            return if sistema::es_administrador() {
                ResultadoPawnIo::NoCompatible
            } else {
                ResultadoPawnIo::SinPermisos
            };
        }

        let binario = cargar_modulo_intel_msr(dir_dll.as_deref());
        // SAFETY: `handle` fue abierto con éxito y `binario` apunta a un slice válido de bytes.
        let status_load = unsafe { fn_load(handle, binario.as_ptr(), binario.len()) };
        if status_load < 0 {
            // SAFETY: `handle` y `lib` son válidos y dejan de usarse tras liberarse.
            unsafe {
                fn_close(handle);
                FreeLibrary(lib);
            }
            return ResultadoPawnIo::NoCompatible;
        }

        // Leer TjMax una sola vez desde MSR_TEMPERATURE_TARGET (bits 23:16).
        // SAFETY: `handle` tiene cargado `IntelMSR.bin` y `fn_execute` es válido.
        let tj_max = unsafe { leer_msr_raw(fn_execute, handle, MSR_TEMPERATURE_TARGET) }
            .and_then(decodificar_tj_max)
            .unwrap_or(TJ_MAX_POR_DEFECTO);

        // Priorizar temperatura de paquete (0x1B1); respaldo en sensor por núcleo (0x19C).
        let mut lector = Self {
            lib,
            handle,
            fn_execute,
            fn_close,
            tj_max,
            msr_temp: MSR_IA32_PACKAGE_THERM_STATUS,
            prev_aperf_mperf: None,
        };
        lector.prev_aperf_mperf = lector.leer_aperf_mperf();

        if lector.leer_c().is_some() {
            return ResultadoPawnIo::Ok(lector);
        }

        lector.msr_temp = MSR_IA32_THERM_STATUS;
        if lector.leer_c().is_some() {
            ResultadoPawnIo::Ok(lector)
        } else {
            // `Drop` cierra `handle` y libera `lib`.
            ResultadoPawnIo::NoCompatible
        }
    }

    fn leer_c(&self) -> Option<f64> {
        // SAFETY: `self.handle` y `self.fn_execute` son válidos mientras viva `self`.
        let raw = unsafe { leer_msr_raw(self.fn_execute, self.handle, self.msr_temp)? };
        decodificar_temp_msr(raw, self.tj_max)
    }

    fn leer_aperf_mperf(&self) -> Option<(u64, u64)> {
        // SAFETY: `GetCurrentThread()` devuelve el pseudo-handle válido del hilo actual;
        // fijar temporalmente la afinidad al núcleo 0 garantiza que APERF y MPERF se midan
        // siempre en el mismo núcleo lógico entre lecturas consecutivas.
        unsafe {
            let hilo = GetCurrentThread();
            let prev_mask = SetThreadAffinityMask(hilo, 1);
            let aperf = leer_msr_raw(self.fn_execute, self.handle, MSR_IA32_APERF);
            let mperf = leer_msr_raw(self.fn_execute, self.handle, MSR_IA32_MPERF);
            if prev_mask != 0 {
                SetThreadAffinityMask(hilo, prev_mask);
            }
            Some((aperf?, mperf?))
        }
    }

    fn leer_ghz(&mut self, ghz_base: f64) -> Option<f64> {
        if let Some((aperf, mperf)) = self.leer_aperf_mperf() {
            let anterior = self.prev_aperf_mperf.replace((aperf, mperf));
            if let Some((pa, pm)) = anterior {
                if let Some(ghz) = calcular_ghz_aperf_mperf(pa, pm, aperf, mperf, ghz_base) {
                    return Some(ghz);
                }
            }
        }
        // Respaldo inmediato en el primer tick: P-state actual desde MSR_IA32_PERF_STATUS.
        // SAFETY: `self.handle` y `self.fn_execute` son válidos mientras viva `self`.
        let raw = unsafe { leer_msr_raw(self.fn_execute, self.handle, MSR_IA32_PERF_STATUS)? };
        decodificar_freq_msr(raw)
    }
}

impl Drop for LectorPawnIoIntel {
    fn drop(&mut self) {
        // SAFETY: `self.handle` y `self.lib` pertenecen en exclusiva a esta instancia.
        unsafe {
            (self.fn_close)(self.handle);
            FreeLibrary(self.lib);
        }
    }
}

/// SAFETY: `fn_execute` debe ser el símbolo `pawnio_execute` de `PawnIOLib.dll` y `handle`
/// debe ser una sesión activa con el módulo `IntelMSR.bin` cargado.
unsafe fn leer_msr_raw(fn_execute: FnPawnioExecute, handle: isize, msr: u64) -> Option<u64> {
    let input = [msr];
    let mut output = [0u64; 1];
    let mut return_size: usize = 0;
    let status = fn_execute(
        handle,
        c"ioctl_read_msr".as_ptr(),
        input.as_ptr(),
        input.len(),
        output.as_mut_ptr(),
        output.len(),
        &mut return_size,
    );
    if status >= 0 && return_size >= 1 {
        Some(output[0])
    } else {
        None
    }
}

/// Indica rápidamente si `PawnIOLib.dll` existe en el sistema (sin cargar el driver).
pub fn pawnio_instalado() -> bool {
    rutas_candidatas_pawnio_dll()
        .into_iter()
        .any(|p| p.exists())
}

fn rutas_candidatas_pawnio_dll() -> Vec<PathBuf> {
    let mut candidatos: Vec<PathBuf> = Vec::with_capacity(3);
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidatos.push(dir.join("PawnIOLib.dll"));
        }
    }
    if let Some(dir_reg) = leer_directorio_instalacion_pawnio() {
        candidatos.push(dir_reg.join("PawnIOLib.dll"));
    }
    candidatos.push(PathBuf::from(r"C:\Program Files\PawnIO\PawnIOLib.dll"));
    candidatos
}

fn cargar_pawnio_dll() -> Option<(HMODULE, Option<PathBuf>)> {
    for ruta in rutas_candidatas_pawnio_dll() {
        if !ruta.exists() {
            continue;
        }
        let w = a_utf16(&ruta.to_string_lossy());
        // SAFETY: `w` es una ruta UTF-16 terminada en nulo.
        let lib = unsafe { LoadLibraryW(w.as_ptr()) };
        if !lib.is_null() {
            let dir = ruta.parent().map(Path::to_path_buf);
            return Some((lib, dir));
        }
    }

    // Último intento: dejar que Windows resuelva `PawnIOLib.dll` en PATH / System32.
    let nombre = a_utf16("PawnIOLib.dll");
    // SAFETY: `nombre` es UTF-16 terminado en nulo.
    let lib = unsafe { LoadLibraryW(nombre.as_ptr()) };
    if !lib.is_null() {
        Some((lib, None))
    } else {
        None
    }
}

fn leer_directorio_instalacion_pawnio() -> Option<PathBuf> {
    let subclave = a_utf16(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO");
    let valor = a_utf16("InstallLocation");

    // SAFETY: Buffers UTF-16 terminados en nulo; `hkey` se cierra antes de salir.
    unsafe {
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            subclave.as_ptr(),
            0,
            KEY_READ,
            &mut hkey,
        ) != 0
        {
            return None;
        }
        let mut tipo: u32 = 0;
        let mut tam_bytes: u32 = 0;
        let rc = RegQueryValueExW(
            hkey,
            valor.as_ptr(),
            null_mut(),
            &mut tipo,
            null_mut(),
            &mut tam_bytes,
        );
        if rc != 0 || tipo != REG_SZ || tam_bytes < 2 {
            RegCloseKey(hkey);
            return None;
        }

        let mut buf = vec![0u16; (tam_bytes as usize).div_ceil(2)];
        let rc2 = RegQueryValueExW(
            hkey,
            valor.as_ptr(),
            null_mut(),
            &mut tipo,
            buf.as_mut_ptr().cast::<u8>(),
            &mut tam_bytes,
        );
        RegCloseKey(hkey);
        if rc2 != 0 {
            return None;
        }

        let fin = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let texto = String::from_utf16_lossy(&buf[..fin]).trim().to_string();
        if texto.is_empty() {
            None
        } else {
            Some(PathBuf::from(texto))
        }
    }
}

fn cargar_modulo_intel_msr(dir_dll: Option<&Path>) -> Cow<'static, [u8]> {
    let mut carpetas: Vec<PathBuf> = Vec::with_capacity(3);
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            carpetas.push(dir.to_path_buf());
        }
    }
    if let Some(dir) = dir_dll {
        carpetas.push(dir.to_path_buf());
    }
    carpetas.push(PathBuf::from(r"C:\Program Files\PawnIO"));

    for dir in carpetas {
        for nombre in ["IntelMSR.bin", r"modules\IntelMSR.bin"] {
            let candidato = dir.join(nombre);
            if let Ok(bytes) = fs::read(&candidato) {
                if !bytes.is_empty() {
                    return Cow::Owned(bytes);
                }
            }
        }
    }
    Cow::Borrowed(INTEL_MSR_EMBEBIDO)
}

/// Decodifica TjMax (°C) desde `MSR_TEMPERATURE_TARGET` (bits 23:16).
pub(crate) fn decodificar_tj_max(raw: u64) -> Option<f64> {
    let valor = ((raw >> 16) & 0xFF) as f64;
    if (60.0..=125.0).contains(&valor) {
        Some(valor)
    } else {
        None
    }
}

/// Decodifica la temperatura (°C) desde `MSR_IA32_THERM_STATUS` o `MSR_IA32_PACKAGE_THERM_STATUS`.
pub(crate) fn decodificar_temp_msr(raw: u64, tj_max: f64) -> Option<f64> {
    // Bit 31 indica lectura válida; bits 22:16 son el delta digital respecto a TjMax.
    let valido = (raw & (1 << 31)) != 0;
    if !valido {
        return None;
    }
    let delta = ((raw >> 16) & 0x7F) as f64;
    let temp = tj_max - delta;
    if (0.0..=140.0).contains(&temp) {
        Some(temp)
    } else {
        None
    }
}

/// Calcula la frecuencia efectiva real (GHz) a partir del delta de `APERF` / `MPERF`.
pub(crate) fn calcular_ghz_aperf_mperf(
    prev_aperf: u64,
    prev_mperf: u64,
    actual_aperf: u64,
    actual_mperf: u64,
    ghz_base: f64,
) -> Option<f64> {
    let d_aperf = actual_aperf.wrapping_sub(prev_aperf);
    let d_mperf = actual_mperf.wrapping_sub(prev_mperf);
    if d_mperf == 0 {
        return None;
    }
    let ghz = ghz_base * (d_aperf as f64) / (d_mperf as f64);
    if ghz.is_finite() && (0.2..=8.0).contains(&ghz) {
        Some(ghz)
    } else {
        None
    }
}

/// Decodifica la frecuencia actual (GHz) desde `MSR_IA32_PERF_STATUS` (bits 15:8 × 100 MHz).
pub(crate) fn decodificar_freq_msr(raw: u64) -> Option<f64> {
    let ratio = ((raw >> 8) & 0xFF) as f64;
    let ghz = ratio * 0.1;
    if (0.2..=8.0).contains(&ghz) {
        Some(ghz)
    } else {
        None
    }
}

/// Convierte una lectura PDH de Thermal Zone (Kelvin o décimas de Kelvin) a °C.
pub(crate) fn kelvin_a_celsius(valor: f64, alta_precision: bool) -> Option<f64> {
    if !valor.is_finite() {
        return None;
    }
    let kelvin = if alta_precision { valor / 10.0 } else { valor };
    let celsius = kelvin - 273.15;
    if (5.0..=135.0).contains(&celsius) {
        Some(celsius)
    } else {
        None
    }
}

struct LectorPdhTermico {
    query: PdhHQuery,
    counter: PdhHCounter,
    alta_precision: bool,
    // Buffer alineado a 8 bytes (`u64`) reutilizado en cada tick para `PdhGetFormattedCounterArrayW`.
    buffer: Vec<u64>,
}

impl LectorPdhTermico {
    fn intentar_abrir() -> Option<Self> {
        const RUTAS: &[(&str, bool)] = &[
            (
                r"\Thermal Zone Information(*)\High Precision Temperature",
                true,
            ),
            (r"\Thermal Zone Information(*)\Temperature", false),
        ];

        for &(ruta_str, alta_precision) in RUTAS {
            if let Some(lector) = Self::abrir_ruta(ruta_str, alta_precision) {
                return Some(lector);
            }
        }
        None
    }

    fn abrir_ruta(ruta_str: &str, alta_precision: bool) -> Option<Self> {
        let ruta = a_utf16(ruta_str);
        // SAFETY: `ruta` es UTF-16 terminado en nulo; si falla la inicialización se cierra `query`.
        let mut lector = unsafe {
            let mut query: PdhHQuery = 0;
            if PdhOpenQueryW(null(), 0, &mut query) != 0 {
                return None;
            }
            let mut counter: PdhHCounter = 0;
            if PdhAddEnglishCounterW(query, ruta.as_ptr(), 0, &mut counter) != 0 {
                PdhCloseQuery(query);
                return None;
            }
            if PdhCollectQueryData(query) != 0 {
                PdhCloseQuery(query);
                return None;
            }
            Self {
                query,
                counter,
                alta_precision,
                buffer: Vec::new(),
            }
        };

        if lector.leer_c().is_some() {
            Some(lector)
        } else {
            None
        }
    }

    fn leer_c(&mut self) -> Option<f64> {
        // SAFETY: `self.query` y `self.counter` son handles PDH válidos; `self.buffer` tiene
        // alineación de 8 bytes suficiente para `PDH_FMT_COUNTERVALUE_ITEM_W` y se redimensiona
        // al tamaño exacto reportado por PDH antes de leer los `item_count` elementos escritos.
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }

            let mut tam_bytes: u32 = (self.buffer.len() * size_of::<u64>()) as u32;
            let mut item_count: u32 = 0;
            let mut ptr = if self.buffer.is_empty() {
                null_mut()
            } else {
                self.buffer
                    .as_mut_ptr()
                    .cast::<PDH_FMT_COUNTERVALUE_ITEM_W>()
            };

            let mut status = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut tam_bytes,
                &mut item_count,
                ptr,
            );

            if status == PDH_MORE_DATA && tam_bytes > 0 {
                let n_u64 = (tam_bytes as usize).div_ceil(size_of::<u64>());
                self.buffer.resize(n_u64, 0);
                ptr = self
                    .buffer
                    .as_mut_ptr()
                    .cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
                status = PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut tam_bytes,
                    &mut item_count,
                    ptr,
                );
            }

            if status != 0 || item_count == 0 || ptr.is_null() {
                return None;
            }

            let items = std::slice::from_raw_parts(ptr, item_count as usize);
            let mut max_temp: Option<f64> = None;
            for item in items {
                if item.FmtValue.CStatus != 0 {
                    continue;
                }
                let val = item.FmtValue.Anonymous.doubleValue;
                if let Some(c) = kelvin_a_celsius(val, self.alta_precision) {
                    max_temp = Some(max_temp.map_or(c, |prev| prev.max(c)));
                }
            }
            max_temp
        }
    }
}

impl Drop for LectorPdhTermico {
    fn drop(&mut self) {
        // SAFETY: `self.query` es un handle PDH válido propiedad de esta instancia.
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

pub struct LectorTemperaturaWindows {
    pawnio: Option<LectorPawnIoIntel>,
    pdh: Option<LectorPdhTermico>,
    motivo_sin_temp: MotivoSinTemp,
}

impl LectorTemperaturaWindows {
    pub fn nuevo() -> Self {
        match LectorPawnIoIntel::intentar_abrir() {
            ResultadoPawnIo::Ok(pawnio) => Self {
                pawnio: Some(pawnio),
                pdh: None,
                motivo_sin_temp: MotivoSinTemp::Ninguno,
            },
            otro => {
                let pdh = LectorPdhTermico::intentar_abrir();
                let motivo_sin_temp = if pdh.is_some() {
                    MotivoSinTemp::Ninguno
                } else {
                    match otro {
                        ResultadoPawnIo::NoInstalado => MotivoSinTemp::FaltaPawnIo,
                        ResultadoPawnIo::SinPermisos => MotivoSinTemp::RequiereAdmin,
                        ResultadoPawnIo::NoCompatible | ResultadoPawnIo::Ok(_) => {
                            MotivoSinTemp::Ninguno
                        }
                    }
                };
                Self {
                    pawnio: None,
                    pdh,
                    motivo_sin_temp,
                }
            }
        }
    }

    pub fn tiene_pawnio(&self) -> bool {
        self.pawnio.is_some()
    }

    pub fn leer_ghz(&mut self, ghz_base: f64) -> Option<f64> {
        self.pawnio.as_mut().and_then(|p| p.leer_ghz(ghz_base))
    }

    pub fn leer_c(&mut self) -> Option<f64> {
        if let Some(ref p) = self.pawnio {
            if let Some(c) = p.leer_c() {
                return Some(c);
            }
        }
        if let Some(ref mut pdh) = self.pdh {
            return pdh.leer_c();
        }
        None
    }

    pub fn detalle_estado(&self) -> &'static str {
        match self.motivo_sin_temp {
            MotivoSinTemp::Ninguno => "",
            MotivoSinTemp::FaltaPawnIo => "Instalar PawnIO",
            MotivoSinTemp::RequiereAdmin => "Requiere Admin",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodifica_tj_max_en_rango() {
        // Bits 23:16 = 100 (0x64)
        assert_eq!(decodificar_tj_max(100u64 << 16), Some(100.0));
        // Fuera de rango (ej. 0 o 200)
        assert_eq!(decodificar_tj_max(0), None);
        assert_eq!(decodificar_tj_max(200u64 << 16), None);
    }

    #[test]
    fn decodifica_temp_msr_valido_e_invalido() {
        // Bit 31 = 1, delta = 42 => 100 - 42 = 58 C
        let raw_valido = (1u64 << 31) | (42u64 << 16);
        assert_eq!(decodificar_temp_msr(raw_valido, 100.0), Some(58.0));

        // Bit 31 = 0 => lectura inválida
        let raw_invalido = 42u64 << 16;
        assert_eq!(decodificar_temp_msr(raw_invalido, 100.0), None);
    }

    #[test]
    fn convierte_kelvin_pdh_normal_y_alta_precision() {
        let normal = kelvin_a_celsius(318.0, false).unwrap();
        assert!((normal - 44.85).abs() < 1e-6);

        let alta = kelvin_a_celsius(3185.0, true).unwrap();
        assert!((alta - 45.35).abs() < 1e-6);

        assert_eq!(kelvin_a_celsius(0.0, false), None);
        assert_eq!(kelvin_a_celsius(f64::NAN, true), None);
    }

    #[test]
    fn calcula_ghz_desde_aperf_mperf() {
        // Base 1.20 GHz, ratio APERF/MPERF = 2.5 => 3.00 GHz
        let ghz = calcular_ghz_aperf_mperf(1000, 1000, 3500, 2000, 1.20).unwrap();
        assert!((ghz - 3.0).abs() < 1e-6);
        assert_eq!(calcular_ghz_aperf_mperf(100, 200, 100, 200, 1.20), None);
    }

    #[test]
    fn decodifica_freq_msr_valido_y_limites() {
        // Ratio 34 => 3.4 GHz
        let ghz = decodificar_freq_msr(34u64 << 8).unwrap();
        assert!((ghz - 3.4).abs() < 1e-6);
        assert_eq!(decodificar_freq_msr(0), None);
    }

    #[test]
    fn modulo_intel_msr_embebido_no_esta_vacio() {
        assert!(!INTEL_MSR_EMBEBIDO.is_empty());
    }
}
