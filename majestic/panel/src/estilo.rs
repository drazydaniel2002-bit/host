//! El estilo de Majestic Launcher (este archivo sale del suyo: `launcher/src/majestic/estilo.rs`), sacado del logo: negro, el violeta de la M (#AE2AFB) que baja al
//! índigo (#6202D5) y el blanco de la palabra; `tema` los cambia por los de la paleta elegida. Las
//! formas llevan dos esquinas cortadas, como las puntas de la M ([`corte`]). Títulos en Chakra Petch (angular, como las letras del
//! logo) y el resto en Outfit, las dos con licencia SIL OFL 1.1 (`assets/majestic/fuentes`).
use super::tema;
use gpui::{
    Background, BoxShadow, Div, ElementId, FontWeight, Hsla, ObjectFit, PathBuilder, SharedString, Stateful, Svg,
    canvas, div, img, linear_color_stop, linear_gradient, point, prelude::*, px, relative, svg,
};

/// Las letras.
pub const TITULOS: &str = "Chakra Petch";
pub const LETRA: &str = "Outfit";
pub const CONSOLA: &str = "Geist Mono";

pub fn c(hex: u32) -> Hsla {
    gpui::rgb(tema::color(hex)).into()
}

pub fn ca(hex: u32, alpha: f32) -> Hsla {
    let mut color = c(hex);
    color.a = alpha;
    color
}

/// El negro de detrás (con un punto de violeta, como el del logo sobre pantalla).
pub const FONDO: u32 = 0x07040d;
/// Las tarjetas y la barra lateral.
pub const PANEL: u32 = 0x110b1e;
/// Letra: blanca, suave y tenue.
pub const TINTA: u32 = 0xf5f2fb;
pub const SUAVE: u32 = 0xb9aed0;
pub const TENUE: u32 = 0x877ca0;
/// Los colores de la M, medidos en el logo: el violeta de la pata izquierda, el del centro y el
/// índigo de la derecha (el de la V de dentro, `#5201B4`, está en las imágenes del logo).
pub const VIOLETA: u32 = 0xae2afb;
pub const VIOLETA_VIVO: u32 = 0x9109fa;
pub const INDIGO: u32 = 0x6202d5;
/// El violeta claro de los textos que tienen que destacar sobre negro.
pub const LILA: u32 = 0xd3a6ff;
/// La letra encima de un botón principal: blanca sobre violeta, oscura en las paletas claras.
pub const SOBRE: u32 = 0xfefefe;
/// Estados: listo, aviso y error.
pub const VERDE: u32 = 0x3ddc97;
pub const VERDE_TEXTO: u32 = 0x8ef2c6;
pub const AMBAR: u32 = 0xff9a52;
pub const ROJO: u32 = 0xff5d73;
pub const ROJO_TEXTO: u32 = 0xffb8c2;

/// Texto en Outfit.
pub fn texto(size: f32, weight: FontWeight, color: Hsla) -> Div {
    div().font_family(LETRA).text_size(px(size)).font_weight(weight).text_color(color)
}

/// Títulos en Chakra Petch.
pub fn titular(size: f32, color: Hsla) -> Div {
    div().font_family(TITULOS).text_size(px(size)).font_weight(FontWeight::BOLD).text_color(color)
}

/// Letras separadas (GPUI no tiene `letter-spacing`): un espacio fino entre cada una.
pub fn espaciado(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 {
            out.push('\u{2009}');
        }
        out.push(ch);
    }
    out
}

/// Una etiqueta pequeña en mayúsculas, en lila: lo que va encima de un título.
pub fn etiqueta(s: &str) -> Div {
    texto(11., FontWeight::BOLD, c(LILA)).whitespace_nowrap().child(espaciado(&s.to_uppercase()))
}

/// Un icono de línea (`assets/majestic/iconos`).
pub fn icono(nombre: &str, size: f32, color: Hsla) -> Svg {
    svg()
        .path(SharedString::from(format!("majestic-host/iconos/{nombre}.svg")))
        .flex_none()
        .size(px(size))
        .text_color(color)
}

/// Una imagen del launcher (`assets/majestic/img`).
pub fn imagen(nombre: &str) -> gpui::Img {
    img(SharedString::from(format!("majestic-host/img/{nombre}"))).object_fit(ObjectFit::Contain)
}

/// El degradado de la M: del violeta (arriba a la izquierda) al índigo (abajo a la derecha).
pub fn degradado() -> Background {
    linear_gradient(135., linear_color_stop(c(VIOLETA), 0.), linear_color_stop(c(INDIGO), 1.))
}

/// El mismo degradado, transparente (fondos de lo elegido).
pub fn degradado_suave(alfa: f32) -> Background {
    linear_gradient(135., linear_color_stop(ca(VIOLETA, alfa), 0.), linear_color_stop(ca(INDIGO, alfa * 0.6), 1.))
}

