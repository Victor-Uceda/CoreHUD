//! Integracion nativa para Windows: Mutex, prioridad BelowNormal y Task Scheduler (1 solo UAC).

use std::mem::{size_of, zeroed};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, OpenProcessToken, ReleaseMutex, SetPriorityClass,
    WaitForSingleObject, BELOW_NORMAL_PRIORITY_CLASS,
};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};

use crate::config::{NOMBRE_MUTEX, NOMBRE_TAREA_WINDOWS};
use crate::sistema::a_utf16;

const CREATE_NO_WINDOW: u32 = 0x08000000;

pub struct CandadoWindows {
    handle: HANDLE,
}

impl CandadoWindows {
    pub fn adquirir() -> Option<Self> {
        for prefijo in [r"Global\", r"Local\"] {
            let nombre = a_utf16(&format!("{prefijo}{NOMBRE_MUTEX}"));
            // SAFETY: `nombre` es UTF-16 terminado en nulo y `null()` usa permisos por defecto.
            unsafe {
                let h = CreateMutexW(null(), 1, nombre.as_ptr());
                if h.is_null() {
                    continue;
                }
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    CloseHandle(h);
                    return None;
                }
                return Some(Self { handle: h });
            }
        }
        None
    }
}

impl Drop for CandadoWindows {
    fn drop(&mut self) {
        // SAFETY: `self.handle` fue creado por `CreateMutexW` y pertenece en exclusiva a esta instancia.
        unsafe {
            ReleaseMutex(self.handle);
            CloseHandle(self.handle);
        }
    }
}

pub fn bajar_prioridad() {
    // SAFETY: `GetCurrentProcess` devuelve el pseudo-handle siempre válido del proceso actual.
    unsafe {
        let _ = SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
    }
}

pub fn es_administrador() -> bool {
    // SAFETY: Los punteros de salida son variables locales válidas y el token se cierra antes de salir.
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevacion: TOKEN_ELEVATION = zeroed();
        let mut tam: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevacion as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut tam,
        ) != 0;
        CloseHandle(token);
        ok && elevacion.TokenIsElevated != 0
    }
}

pub fn relanzar_como_administrador() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let exe_w = a_utf16(&exe.to_string_lossy());
    let verb_w = a_utf16("runas");
    let params_w = a_utf16("--esperar-instancia --sin-elevar");
    // SAFETY: Todos los buffers UTF-16 (`exe_w`, `verb_w`, `params_w`) viven durante la llamada.
    unsafe {
        let mut info: SHELLEXECUTEINFOW = zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.lpVerb = verb_w.as_ptr();
        info.lpFile = exe_w.as_ptr();
        info.lpParameters = params_w.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        ShellExecuteExW(&mut info) != 0
    }
}

pub fn autoarranque_activado() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let ruta_actual = exe.to_string_lossy().to_lowercase();

    let salida = Command::new("schtasks.exe")
        .args(["/Query", "/TN", NOMBRE_TAREA_WINDOWS, "/FO", "LIST", "/V"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    match salida {
        Ok(out) if out.status.success() => {
            let texto = String::from_utf8_lossy(&out.stdout).to_lowercase();
            texto.contains(&ruta_actual)
        }
        _ => false,
    }
}

pub fn activar_autoarranque() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let ruta = exe.to_string_lossy();
    let args = format!(
        "/Create /F /SC ONLOGON /RL HIGHEST /TN \"{NOMBRE_TAREA_WINDOWS}\" /TR \"\\\"{ruta}\\\"\""
    );
    ejecutar_schtasks_elevado(&args);
}

pub fn desactivar_autoarranque() {
    let args = format!("/Delete /F /TN \"{NOMBRE_TAREA_WINDOWS}\"");
    ejecutar_schtasks_elevado(&args);
}

fn ejecutar_schtasks_elevado(args: &str) {
    if es_administrador() {
        let _ = Command::new("schtasks.exe")
            .raw_arg(args)
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        return;
    }

    // Pide UAC una sola vez para crear o borrar la tarea programada.
    let verb_w = a_utf16("runas");
    let file_w = a_utf16("schtasks.exe");
    let params_w = a_utf16(args);
    // SAFETY: Los buffers UTF-16 viven durante `ShellExecuteExW` y `hProcess` se cierra tras esperar.
    unsafe {
        let mut info: SHELLEXECUTEINFOW = zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb_w.as_ptr();
        info.lpFile = file_w.as_ptr();
        info.lpParameters = params_w.as_ptr();
        info.nShow = SW_HIDE;
        if ShellExecuteExW(&mut info) != 0 && !info.hProcess.is_null() {
            // Espera hasta 10 segundos a que schtasks termine para que el menu refleje el estado real.
            WaitForSingleObject(info.hProcess, 10_000);
            CloseHandle(info.hProcess);
        }
    }
}
