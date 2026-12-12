# Monitor CPU

![Version](https://img.shields.io/badge/version-2.0.0-1f6feb)
![Rust](https://img.shields.io/badge/Rust-2021-orange)
![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-lightgrey)

Widget flotante minimalista y multiplataforma (**Windows** y **Linux**) escrito en **Rust**, diseñado para monitorear en tiempo real la frecuencia, carga, temperatura, memoria y batería del equipo con **consumo prácticamente nulo** de CPU, GPU y RAM.


<img width="562" height="404" alt="image" src="https://github.com/user-attachments/assets/fc3fbd4f-4e29-4b3b-8aba-01dd802e66ed" />

---

## Características

- **Métricas en tiempo real:** frecuencia de CPU (**GHz**) con historial gráfico de 60 segundos, uso de **CPU (%)**, **temperatura (°C)**, **RAM** (% y GB) y **batería** (% y estado de carga).
- **Interfaz minimalista (`316 × 240 px`):** superficie oscura neutra sin barra del sistema operativo, redimensionable, maximizable, arrastrable desde cualquier zona y con controles discretos (`─ □ ×`) en la esquina superior derecha.
- **Mínimo consumo real:**
  - **0% GPU:** renderizado 100% por software ligero mediante FLTK (sin WebView, sin Electron, sin compositor GPU).
  - **0 polling en reposo:** bucle guiado por eventos (`fltk::app::awake()`) para la bandeja del sistema.
  - **Muestreo adaptativo:** 1 s con la ventana visible, 5 s oculta/minimizada, batería cacheada cada 30 ciclos y tooltip de bandeja actualizado solo cuando está oculta.
  - **Huella mínima:** binario nativo único (~2.3 MB en release), ~6.5 MB de memoria privada (~13 MB WS en Windows) y prioridad de proceso reducida (`BelowNormal` en Windows / `nice +10` en Linux).
- **Instancia única garantizada:** `Mutex` nativo en Windows y `flock` en Linux.
- **Inicio automático con el sistema:** Programador de tareas en Windows (`/RL HIGHEST`, sin repetir avisos UAC al iniciar sesión) y archivo `.desktop` XDG en Linux.

---

## Cómo lee los sensores (sin sobrecarga)

| Métrica | Windows | Linux |
|---|---|---|
| **Frecuencia (GHz)** | Delta hardware `MSR_IA32_APERF` / `MPERF` (`0xE8`/`0xE7`) vía PawnIO (~8 µs, sin PDH). Respaldo `0x198` y PDH. | `/sys/devices/system/cpu/cpu*/cpufreq/scaling_cur_freq` (respaldo `/proc/cpuinfo`). |
| **Uso de CPU (%)** | `GetSystemTimes` escalado por relación de frecuencia efectiva/base (equivalente a `% Processor Utility` del Administrador de tareas, sin PDH). | `/proc/stat` (delta acumulado). |
| **Temperatura (°C)** | `MSR_IA32_PACKAGE_THERM_STATUS` (`0x1B1`) / `0x19C` vía PawnIO + `IntelMSR.bin` embebido. Respaldo PDH `Thermal Zone Information` (`PdhGetFormattedCounterArrayW`). | `/sys/class/hwmon` (`coretemp`, `k10temp`, `zenpower`, `cpu_thermal`, `acpitz`; respaldo `/sys/class/thermal`). |
| **RAM** | `GlobalMemoryStatusEx`. | `/proc/meminfo` (`MemTotal` / `MemAvailable`). |
| **Batería** | `GetSystemPowerStatus`. | `/sys/class/power_supply/*` (`type=Battery`). |

---

## Temperatura de CPU

### Linux
Funciona de inmediato sin permisos de `root` leyendo los sensores expuestos por el kernel en `/sys/class/hwmon` y `/sys/class/thermal`.

### Windows
En procesadores Intel modernos (especialmente portátiles con **Intel Dynamic Tuning / DPTF**), el firmware no publica zonas térmicas ACPI estándar en Windows y leer la temperatura digital interna (`MSR`) requiere un driver firmado de kernel —el mismo motivo por el que herramientas como MSI Afterburner o HWiNFO instalan su propio driver—.

Monitor CPU utiliza **[PawnIO](https://pawnio.eu/)** (driver moderno firmado, sandboxed y compatible con Windows Defender y anti-cheats) con el módulo oficial `IntelMSR.bin` **ya embebido en el ejecutable**:

1. Instala PawnIO una sola vez:
   ```powershell
   winget install namazso.PawnIO
   ```
2. Abre `MonitorCpu.exe`:
   - Si PawnIO está instalado, la aplicación solicita permisos de Administrador (UAC) automáticamente al abrir para acceder al sensor de temperatura.
   - La primera vez que inicia elevada, guarda la preferencia en `%APPDATA%\MonitorCpu\config.ini` y registra la tarea programada `MonitorCpu_Autoarranque` para que **al iniciar sesión en Windows arranque siempre con temperatura sin volver a mostrar avisos UAC**.
   - Si rechazas UAC, se abre igualmente sin temperatura (`Requiere Admin`); puedes elevarla después desde la bandeja (**"Reiniciar como Administrador (temp)"**) o desactivar **"Iniciar con Windows"** cuando quieras (la app respeta tu elección).
   - Opcionalmente, puedes sobrescribir el módulo embebido colocando un `IntelMSR.bin` propio junto al `.exe` o en la carpeta de instalación de PawnIO.

---

## Compilación y pruebas

### Requisitos
- [Rust](https://rustup.rs/) (edition 2021)
- En **Linux**, dependencias de desarrollo de FLTK/X11/Wayland según tu distribución (con `fltk-bundled` la biblioteca FLTK ya viene precompilada).

### Comandos

```bash
# Compilar binario optimizado (LTO + strip)
cargo build --release

# Ejecutar pruebas unitarias
cargo test

# Verificar formato y análisis estático estricto
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

El binario generado queda en:
- **Windows:** `target/release/MonitorCpu.exe`
- **Linux:** `target/release/MonitorCpu`

---

## Uso y configuración

- **Mover ventana:** arrastra desde cualquier área libre del widget.
- **Redimensionar:** arrastra desde la esquina inferior derecha.
- **Maximizar / restaurar:** botón `□` o doble clic en la franja superior.
- **Minimizar a la bandeja:** botón `─` o doble clic en el icono de la bandeja.
- **Menú contextual en la bandeja:** **Mostrar**, **Iniciar con Windows / el sistema**, **Reiniciar como Administrador (temp)** *(solo Windows sin elevar)* y **Salir**.
- **Cerrar por completo:** botón `×` o `Alt+F4`.

### Archivo de configuración (`config.ini`)
- **Windows:** `%APPDATA%\MonitorCpu\config.ini`
- **Linux:** `$XDG_CONFIG_HOME/monitor-cpu/config.ini` (o `~/.config/monitor-cpu/config.ini`)

```ini
elevar_al_abrir=true
autoarranque_inicializado=true
```

---

## Estructura del proyecto

```text
.
├── Cargo.toml
├── assets/
│   └── IntelMSR.bin          # Módulo firmado PawnIO (namazso/PawnIO.Modules)
└── src/
    ├── main.rs               # Arranque, instancia única, auto-elevación y prioridad
    ├── config.rs             # Constantes, paleta y configuración persistente (config.ini)
    ├── sensores/
    │   ├── mod.rs            # Tipos planos Copy y fachada multiplataforma
    │   ├── windows.rs        # MSR / GetSystemTimes / RAM / batería / respaldo PDH
    │   ├── temp_windows.rs   # Lector PawnIO (Intel MSR) y respaldo PDH Thermal Zone
    │   └── linux.rs          # Lectura nativa desde /proc y /sys
    ├── sistema/
    │   ├── mod.rs            # Fachada de integración con el SO
    │   ├── windows.rs        # Mutex, prioridad, UAC y Programador de tareas
    │   └── linux.rs          # flock, nice +10 y autostart XDG (.desktop)
    └── ui/
        ├── mod.rs            # Ciclo de eventos, caché de estado y timers adaptativos
        ├── dibujo.rs         # Renderizado HUD minimalista
        ├── grafica.rs        # Buffer circular de 60 puntos y sparkline sin marco
        └── bandeja.rs        # Bandeja nativa (tray-icon en Windows / ksni en Linux)
```

---

## Novedades de la versión 2.0

- Reescritura completa de C#/.NET a **Rust** con soporte nativo para **Windows y Linux**.
- Lectura real de **temperatura de CPU (°C)** en Linux (`/sys/class/hwmon`) y Windows (PawnIO + `IntelMSR.bin` embebido + respaldo PDH con `PdhGetFormattedCounterArrayW`).
- Rediseño a **HUD flotante minimalista** (`316 × 240 px`) sin barra del sistema ni tarjetas recargadas.
- Reducción drástica de consumo: eliminación de PDH cuando PawnIO está activo, eliminación del polling de 250 ms y actualización de tooltip solo al estar oculta.
- Persistencia de configuración en `config.ini` y flujo automático de elevación + tarea programada en Windows.

---

## Componentes de terceros

- **[PawnIO.Modules (`IntelMSR.bin`)](https://github.com/namazso/PawnIO.Modules)** — Copyright (C) 2025 namazso, bajo licencia **LGPL-2.1-or-later**. El archivo puede reemplazarse colocando una versión propia de `IntelMSR.bin` junto al ejecutable.
- Bibliotecas Rust: `fltk`, `windows-sys`, `tray-icon` (Windows), `ksni` y `libc` (Linux).

---

Desarrollado por **Victor Uceda**.
