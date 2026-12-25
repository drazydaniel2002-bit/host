//! El panel de Majestic Host. Es una biblioteca para que Majestic Launcher lo pueda poner como una página suya
//! (`docs/INTEGRACION.md`); `MajesticHost.exe` es el mismo panel en su propia ventana.
pub mod ansi;
pub mod campo;
pub mod estilo;
pub mod grafica;
mod hoja;
mod paginas;
pub mod panel;
pub mod piezas;
pub mod recursos;
pub mod tema;
pub mod ventana;
pub mod vivo;

pub use panel::{Opciones, Panel};

use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, point, prelude::*, px, size};
use std::borrow::Cow;

/// Pone las letras del panel. Hace falta una vez por programa.
pub fn preparar(cx: &mut App) -> gpui::Result<()> {
    cx.text_system().add_fonts(recursos::FUENTES.iter().map(|f| Cow::Borrowed(*f)).collect())
}

/// Abre el panel en su ventana.
pub fn abrir(opciones: Opciones, cx: &mut App) -> gpui::Result<()> {
    preparar(cx)?;
    // Está dibujado para 1280×800, pero un portátil con la pantalla al 150 % deja menos: nunca pasa de lo que se ve.
    let hueco = cx.primary_display().map(|d| d.visible_bounds());
    let bounds = match hueco {
        Some(util) => {
            let tam = size(px(1280.).min(util.size.width * 0.94), px(800.).min(util.size.height * 0.94));
            let sobra = (util.size.width - tam.width, util.size.height - tam.height);
            Bounds::new(util.origin + point(sobra.0 / 2., sobra.1 / 2.), tam)
        }
        None => Bounds::centered(None, size(px(1280.), px(800.)), cx),
    };
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(1040.).min(bounds.size.width), px(620.).min(bounds.size.height))),
            titlebar: Some(TitlebarOptions {
                title: Some("Majestic Host".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            window_decorations: cfg!(target_os = "linux").then_some(gpui::WindowDecorations::Client),
            app_id: Some("majestic-host".into()),
            ..Default::default()
        },
        |window, cx| cx.new(|cx| Panel::nuevo(opciones, window, cx)),
    )?;
    cx.on_window_closed(|cx, _| cx.quit()).detach();
    cx.activate(true);
    Ok(())
}
