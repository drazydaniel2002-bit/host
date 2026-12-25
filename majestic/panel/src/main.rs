//! `MajesticHost.exe`: sin argumentos abre el panel; con ellos es la misma línea de comandos que `majestic-host-cli`
//! (y `guardian <id>`, lo que se queda llevando cada servidor).
#![cfg_attr(windows, windows_subsystem = "windows")]

use majestic_host_nucleo::cli;
use majestic_host_panel::{Opciones, abrir, recursos::Recursos};
use std::process::ExitCode;

fn main() -> ExitCode {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    if !argumentos.is_empty() {
        return cli::ejecutar(&argumentos);
    }
    let programa = match std::env::current_exe() {
        Ok(ruta) => ruta,
        Err(e) => {
            eprintln!("Majestic Host no sabe dónde está: {e}");
            return ExitCode::FAILURE;
        }
    };
    gpui_platform::application().with_assets(Recursos).run(move |cx| {
        if let Err(e) = abrir(Opciones { dentro: false, programa }, cx) {
            eprintln!("Majestic Host no puede abrir su ventana: {e:#}");
            cx.quit();
        }
    });
    ExitCode::SUCCESS
}
