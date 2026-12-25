//! El panel puesto como una página de otro programa, como irá en Majestic Launcher (`docs/INTEGRACION.md`): una barra de
//! arriba que es del anfitrión y, debajo, Majestic Host.
use gpui::{App, Bounds, Context, Entity, Render, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size};
use majestic_host_nucleo::cli;
use majestic_host_panel::{Opciones, Panel, preparar, recursos::Recursos, tema};
use std::process::ExitCode;

struct Anfitrion {
    host: Entity<Panel>,
}

impl Render for Anfitrion {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div().flex_none().h(px(56.)).bg(rgb(0x1a1030)).text_color(rgb(0xffffff)).p(px(18.)).child("Anfitrión"),
            )
            .child(div().flex_1().min_h_0().child(self.host.clone()))
    }
}

fn main() -> ExitCode {
    // El guardián de cada servidor es este mismo programa, abierto con `guardian <id>`.
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    if argumentos.first().is_some_and(|a| a == "guardian") {
        return cli::ejecutar(&argumentos);
    }
    let Ok(programa) = std::env::current_exe() else { return ExitCode::FAILURE };
    gpui_platform::application().with_assets(Recursos).run(move |cx: &mut App| {
        preparar(cx).expect("las letras del panel");
        tema::usar("ender");
        let sitio = Bounds::centered(None, size(px(1280.), px(800.)), cx);
        cx.open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(sitio)), ..Default::default() },
            |window, cx| {
                let host = cx.new(|cx| Panel::nuevo(Opciones { dentro: true, programa }, window, cx));
                cx.new(|_| Anfitrion { host })
            },
        )
        .expect("la ventana");
    });
    ExitCode::SUCCESS
}
