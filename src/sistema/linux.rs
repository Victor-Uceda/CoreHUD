//! Integracion nativa para Linux: flock, nice +10 y ~/.config/autostart/*.desktop.

use std::fs::{self, File, OpenOptions};
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;

use crate::config::NOMBRE_APP;

pub struct CandadoLinux {
    _archivo: File,
}

impl CandadoLinux {
    pub fn adquirir() -> Option<Self> {
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        let ruta = dir.join("monitor-cpu.lock");
        let archivo = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(ruta)
            .ok()?;
        // SAFETY: `archivo` posee un descriptor válido abierto y `flock` no retiene referencias.
        let rc = unsafe { libc::flock(archivo.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc == 0 {
            Some(Self { _archivo: archivo })
        } else {
            None
        }
    }
}

pub fn bajar_prioridad() {
    // SAFETY: `setpriority` sobre `PRIO_PROCESS` con `who = 0` ajusta el proceso actual de forma segura.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
}

fn ruta_desktop_autostart() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("autostart").join("monitor-cpu.desktop"))
}

pub fn autoarranque_activado() -> bool {
    let (Some(ruta_desktop), Ok(exe)) = (ruta_desktop_autostart(), std::env::current_exe()) else {
        return false;
    };
    let Ok(contenido) = fs::read_to_string(ruta_desktop) else {
        return false;
    };
    let esperado = format!("Exec=\"{}\"", exe.to_string_lossy());
    contenido.lines().any(|l| l.trim() == esperado)
}

pub fn activar_autoarranque() {
    let (Some(ruta_desktop), Ok(exe)) = (ruta_desktop_autostart(), std::env::current_exe()) else {
        return;
    };
    if let Some(dir) = ruta_desktop.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let contenido = format!(
        "[Desktop Entry]\nType=Application\nName={NOMBRE_APP}\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\n",
        exe.to_string_lossy()
    );
    let _ = fs::write(ruta_desktop, contenido);
}

pub fn desactivar_autoarranque() {
    if let Some(ruta_desktop) = ruta_desktop_autostart() {
        let _ = fs::remove_file(ruta_desktop);
    }
}
