#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod sensores;
mod sistema;
mod ui;

use std::thread;
use std::time::Duration;

use config::ConfigUsuario;

fn main() {
    let esperar = std::env::args().any(|a| a == "--esperar-instancia");
    let sin_elevar = std::env::args().any(|a| a == "--sin-elevar");

    let mut candado = sistema::adquirir_instancia_unica();
    if candado.is_none() && esperar {
        for _ in 0..20 {
            thread::sleep(Duration::from_millis(100));
            candado = sistema::adquirir_instancia_unica();
            if candado.is_some() {
                break;
            }
        }
    }

    let Some(candado_actual) = candado else {
        // Ya hay otra instancia abierta: salir en silencio.
        return;
    };

    let mut cfg = ConfigUsuario::cargar();

    // Si en Windows PawnIO está instalado pero abrimos sin permisos de Administrador,
    // pedimos UAC al abrir para poder leer la temperatura del CPU.
    let _candado = if cfg!(windows)
        && !sin_elevar
        && cfg.elevar_al_abrir
        && !sistema::es_administrador()
        && sensores::pawnio_instalado()
    {
        // Liberamos el candado antes de relanzar para que la instancia elevada entre al instante.
        drop(candado_actual);
        if sistema::relanzar_como_administrador() {
            return;
        }
        // El usuario canceló UAC: continuar normalmente sin temperatura.
        match sistema::adquirir_instancia_unica() {
            Some(c) => c,
            None => return,
        }
    } else {
        candado_actual
    };

    // Primera vez que corre como Administrador: guarda la configuración y registra
    // el inicio automático elevado (Task Scheduler) para no volver a pedir UAC al encender el PC.
    if cfg!(windows) && sistema::es_administrador() && !cfg.autoarranque_inicializado {
        sistema::activar_autoarranque();
        cfg.autoarranque_inicializado = true;
        cfg.guardar();
    }

    sistema::bajar_prioridad_proceso();
    ui::ejecutar();
}
