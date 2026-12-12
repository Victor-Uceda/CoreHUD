//! Bandeja del sistema (system tray) multiplataforma:
//! - Windows: `tray-icon` (Win32 nativo, bombeado por el loop de mensajes de FLTK).
//! - Linux: `ksni` (StatusNotifierItem por D-Bus, sin GTK).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccionBandeja {
    Mostrar,
    AlternarVisible,
    AlternarAutoarranque,
    ReiniciarComoAdmin,
    Salir,
}

#[cfg(windows)]
mod impl_os {
    use super::AccionBandeja;
    use std::sync::mpsc::{self, Receiver};
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem};
    use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

    use crate::config::NOMBRE_APP;
    use crate::sistema;

    pub struct Bandeja {
        icono: Option<TrayIcon>,
        item_arranque: CheckMenuItem,
        rx_acciones: Receiver<AccionBandeja>,
    }

    impl Bandeja {
        pub fn crear(arranque_activo: bool) -> Self {
            let menu = Menu::new();
            let item_mostrar = MenuItem::new("Mostrar", true, None);
            let item_arranque =
                CheckMenuItem::new("Iniciar con Windows", true, arranque_activo, None);
            let item_salir = MenuItem::new("Salir", true, None);

            let id_mostrar = item_mostrar.id().clone();
            let id_arranque = item_arranque.id().clone();
            let id_salir = item_salir.id().clone();

            let _ = menu.append(&item_mostrar);
            let _ = menu.append(&item_arranque);

            let id_admin = if !sistema::es_administrador() {
                let item_admin = MenuItem::new("Reiniciar como Administrador (temp)", true, None);
                let id = item_admin.id().clone();
                let _ = menu.append(&item_admin);
                Some(id)
            } else {
                None
            };

            let _ = menu.append(&item_salir);

            let (tx, rx_acciones) = mpsc::channel();
            let tx_dbl = tx.clone();
            TrayIconEvent::set_event_handler(Some(move |ev| {
                if let TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } = ev
                {
                    let _ = tx_dbl.send(AccionBandeja::AlternarVisible);
                    fltk::app::awake();
                }
            }));

            MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
                let accion = if ev.id == id_mostrar {
                    Some(AccionBandeja::Mostrar)
                } else if ev.id == id_arranque {
                    Some(AccionBandeja::AlternarAutoarranque)
                } else if id_admin.as_ref() == Some(&ev.id) {
                    Some(AccionBandeja::ReiniciarComoAdmin)
                } else if ev.id == id_salir {
                    Some(AccionBandeja::Salir)
                } else {
                    None
                };
                if let Some(a) = accion {
                    let _ = tx.send(a);
                    fltk::app::awake();
                }
            }));

            let icono = crear_icono_rgba().and_then(|ic| {
                TrayIconBuilder::new()
                    .with_menu(Box::new(menu))
                    .with_tooltip(NOMBRE_APP)
                    .with_icon(ic)
                    .build()
                    .ok()
            });

            Self {
                icono,
                item_arranque,
                rx_acciones,
            }
        }

        pub fn recoger_acciones(&mut self, salida: &mut Vec<AccionBandeja>) {
            while let Ok(a) = self.rx_acciones.try_recv() {
                salida.push(a);
            }
        }

        pub fn sincronizar_autoarranque(&self, activo: bool) {
            self.item_arranque.set_checked(activo);
        }

        pub fn actualizar_tooltip(&self, texto: &str) {
            if let Some(ref ic) = self.icono {
                let _ = ic.set_tooltip(Some(texto));
            }
        }

        pub fn ocultar(&mut self) {
            self.icono = None;
        }
    }

    /// Genera un icono limpio de 16x16 en memoria (sin archivos .ico externos).
    fn crear_icono_rgba() -> Option<Icon> {
        let mut rgba = vec![0u8; 16 * 16 * 4];
        for y in 0..16 {
            for x in 0..16 {
                let i = (y * 16 + x) * 4;
                let borde = x == 0 || x == 15 || y == 0 || y == 15;
                let centro = (4..=11).contains(&x) && (4..=11).contains(&y);
                let (r, g, b) = if borde {
                    (0x1E, 0x90, 0xFF)
                } else if centro {
                    (0x32, 0xCD, 0x32)
                } else {
                    (0x1E, 0x1E, 0x1E)
                };
                rgba[i] = r;
                rgba[i + 1] = g;
                rgba[i + 2] = b;
                rgba[i + 3] = 255;
            }
        }
        Icon::from_rgba(rgba, 16, 16).ok()
    }
}

#[cfg(target_os = "linux")]
mod impl_os {
    use super::AccionBandeja;
    use ksni::menu::{CheckmarkItem, StandardItem};
    use ksni::{Handle, MenuItem, Tray, TrayMethods};
    use std::sync::mpsc::{self, Receiver, Sender};

    use crate::config::NOMBRE_APP;

    struct MiTray {
        tx: Sender<AccionBandeja>,
        arranque_activo: bool,
        tooltip: String,
    }

    impl Tray for MiTray {
        fn id(&self) -> String {
            NOMBRE_APP.to_lowercase()
        }

        fn title(&self) -> String {
            self.tooltip.clone()
        }

        fn icon_name(&self) -> String {
            "utilities-system-monitor".to_string()
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            let _ = self.tx.send(AccionBandeja::AlternarVisible);
            fltk::app::awake();
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            vec![
                MenuItem::Standard(StandardItem {
                    label: "Mostrar".into(),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(AccionBandeja::Mostrar);
                        fltk::app::awake();
                    }),
                    ..Default::default()
                }),
                MenuItem::Checkmark(CheckmarkItem {
                    label: "Iniciar con el sistema".into(),
                    checked: self.arranque_activo,
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(AccionBandeja::AlternarAutoarranque);
                        fltk::app::awake();
                    }),
                    ..Default::default()
                }),
                MenuItem::Standard(StandardItem {
                    label: "Salir".into(),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(AccionBandeja::Salir);
                        fltk::app::awake();
                    }),
                    ..Default::default()
                }),
            ]
        }
    }

    pub struct Bandeja {
        handle: Option<Handle<MiTray>>,
        rx: Receiver<AccionBandeja>,
    }

    impl Bandeja {
        pub fn crear(arranque_activo: bool) -> Self {
            let (tx, rx) = mpsc::channel();
            let tray = MiTray {
                tx,
                arranque_activo,
                tooltip: NOMBRE_APP.to_string(),
            };
            let handle = tray.spawn().ok();
            Self { handle, rx }
        }

        pub fn recoger_acciones(&mut self, salida: &mut Vec<AccionBandeja>) {
            while let Ok(a) = self.rx.try_recv() {
                salida.push(a);
            }
        }

        pub fn sincronizar_autoarranque(&self, activo: bool) {
            if let Some(ref h) = self.handle {
                h.update(|t| t.arranque_activo = activo);
            }
        }

        pub fn actualizar_tooltip(&self, texto: &str) {
            if let Some(ref h) = self.handle {
                let s = texto.to_string();
                h.update(move |t| t.tooltip = s);
            }
        }

        pub fn ocultar(&mut self) {
            if let Some(h) = self.handle.take() {
                h.shutdown();
            }
        }
    }
}

pub use impl_os::Bandeja;
