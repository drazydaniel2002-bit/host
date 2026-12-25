//! Lo que se repite en todas las páginas: filas de ajustes, bloques, cajas de texto, grupos de opciones y datos.
use crate::{campo::Campo, estilo::*};
use gpui::{Div, ElementId, Entity, FontWeight, SharedString, Stateful, Window, div, prelude::*, px};
use std::cell::Cell;

/// Un bloque con su título: lo que va dentro lo ponen las llamadas que siguen.
pub fn bloque(nombre: &str, ayuda: &str) -> Div {
    tarjeta().flex().flex_col().px(px(22.)).py(px(18.)).child(
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .pb(px(10.))
            .child(texto(17., FontWeight::SEMIBOLD, c(TINTA)).child(nombre.to_string()))
            .when(!ayuda.is_empty(), |d| {
                d.child(texto(13.5, FontWeight::NORMAL, c(SUAVE)).line_height(px(19.)).child(ayuda.to_string()))
            }),
    )
}

/// Una fila: el nombre y su explicación a la izquierda, lo que se toca a la derecha.
pub fn fila(nombre: impl Into<SharedString>, ayuda: impl Into<SharedString>, control: impl IntoElement) -> Div {
    fila_de(nombre, ayuda, SUAVE, false, control)
}

/// [`fila`] con la explicación de otro color (un error) y una marca si está cambiada y sin guardar.
pub fn fila_de(
    nombre: impl Into<SharedString>,
    ayuda: impl Into<SharedString>,
    color: u32,
    cambiada: bool,
    control: impl IntoElement,
) -> Div {
    let ayuda = ayuda.into();
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(28.))
        .py(px(13.))
        .border_t_1()
        .border_color(ca(0xffffff, 0.06))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(texto(14.5, FontWeight::MEDIUM, c(TINTA)).child(nombre.into()))
                        .children(cambiada.then(|| div().flex_none().size(px(7.)).rounded_full().bg(c(VIOLETA)))),
                )
                .when(!ayuda.is_empty(), |d| {
                    d.child(texto(13., FontWeight::NORMAL, c(color)).line_height(px(18.)).child(ayuda))
                }),
        )
        .child(div().flex().flex_none().items_center().justify_end().max_w(px(470.)).child(control))
}

/// La caja de un campo de texto: se enciende con el cursor dentro y se pone roja si lo escrito no vale.
pub fn caja(campo: &Entity<Campo>, ancho: Option<f32>, mal: bool, window: &Window, cx: &gpui::App) -> Div {
    let dentro = gpui::Focusable::focus_handle(campo.read(cx), cx).is_focused(window);
    let filo = match (mal, dentro) {
        (true, _) => ca(ROJO, 0.9),
        (false, true) => ca(VIOLETA, 0.9),
        (false, false) => ca(0xffffff, 0.12),
    };
    div()
        .when_some(ancho, |d, a| d.w(px(a)).flex_none())
        .when(ancho.is_none(), |d| d.flex_1().min_w_0())
        .h(px(36.))
        .px(px(11.))
        .rounded(px(4.))
        .bg(ca(0x000000, 0.35))
        .border_1()
        .border_color(filo)
        .font_family(LETRA)
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(c(TINTA))
        .child(campo.clone())
}

/// Un grupo de opciones del que se elige una. `cada` pone lo que pasa al pulsarla.
pub fn opciones<'a>(
    id: &str,
    todas: impl IntoIterator<Item = (&'a str, bool)>,
    mut cada: impl FnMut(usize, Stateful<Div>) -> Stateful<Div>,
) -> Div {
    let mut grupo = pestanas().flex_wrap();
    for (i, (nombre, elegida)) in todas.into_iter().enumerate() {
        let una = pestana(ElementId::Name(format!("{id}-{i}").into()), nombre, None, elegida);
        grupo = grupo.child(cada(i, una));
    }
    grupo
}

