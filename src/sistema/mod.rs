//! Integracion con el sistema operativo:
//! - Instancia unica (Mutex en Windows, flock en Linux)
//! - Prioridad baja de proceso
//! - Inicio automatico con el sistema (con 1 solo UAC via Programador de tareas en Windows)

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

/// Guardia de instancia unica: libera el bloqueo automaticamente al cerrar el proceso.
pub struct CandadoInstancia {
    #[cfg(windows)]
    _inner: windows::CandadoWindows,
    #[cfg(target_os = "linux")]
    _inner: linux::CandadoLinux,
}

/// Intenta adquirir el bloqueo de instancia unica. Devuelve `None` si ya hay otra copia abierta.
pub fn adquirir_instancia_unica() -> Option<CandadoInstancia> {
    #[cfg(windows)]
    {
        windows::CandadoWindows::adquirir().map(|_inner| CandadoInstancia { _inner })
    }
    #[cfg(target_os = "linux")]
    {
        linux::CandadoLinux::adquirir().map(|_inner| CandadoInstancia { _inner })
    }
}

/// Baja la prioridad del proceso para nunca competir con juegos o apps pesadas.
pub fn bajar_prioridad_proceso() {
    #[cfg(windows)]
    windows::bajar_prioridad();
    #[cfg(target_os = "linux")]
    linux::bajar_prioridad();
}

/// Indica si el proceso corre con privilegios elevados (Administrador en Windows).
pub fn es_administrador() -> bool {
    #[cfg(windows)]
    {
        windows::es_administrador()
    }
    #[cfg(target_os = "linux")]
    {
        false
    }
}

/// Relanza la aplicacion como Administrador (solo Windows). Devuelve true si se lanzo.
pub fn relanzar_como_administrador() -> bool {
    #[cfg(windows)]
    {
        windows::relanzar_como_administrador()
    }
    #[cfg(target_os = "linux")]
    {
        false
    }
}

/// Convierte una cadena Rust a UTF-16 terminada en nulo para APIs Win32 `*W`.
#[cfg(windows)]
pub fn a_utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Comprueba si el autoarranque esta activado y apunta exactamente a este ejecutable.
pub fn autoarranque_activado() -> bool {
    #[cfg(windows)]
    {
        windows::autoarranque_activado()
    }
    #[cfg(target_os = "linux")]
    {
        linux::autoarranque_activado()
    }
}

/// Activa el inicio automatico con el sistema.
pub fn activar_autoarranque() {
    #[cfg(windows)]
    windows::activar_autoarranque();
    #[cfg(target_os = "linux")]
    linux::activar_autoarranque();
}

/// Desactiva el inicio automatico con el sistema.
pub fn desactivar_autoarranque() {
    #[cfg(windows)]
    windows::desactivar_autoarranque();
    #[cfg(target_os = "linux")]
    linux::desactivar_autoarranque();
}