/// Degradado de izquierda a derecha.
pub fn horizontal(izquierda: Hsla, derecha: Hsla) -> Background {
    linear_gradient(90., linear_color_stop(izquierda, 0.), linear_color_stop(derecha, 1.))
}

pub fn sombra(x: f32, y: f32, blur: f32, color: Hsla) -> BoxShadow {
    BoxShadow { color, offset: point(px(x), px(y)), blur_radius: px(blur), spread_radius: px(0.), inset: false }
}

/// Una caja con la esquina de arriba a la izquierda y la de abajo a la derecha cortadas `lado` px,
/// pintada con `relleno`: va detrás del contenido, como primer hijo de una caja `relative`.
pub fn cortada(lado: f32, relleno: Background) -> Div {
    div().absolute().top_0().left_0().size_full().child(
        canvas(
            |_, _, _| {},
            move |b, (), window, _| {
                let lado = px(lado).min(b.size.height / 2.).min(b.size.width / 2.);
                let (x0, y0) = (b.origin.x, b.origin.y);
                let (x1, y1) = (x0 + b.size.width, y0 + b.size.height);
                let mut p = PathBuilder::fill();
                p.move_to(point(x0 + lado, y0));
                p.line_to(point(x1, y0));
                p.line_to(point(x1, y1 - lado));
                p.line_to(point(x1 - lado, y1));
                p.line_to(point(x0, y1));
                p.line_to(point(x0, y0 + lado));
                p.close();
                if let Ok(p) = p.build() {
                    window.paint_path(p, relleno);
                }
            },
        )
        .size_full(),
    )
}

/// `d` con dos esquinas cortadas `lado` px y pintada con `relleno`; las llamadas que siguen le
/// ponen el contenido.
pub fn corte<D: ParentElement + Styled>(d: D, lado: f32, relleno: impl Into<Background>) -> D {
    d.relative().child(cortada(lado, relleno.into()))
}

/// [`corte`] que al pasar el ratón se pinta con `encima`.
pub fn corte_vivo(
    d: Stateful<Div>,
    lado: f32,
    relleno: impl Into<Background>,
    encima: impl Into<Background>,
) -> Stateful<Div> {
    d.relative()
        .group("corte")
        .child(cortada(lado, relleno.into()))
        .child(cortada(lado, encima.into()).invisible().group_hover("corte", |s| s.visible()))
}

/// Cómo es un botón.
#[derive(Clone, Copy, PartialEq)]
pub enum Tono {
    /// JUGAR, Instalar, Entrar, Aplicar: el color de la paleta.
    Principal,
    /// Lo demás: cristal oscuro.
    Secundario,
    /// Instalado, Aplicada: un estado, no una acción.
    Estado,
    /// Cerrar el juego, Borrar.
    Peligro,
    /// Mientras juegas.
    Jugando,
}

impl Tono {
    pub fn letra(self) -> u32 {
        match self {
            Tono::Principal => SOBRE,
            Tono::Peligro => 0xffffff,
            Tono::Jugando => 0x00190e,
            Tono::Secundario => TINTA,
            Tono::Estado => VERDE_TEXTO,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tam {
    Chico,
    Normal,
    Grande,
}

impl Tam {
    fn alto(self) -> f32 {
        match self {
            Tam::Chico => 36.,
            Tam::Normal => 42.,
            Tam::Grande => 54.,
        }
    }
    fn letra(self) -> f32 {
        match self {
            Tam::Chico => 13.5,
            Tam::Normal => 14.5,
            Tam::Grande => 17.,
        }
    }
    fn relleno(self) -> f32 {
        match self {
            Tam::Chico => 14.,
            Tam::Normal => 20.,
            Tam::Grande => 30.,
        }
    }
}

/// Un botón: dos esquinas cortadas, y al pasar el ratón se enciende.
pub fn boton(id: impl Into<ElementId>, tono: Tono, tam: Tam) -> Stateful<Div> {
    let base = div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(9.))
        .h(px(tam.alto()))
        .px(px(tam.relleno()))
        .cursor_pointer()
        .font_family(LETRA)
        .font_weight(FontWeight::BOLD)
        .text_size(px(tam.letra()))
        .text_color(c(tono.letra()))
        .whitespace_nowrap();
    let lado = tam.alto() * 0.2;
    match tono {
        Tono::Principal => corte_vivo(base, lado, c(VIOLETA_VIVO), c(VIOLETA)).active(|s| s.opacity(0.88)),
        Tono::Secundario => corte_vivo(base, lado, ca(0xffffff, 0.09), ca(0xffffff, 0.16)).active(|s| s.opacity(0.85)),
        Tono::Estado => corte(base, lado, ca(VERDE, 0.14)).cursor_default(),
        Tono::Peligro => corte_vivo(base, lado, c(0xc4253a), c(0xe03a50)).active(|s| s.opacity(0.88)),
        Tono::Jugando => corte(base, lado, c(VERDE)),
    }
}

/// Un botón apagado (sin acción posible ahora): el mismo dibujo, sin reaccionar.
pub fn apagado(boton: Stateful<Div>) -> Stateful<Div> {
    boton.opacity(0.45).cursor_default()
}

/// Una tarjeta: cristal oscuro y filo fino.
pub fn tarjeta() -> Div {
    div().relative().rounded(px(4.)).bg(ca(PANEL, 0.86)).border_1().border_color(ca(0xffffff, 0.07))
}

/// Una tarjeta elegida: el filo y un velo con el acento.
pub fn tarjeta_elegida() -> Div {
    div().relative().rounded(px(4.)).bg(ca(PANEL, 0.94)).border_1().border_color(ca(VIOLETA, 0.8))
}

/// El título de una sección: una raya con el degradado, el nombre en mayúsculas y un filo que se
/// apaga.
pub fn titulo(s: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(div().flex_none().w(px(3.)).h(px(14.)).rounded_full().bg(degradado()))
        .child(texto(11.5, FontWeight::BOLD, c(SUAVE)).whitespace_nowrap().child(espaciado(&s.to_uppercase())))
        .child(div().flex_1().h(px(1.)).bg(horizontal(ca(0xffffff, 0.1), ca(0xffffff, 0.))))
}

/// Una etiqueta.
pub fn sello(s: &str, color: u32) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(22.))
        .px(px(9.))
        .rounded(px(3.))
        .bg(ca(color, 0.12))
        .border_1()
        .border_color(ca(color, 0.35))
        .child(texto(10.5, FontWeight::BOLD, c(color)).child(espaciado(&s.to_uppercase())))
}