/// Un botón con su dibujo.
pub fn con_icono(
    dibujo: &str,
    nombre: impl Into<SharedString>,
    id: impl Into<ElementId>,
    tono: Tono,
    tam: Tam,
) -> Stateful<Div> {
    boton(id, tono, tam).child(icono(dibujo, 15., c(tono.letra()))).child(nombre.into())
}

/// Un botón que es solo un dibujo; `que` se lee al dejar el ratón encima.
pub fn solo_icono(dibujo: &str, id: impl Into<ElementId>, que: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(34.))
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|s| s.bg(ca(0xffffff, 0.09)))
        .child(icono(dibujo, 16., c(SUAVE)))
        .map(|d| con_letrero(d, que))
}

thread_local! {
    static TAPADO: Cell<bool> = const { Cell::new(false) };
}

/// Lo que se dibuja a partir de aquí queda detrás de un diálogo, o ya no.
pub fn tapar(tapado: bool) {
    TAPADO.set(tapado);
}

/// Dice `que` al dejar el ratón encima. Detrás de un diálogo no: el letrero saldría pintado sobre él.
pub fn con_letrero(d: Stateful<Div>, que: &'static str) -> Stateful<Div> {
    d.when(!TAPADO.get(), |d| d.tooltip(move |_, cx| cx.new(|_| Letrero(que.into())).into()))
}

/// Lo que sale al dejar el ratón encima de algo.
struct Letrero(SharedString);

impl Render for Letrero {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        texto(12.5, FontWeight::MEDIUM, c(TINTA))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(4.))
            .bg(c(0x241a38))
            .border_1()
            .border_color(ca(0xffffff, 0.1))
            .child(self.0.clone())
    }
}

/// Un hueco vacío que dice qué hacer.
pub fn vacio(dibujo: &str, nombre: &str, ayuda: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.))
        .py(px(34.))
        .child(icono(dibujo, 26., c(TENUE)))
        .child(texto(15., FontWeight::SEMIBOLD, c(TINTA)).child(nombre.to_string()))
        .child(texto(13.5, FontWeight::NORMAL, c(SUAVE)).max_w(px(460.)).text_center().child(ayuda.to_string()))
}

/// Un aviso dentro de una página.
pub fn aviso(dibujo: &str, color: u32, dice: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(16.))
        .py(px(12.))
        .rounded(px(4.))
        .bg(ca(color, 0.08))
        .border_1()
        .border_color(ca(color, 0.3))
        .child(icono(dibujo, 17., c(color)))
        .child(texto(13.5, FontWeight::MEDIUM, c(TINTA)).flex_1().min_w_0().line_height(px(19.)).child(dice.into()))
}

/// Bytes como los lee una persona, con coma.
pub fn tamano(bytes: u64) -> String {
    let v = bytes as f64;
    let (n, unidad) = match bytes {
        0..1024 => return format!("{bytes} B"),
        1024..1_048_576 => (v / 1024., "KB"),
        1_048_576..1_073_741_824 => (v / 1_048_576., "MB"),
        _ => (v / 1_073_741_824., "GB"),
    };
    let texto = if n < 10. { format!("{n:.1}") } else { format!("{n:.0}") };
    format!("{} {unidad}", texto.replace('.', ","))
}

/// Un número con sus decimales, con coma.
pub fn numero(v: f32, decimales: usize) -> String {
    format!("{v:.decimales$}").replace('.', ",")
}

/// Segundos como «3 h 12 min».
pub fn duracion(s: u64) -> String {
    match s {
        0..60 => format!("{s} s"),
        60..3600 => format!("{} min", s / 60),
        3600..86_400 => format!("{} h {} min", s / 3600, s % 3600 / 60),
        _ => format!("{} d {} h", s / 86_400, s % 86_400 / 3600),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_numeros_se_leen() {
        assert_eq!(tamano(900), "900 B");
        assert_eq!(tamano(1536), "1,5 KB");
        assert_eq!(tamano(390 << 20), "390 MB");
        assert_eq!(tamano(3 << 30), "3,0 GB");
        assert_eq!(numero(6.44, 1), "6,4");
        assert_eq!(duracion(11_520), "3 h 12 min");
    }
}
