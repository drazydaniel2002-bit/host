//! Majestic Core, el motor: cuánto le saca a los demás, medido, qué se gana con él y qué le falta todavía.
use crate::{estilo::*, panel::Panel, piezas::*};
use gpui::{ClickEvent, Context, Div, FontWeight, div, prelude::*, px, relative};

/// Una medida igual para todos. En todas, menos es mejor.
struct Medida {
    que: &'static str,
    /// Lo que se ha hecho para medirlo.
    como: &'static str,
    /// Majestic Core, Paper y Purpur, y cómo se escriben.
    valores: [(f32, &'static str); 3],
    gana: &'static str,
}

/// De `majestic/docs/MOTOR.md`, «Frente a Paper y Purpur». Si se vuelve a medir, se cambian los dos.
const MEDIDAS: [Medida; 4] = [
    Medida {
        que: "De apagado a jugando",
        como: "Encender un mundo nuevo y generar todo lo de alrededor",
        valores: [(6.1, "6 s"), (34.7, "35 s"), (34.6, "35 s")],
        gana: "5,7 veces antes",
    },
    Medida {
        que: "Memoria sin nadie dentro",
        como: "Encendido y quieto",
        valores: [(90., "90 MB"), (888., "888 MB"), (963., "963 MB")],
        gana: "10 veces menos",
    },
    Medida {
        que: "Memoria con seis explorando",
        como: "Seis jugadores volando por terreno nuevo",
        valores: [(247., "247 MB"), (1226., "1226 MB"), (1325., "1325 MB")],
        gana: "5 veces menos",
    },
    Medida {
        que: "Procesador con 600 criaturas",
        como: "Núcleos ocupados, con seis jugadores en medio de todas",
        valores: [(0.27, "0,27"), (0.49, "0,49"), (0.50, "0,50")],
        gana: "un 45 % menos",
    },
];

const NOMBRES: [&str; 3] = ["Majestic Core", "Paper", "Purpur"];

const VENTAJAS: [(&str, &str); 6] = [
    (
        "Sin Java de por medio",
        "Paper y Purpur corren dentro de Java, que hay que calentar y que cada tanto para el juego para hacer limpieza. \
         Aquí el motor es código de tu procesador desde el primer segundo, sin esas paradas.",
    ),
    (
        "No le apartas memoria",
        "A los demás hay que darles de antemano 4 o 6 GB por si acaso. Este coge lo que va necesitando y lo que sobra se \
         queda para el juego.",
    ),
    (
        "Pensado para jugar en el mismo PC",
        "Eliges cuántos hilos usa con un clic y no pasa de ahí. Con Paper hay que ajustarlo a mano en Java y en varios \
         archivos.",
    ),
    (
        "Bedrock por dentro",
        "Un interruptor y entran los de Bedrock al mismo mundo. Con seis jugadores gasta 0,4 núcleos y 250 MB; Paper con \
         Geyser delante, un núcleo entero y casi 2 GB.",
    ),
    (
        "Plugins encerrados",
        "Un .wasm solo hace lo que le has permitido, punto por punto. Un plugin de Paper puede leer todo tu disco.",
    ),
    (
        "Plugins de Paper, si los necesitas",
        "El puente opcional abre los .jar: LuckPerms y EssentialsX funcionan. Quien no lo pone no paga nada por él.",
    ),
];

const FALTA: [(&str, &str); 4] = [
    (
        "No todos los .jar van",
        "Los que se meten en las tripas del servidor de Mojang fallan. Con el puente puesto se gasta más de 1 GB: es Java.",
    ),
    (
        "Mods de Forge, Fabric o NeoForge",
        "No carga mods del servidor. Los que solo van en el juego, como Sodium, sí valen.",
    ),
    (
        "Es más joven",
        "Paper lleva más de diez años puliéndose. A alguna criatura o máquina de redstone rara le falta portarse como en el original.",
    ),
    ("Una versión a la vez", "Se entra con Minecraft 26.4. Quien tenga otra versión tiene que cambiarla para jugar."),
];

fn barras(m: &Medida) -> Div {
    let mayor = m.valores.iter().map(|v| v.0).fold(f32::MIN_POSITIVE, f32::max);
    let filas = NOMBRES.iter().zip(&m.valores).enumerate().map(|(i, (nombre, (valor, dice)))| {
        let nuestro = i == 0;
        let (peso, tinta) = if nuestro { (FontWeight::SEMIBOLD, TINTA) } else { (FontWeight::NORMAL, SUAVE) };
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(20.))
            .child(texto(12.5, peso, c(tinta)).w(px(92.)).flex_none().whitespace_nowrap().child(*nombre))
            .child(div().flex_1().min_w_0().child(
                div().h(px(10.)).min_w(px(3.)).w(relative(valor / mayor)).rounded_r(px(4.)).bg(if nuestro {
                    c(VIOLETA)
                } else {
                    ca(0xffffff, 0.22)
                }),
            ))
            .child(texto(12.5, peso, c(tinta)).w(px(62.)).flex_none().whitespace_nowrap().text_right().child(*dice))
    });
    plano()
        .flex()
        .flex_col()
        .flex_basis(relative(0.))
        .flex_grow(1.)
        .min_w_0()
        .p(px(16.))
        .child(
            div()
                .flex()
                .items_baseline()
                .justify_between()
                .gap(px(10.))
                .child(texto(14.5, FontWeight::SEMIBOLD, c(TINTA)).child(m.que))
                .child(texto(13., FontWeight::SEMIBOLD, c(VERDE_TEXTO)).whitespace_nowrap().child(m.gana)),
        )
        .child(texto(12.5, FontWeight::NORMAL, c(TENUE)).pt(px(2.)).pb(px(10.)).child(m.como))
        .child(div().flex().flex_col().gap(px(3.)).children(filas))
}

fn lista(dibujo: &'static str, color: u32, cosas: &'static [(&'static str, &'static str)]) -> Div {
    let una = move |(que, dice): &(&'static str, &'static str)| {
        div()
            .flex()
            .flex_basis(relative(0.))
            .flex_grow(1.)
            .min_w_0()
            .gap(px(11.))
            .child(icono(dibujo, 15., c(color)).flex_none().mt(px(3.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(texto(14.5, FontWeight::MEDIUM, c(TINTA)).child(*que))
                    .child(texto(13., FontWeight::NORMAL, c(SUAVE)).line_height(px(18.5)).child(*dice)),
            )
    };
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .children(cosas.chunks(2).map(|dos| div().flex().gap(px(28.)).children(dos.iter().map(una))))
}

fn apartado(nombre: &str) -> Div {
    texto(17., FontWeight::SEMIBOLD, c(TINTA)).pt(px(24.)).pb(px(12.)).child(nombre.to_string())
}

impl Panel {
    pub(crate) fn dibujar_motor(&self, cx: &mut Context<Self>) -> (Div, Div) {
        let cuerpo = div()
            .flex()
            .flex_col()
            .child(titular(24., c(TINTA)).child("Majestic Core"))
            .child(texto(14., FontWeight::NORMAL, c(SUAVE)).pt(px(8.)).line_height(px(21.)).child(
                "El motor de tus servidores, escrito en Rust para que el servidor y el juego quepan en el mismo PC. Tus \
                 amigos entran con el Minecraft de siempre.",
            ))
            .child(apartado("Frente a los demás"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .children(MEDIDAS.chunks(2).map(|dos| div().flex().gap(px(12.)).children(dos.iter().map(barras)))),
            )
            .child(texto(12.5, FontWeight::NORMAL, c(TENUE)).pt(px(10.)).line_height(px(18.)).child(PIE))
            .child(apartado("Lo que ganas"))
            .child(lista("check", VERDE, &VENTAJAS))
            .child(apartado("Lo que todavía no hace"))
            .child(lista("info", AMBAR, &FALTA))
            .child(div().h(px(10.)));
        let pie = div()
            .child(con_icono("externo", "Código y licencias", "motor-codigo", Tono::Secundario, Tam::Normal).on_click(
                cx.listener(|_, _: &ClickEvent, _, cx| cx.open_url("https://github.com/drazydaniel2002-bit/host")),
            ))
            .child(boton("motor-vale", Tono::Principal, Tam::Normal).child("Entendido").on_click(cx.listener(
                |yo, _: &ClickEvent, _, cx| {
                    yo.pregunta = None;
                    cx.notify();
                },
            )));
        (cuerpo, pie)
    }
}

/// Con qué se ha medido.
const PIE: &str = "Medido el 25 de diciembre de 2026 en la misma máquina de 4 hilos, con el mismo mundo, los mismos jugadores y cada \
                   servidor con sus ajustes de fábrica. En tu PC los números serán otros.";