/// Una etiqueta encima de una imagen: la misma, sobre un cristal oscuro que se lee en cualquier
/// foto.
pub fn sello_encima(s: &str, color: u32) -> Div {
    div()
        .flex_none()
        .rounded(px(3.))
        .bg(ca(0x0b0614, 0.82))
        .shadow(vec![sombra(0., 2., 8., ca(0x000000, 0.45))])
        .child(sello(s, color))
}

/// Un interruptor: violeta encendido.
pub fn interruptor(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .w(px(44.))
        .h(px(24.))
        .p(px(3.))
        .rounded_full()
        .cursor_pointer()
        .when(on, |d| d.bg(degradado()))
        .when(!on, |d| d.bg(ca(0xffffff, 0.1)).border_1().border_color(ca(0xffffff, 0.12)))
        .child(div().size(px(18.)).rounded_full().ml(px(if on { 20. } else { 0. })).bg(if on {
            c(SOBRE)
        } else {
            c(0xffffff)
        }))
}

/// Un punto de estado (en línea, sin conexión).
pub fn punto(color: u32) -> Div {
    div().flex_none().size(px(8.)).rounded_full().bg(c(color)).shadow(vec![sombra(0., 0., 8., ca(color, 0.7))])
}

/// Una pestaña de un grupo segmentado: la elegida, del color de los botones.
pub fn pestana(id: impl Into<ElementId>, nombre: &str, cuenta: Option<String>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .h(px(34.))
        .px(px(14.))
        .rounded(px(3.))
        .cursor_pointer()
        .when(on, |d| d.bg(c(VIOLETA_VIVO)))
        .when(!on, |d| d.hover(|s| s.bg(ca(0xffffff, 0.06))))
        .child(texto(13.5, FontWeight::SEMIBOLD, if on { c(SOBRE) } else { c(SUAVE) }).child(nombre.to_string()))
        .children(cuenta.map(|n| texto(11.5, FontWeight::BOLD, if on { c(SOBRE) } else { c(TENUE) }).child(n)))
}

/// El carril de un grupo de pestañas.
pub fn pestanas() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .p(px(4.))
        .rounded(px(5.))
        .bg(ca(0xffffff, 0.04))
        .border_1()
        .border_color(ca(0xffffff, 0.07))
}

/// Una barra de progreso con el degradado.
pub fn progreso(p: f32) -> Div {
    div()
        .w_full()
        .h(px(6.))
        .rounded_full()
        .bg(ca(0xffffff, 0.08))
        .child(div().h_full().w(relative(p.clamp(0., 1.))).rounded_full().bg(degradado()))
}

/// Separador horizontal.
pub fn raya() -> Div {
    div().flex_none().w_full().h(px(1.)).bg(ca(0xffffff, 0.07))
}

/// Un hueco de icono: un cuadrado redondeado con el icono dentro.
pub fn hueco_icono(nombre: &str, size: f32, color: u32) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(4.))
        .bg(ca(color, 0.12))
        .border_1()
        .border_color(ca(color, 0.3))
        .child(icono(nombre, size * 0.5, c(color)))
}

/// Un panel dentro de otro: más claro que el fondo, sin sombra.
pub fn plano() -> Div {
    div().relative().rounded(px(4.)).bg(ca(0xffffff, 0.03)).border_1().border_color(ca(0xffffff, 0.06))
}
