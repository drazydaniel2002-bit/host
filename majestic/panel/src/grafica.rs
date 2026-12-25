//! Una gráfica pequeña de una sola cosa en el tiempo: su línea, su relleno suave, una referencia si la tiene, y el valor
//! del punto por donde pasa el ratón.
use crate::estilo::*;
use gpui::{
    App, Bounds, Div, FontWeight, MouseMoveEvent, PathBuilder, Pixels, SharedString, TextAlign, TextRun, Window,
    canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};
use std::{cell::Cell, rc::Rc};

pub struct Grafica {
    pub valores: Vec<f32>,
    /// Cuántos caben de lado a lado: con menos, la línea empieza a media gráfica y se ve que falta historia.
    pub caben: usize,
    /// Lo más bajo que llega el tope de la escala, para que un servidor tranquilo no parezca una montaña rusa.
    pub tope_minimo: f32,
    /// Un valor que importa y su nombre.
    pub referencia: Option<(f32, &'static str)>,
    pub escribir: fn(f32) -> String,
}

/// El tope de la escala: un número redondo por encima de lo más alto.
fn tope(maximo: f32, minimo: f32) -> f32 {
    let v = maximo.max(minimo).max(f32::EPSILON);
    let base = 10f32.powf(v.log10().floor());
    [1., 2., 2.5, 5., 10.].iter().map(|m| m * base).find(|t| *t >= v * 0.999).unwrap_or(v)
}

/// `raton`: dónde está el ratón encima de esta gráfica (de 0 a 1), compartido entre un dibujo y el siguiente.
pub fn grafica(id: impl Into<SharedString>, g: Grafica, raton: Rc<Cell<Option<f32>>>, alto: f32) -> Div {
    let encima = raton.clone();
    let caja = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let caja_dibujo = caja.clone();
    div().w_full().h(px(alto)).child(
        div()
            .id(gpui::ElementId::Name(id.into()))
            .size_full()
            .on_mouse_move(move |e: &MouseMoveEvent, window, _| {
                let c = caja.get();
                if c.size.width > px(0.) {
                    encima.set(Some(((e.position.x - c.left()) / c.size.width).clamp(0., 1.)));
                    window.refresh();
                }
            })
            .on_hover({
                let raton = raton.clone();
                move |si, window, _| {
                    if !si {
                        raton.set(None);
                        window.refresh();
                    }
                }
            })
            .child(
                canvas(
                    move |caja, _, _| caja_dibujo.set(caja),
                    move |caja, (), window, cx| pintar(&g, raton.get(), caja, window, cx),
                )
                .size_full(),
            ),
    )
}

fn letrero(texto: String, tam: f32, color: gpui::Hsla, window: &Window) -> gpui::ShapedLine {
    let fuente = gpui::Font { weight: FontWeight::SEMIBOLD, ..gpui::font(LETRA) };
    let trozo =
        TextRun { len: texto.len(), font: fuente, color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(texto.into(), px(tam), &[trozo], None)
}

fn pintar(g: &Grafica, raton: Option<f32>, caja: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let maximo = g.valores.iter().copied().fold(0f32, f32::max);
    let alto_escala = tope(maximo * 1.05, g.tope_minimo);
    let (x0, y1) = (caja.left(), caja.bottom() - px(1.));
    // Arriba queda sitio para el letrero de la escala.
    let alto = caja.size.height - px(16.);
    let y = |v: f32| y1 - alto * (v / alto_escala).clamp(0., 1.);
    // Base y tope, apenas visibles.
    for v in [0., alto_escala] {
        window.paint_quad(fill(Bounds::new(point(x0, y(v)), size(caja.size.width, px(1.))), ca(0xffffff, 0.07)));
    }
    let rotulo = letrero((g.escribir)(alto_escala), 11., c(TENUE), window);
    let _ = rotulo.paint(point(x0, caja.top() - px(1.)), px(14.), TextAlign::Left, None, window, cx);
    if let Some((v, nombre)) = g.referencia.filter(|(v, _)| *v < alto_escala * 0.98) {
        let mut hecho = px(0.);
        while hecho < caja.size.width {
            window.paint_quad(fill(Bounds::new(point(x0 + hecho, y(v)), size(px(4.), px(1.))), ca(AMBAR, 0.7)));
            hecho += px(8.);
        }
        let texto = letrero(nombre.into(), 11., c(SUAVE), window);
        let donde = point(caja.right() - texto.width(), y(v) - px(15.));
        let _ = texto.paint(donde, px(14.), TextAlign::Left, None, window, cx);
    }
    let n = g.valores.len();
    if n < 2 {
        return;
    }
    let paso = caja.size.width / (g.caben.max(2) - 1) as f32;
    let x = |i: usize| caja.right() - paso * (n - 1 - i) as f32;
    // Una línea quebrada: suavizarla inventaría valores que no se midieron.
    let mut relleno = PathBuilder::fill();
    relleno.move_to(point(x(0), y1));
    let mut linea = PathBuilder::stroke(px(2.));
    for (i, v) in g.valores.iter().enumerate() {
        let p = point(x(i), y(*v));
        relleno.line_to(p);
        if i == 0 { linea.move_to(p) } else { linea.line_to(p) }
    }
    relleno.line_to(point(x(n - 1), y1));
    relleno.close();
    if let Ok(p) = relleno.build() {
        let degradado =
            linear_gradient(180., linear_color_stop(ca(VIOLETA, 0.22), 0.), linear_color_stop(ca(VIOLETA, 0.02), 1.));
        window.paint_path(p, degradado);
    }
    if let Ok(p) = linea.build() {
        window.paint_path(p, c(VIOLETA));
    }
    // El valor de debajo del ratón, o nada: el de ahora ya está en grande al lado.
    let Some(r) = raton else { return };
    let i = ((caja.size.width * r - (x(0) - x0)) / paso).round().clamp(0., (n - 1) as f32) as usize;
    let centro = point(x(i), y(g.valores[i]));
    window.paint_quad(fill(Bounds::new(point(centro.x, y(alto_escala)), size(px(1.), alto)), ca(0xffffff, 0.25)));
    for (radio, color) in [(px(6.), c(PANEL)), (px(4.), c(VIOLETA))] {
        let punto = Bounds::new(centro - point(radio, radio), size(radio * 2., radio * 2.));
        window.paint_quad(fill(punto, color).corner_radii(radio));
    }
    let hace = n - 1 - i;
    let cuando = match hace {
        0 => "ahora".to_string(),
        1..=59 => format!("hace {hace} s"),
        _ => format!("hace {} min {} s", hace / 60, hace % 60),
    };
    let texto = letrero(format!("{} · {cuando}", (g.escribir)(g.valores[i])), 12., c(TINTA), window);
    let ancho = texto.width() + px(16.);
    let mut izquierda = centro.x + px(10.);
    if izquierda + ancho > caja.right() {
        izquierda = centro.x - px(10.) - ancho;
    }
    let globo = Bounds::new(point(izquierda.max(x0), caja.top() + px(4.)), size(ancho, px(24.)));
    window.paint_quad(fill(globo, c(0x241a38)).corner_radii(px(3.)));
    let _ = texto.paint(globo.origin + point(px(8.), px(4.)), px(16.), TextAlign::Left, None, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_tope_es_redondo_y_no_corta_nada() {
        for (v, minimo, esperado) in
            [(0., 50., 50.), (51., 50., 100.), (12.4, 10., 20.), (230., 0., 250.), (3e9, 0., 5e9)]
        {
            let t = tope(v, minimo);
            assert!((t - esperado).abs() < esperado * 1e-3, "{v}: {t}");
            assert!(t >= v);
        }
    }
}
