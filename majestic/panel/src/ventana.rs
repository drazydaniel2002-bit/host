//! Los botones de la ventana (minimizar, maximizar, cerrar) y lo que se arrastra para moverla, como en Majestic Launcher.
use crate::estilo::*;
use gpui::{Div, MouseButton, Stateful, WindowControlArea, div, prelude::*, px};

pub const ALTO: f32 = 46.;

/// Lo que se arrastra para mover la ventana.
pub fn arrastre(d: Stateful<Div>) -> Stateful<Div> {
    if cfg!(target_os = "windows") {
        d.window_control_area(WindowControlArea::Drag)
    } else {
        d.on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
    }
}

fn control(area: WindowControlArea) -> Stateful<Div> {
    let (id, dibujo, tam) = match area {
        WindowControlArea::Min => ("ventana-min", "minimizar", 14.),
        WindowControlArea::Max => ("ventana-max", "maximizar", 12.),
        _ => ("ventana-cerrar", "cerrar", 14.),
    };
    let cerrar = id == "ventana-cerrar";
    let d = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(46.))
        .h(px(ALTO))
        .hover(move |s| s.bg(if cerrar { c(0xc4253a) } else { ca(0xffffff, 0.07) }))
        .child(icono(dibujo, tam, c(SUAVE)));
    if cfg!(target_os = "windows") {
        // Windows hace los clics (y Snap Layouts) por su cuenta: un `on_click` los haría dos veces.
        return d.window_control_area(area);
    }
    d.on_click(move |_, window, _| match area {
        WindowControlArea::Min => window.minimize_window(),
        WindowControlArea::Max => window.zoom_window(),
        _ => window.remove_window(),
    })
}

/// Los tres botones de la ventana.
pub fn controles() -> Div {
    div()
        .flex()
        .flex_none()
        .items_start()
        .child(control(WindowControlArea::Min))
        .child(control(WindowControlArea::Max))
        .child(control(WindowControlArea::Close))
}
