//! El campo de texto del panel: una línea, con selección, portapapeles, deshacer, ratón y los acentos y teclas muertas de
//! cada sistema (por eso escribe el sistema, con `EntityInputHandler`, y no las teclas sueltas).
use crate::estilo::*;
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, Entity, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ShapedLine, SharedString, Subscription, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, canvas, div,
    fill, point, prelude::*, px, size,
};
use std::ops::Range;

/// Lo que ha pasado en un campo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suceso {
    /// Ha cambiado el texto.
    Cambia,
    /// Intro.
    Entra,
    /// Se ha ido el cursor a otro sitio.
    Sale,
    Escapa,
    /// Flecha arriba y abajo: la consola las usa para los comandos de antes.
    Arriba,
    Abajo,
    /// Tabulador, en los campos que lo usan para completar.
    Tab,
}

const DESHACER: usize = 100;

pub struct Campo {
    foco: FocusHandle,
    texto: String,
    pista: SharedString,
    /// En bytes; el cursor está en el principio si `al_reves`.
    elegido: Range<usize>,
    al_reves: bool,
    /// Lo que se está componiendo (una tilde a medias, un teclado chino).
    marcado: Option<Range<usize>>,
    maximo: usize,
    secreto: bool,
    completa: bool,
    /// Cómo se dibujó la última vez, para el ratón.
    linea: Option<ShapedLine>,
    caja: Bounds<Pixels>,
    corrido: Pixels,
    arrastrando: bool,
    antes: Vec<(String, usize)>,
    despues: Vec<(String, usize)>,
    /// El último cambio fue escribir: las letras seguidas se deshacen juntas.
    escribiendo: bool,
    _sale: Subscription,
}

impl EventEmitter<Suceso> for Campo {}

impl Focusable for Campo {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.foco.clone()
    }
}

impl Campo {
    pub fn nuevo(texto: &str, pista: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let foco = cx.focus_handle().tab_stop(true);
        let sale = cx.on_blur(&foco, window, |yo, _, cx| {
            yo.marcado = None;
            yo.elegido = yo.cursor()..yo.cursor();
            cx.emit(Suceso::Sale);
            cx.notify();
        });
        Self {
            foco,
            texto: texto.into(),
            pista: pista.into(),
            elegido: texto.len()..texto.len(),
            al_reves: false,
            marcado: None,
            maximo: 4096,
            secreto: false,
            completa: false,
            linea: None,
            caja: Bounds::default(),
            corrido: px(0.),
            arrastrando: false,
            antes: Vec::new(),
            despues: Vec::new(),
            escribiendo: false,
            _sale: sale,
        }
    }

    /// El tabulador no pasa al campo siguiente: se avisa con [`Suceso::Tab`].
    pub fn que_completa(mut self) -> Self {
        self.completa = true;
        self
    }

    pub fn secreto(mut self) -> Self {
        self.secreto = true;
        self
    }

    pub fn texto(&self) -> &str {
        &self.texto
    }

    /// Cambia el texto desde fuera (sin aviso ni deshacer).
    pub fn poner(&mut self, texto: &str, cx: &mut Context<Self>) {
        if self.texto == texto {
            return;
        }
        self.texto = texto.into();
        self.elegido = texto.len()..texto.len();
        self.marcado = None;
        self.antes.clear();
        self.despues.clear();
        cx.notify();
    }

    fn cursor(&self) -> usize {
        if self.al_reves { self.elegido.start } else { self.elegido.end }
    }

    /// Dónde empieza la letra de antes o de después de `en`, para no partir una por la mitad.
    fn vecina(&self, en: usize, delante: bool) -> usize {
        if delante {
            self.texto[en..].chars().next().map_or(en, |c| en + c.len_utf8())
        } else {
            self.texto[..en].chars().next_back().map_or(en, |c| en - c.len_utf8())
        }
    }

    fn palabra(&self, en: usize, delante: bool) -> usize {
        let salta = |c: char| c.is_whitespace() || c == ',' || c == '/';
        let mut i = en;
        for con_huecos in [true, false] {
            loop {
                let otra = self.vecina(i, delante);
                let trozo = &self.texto[i.min(otra)..i.max(otra)];
                if otra == i || trozo.chars().any(salta) != con_huecos {
                    break;
                }
                i = otra;
            }
        }
        i
    }

    fn mover(&mut self, a: usize, alargando: bool, cx: &mut Context<Self>) {
        let fijo = if alargando { if self.al_reves { self.elegido.end } else { self.elegido.start } } else { a };
        self.elegido = fijo.min(a)..fijo.max(a);
        self.al_reves = a < fijo;
        self.escribiendo = false;
        cx.notify();
    }

    fn cambiar(&mut self, rango: Range<usize>, nuevo: &str, escribiendo: bool, cx: &mut Context<Self>) -> usize {
        let limpio: String = nuevo.chars().filter(|c| !c.is_control()).collect();
        let sitio = self.maximo.saturating_sub(self.texto.len() - rango.len());
        let mut corte = limpio.len().min(sitio);
        while !limpio.is_char_boundary(corte) {
            corte -= 1;
        }
        let limpio = &limpio[..corte];
        if self.texto[rango.clone()] == *limpio {
            return rango.end;
        }
        if !(escribiendo && self.escribiendo) || limpio.starts_with(' ') {
            if self.antes.len() == DESHACER {
                self.antes.remove(0);
            }
            self.antes.push((self.texto.clone(), self.cursor()));
        }
        self.despues.clear();
        self.escribiendo = escribiendo;
        self.texto.replace_range(rango.clone(), limpio);
        cx.emit(Suceso::Cambia);
        cx.notify();
        rango.start + limpio.len()
    }

    fn borrar(&mut self, hasta: usize, cx: &mut Context<Self>) {
        let rango = if self.elegido.is_empty() {
            hasta.min(self.elegido.start)..hasta.max(self.elegido.start)
        } else {
            self.elegido.clone()
        };
        let a = self.cambiar(rango, "", false, cx);
        self.elegido = a..a;
        self.al_reves = false;
    }

    fn volver(&mut self, atras: bool, cx: &mut Context<Self>) {
        let (de, a) = if atras { (&mut self.antes, &mut self.despues) } else { (&mut self.despues, &mut self.antes) };
        if let Some((texto, cursor)) = de.pop() {
            a.push((std::mem::replace(&mut self.texto, texto), self.elegido.end));
            self.elegido = cursor..cursor;
            self.al_reves = false;
            self.escribiendo = false;
            cx.emit(Suceso::Cambia);
            cx.notify();
        }
    }

    fn tecla(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &e.keystroke.modifiers;
        // AltGr llega en Windows como Ctrl+Alt: escribe @, # y |, no es un atajo.
        let mando = (m.control || m.platform) && !m.alt;
        let cursor = self.cursor();
        match e.keystroke.key.as_str() {
            "left" | "right" => {
                let delante = e.keystroke.key == "right";
                let a = if mando {
                    self.palabra(cursor, delante)
                } else if !self.elegido.is_empty() && !m.shift {
                    if delante { self.elegido.end } else { self.elegido.start }
                } else {
                    self.vecina(cursor, delante)
                };
                self.mover(a, m.shift, cx);
            }
            "home" => self.mover(0, m.shift, cx),
            "end" => self.mover(self.texto.len(), m.shift, cx),
            "backspace" => {
                let a = if mando { self.palabra(cursor, false) } else { self.vecina(cursor, false) };
                self.borrar(a, cx);
            }
            "delete" => {
                let a = if mando { self.palabra(cursor, true) } else { self.vecina(cursor, true) };
                self.borrar(a, cx);
            }
            "a" if mando => {
                self.elegido = 0..self.texto.len();
                self.al_reves = false;
                cx.notify();
            }
            "c" | "x" if mando => {
                if !self.elegido.is_empty() && !self.secreto {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.texto[self.elegido.clone()].into()));
                    if e.keystroke.key == "x" {
                        self.borrar(cursor, cx);
                    }
                }
            }
            "v" if mando => {
                if let Some(texto) = cx.read_from_clipboard().and_then(|t| t.text()) {
                    // Un salto de línea pegado no manda nada: solo se queda la primera.
                    let linea = texto.trim_start_matches(['\n', '\r']).lines().next().unwrap_or_default();
                    let a = self.cambiar(self.elegido.clone(), linea, false, cx);
                    self.elegido = a..a;
                    self.al_reves = false;
                }
            }
            "z" if mando && !m.shift => self.volver(true, cx),
            "y" | "z" if mando => self.volver(false, cx),
            "enter" => cx.emit(Suceso::Entra),
            "escape" => cx.emit(Suceso::Escapa),
            "up" => cx.emit(Suceso::Arriba),
            "down" => cx.emit(Suceso::Abajo),
            "tab" if self.completa && !m.shift => cx.emit(Suceso::Tab),
            "tab" if m.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Lo que se ve: puntos si es secreto.
    fn a_la_vista(&self) -> String {
        if self.secreto { "•".repeat(self.texto.chars().count()) } else { self.texto.clone() }
    }

    fn a_vista(&self, en: usize) -> usize {
        if self.secreto { self.texto[..en].chars().count() * '•'.len_utf8() } else { en }
    }

    fn de_vista(&self, en: usize) -> usize {
        if self.secreto {
            self.texto.char_indices().nth(en / '•'.len_utf8()).map_or(self.texto.len(), |(i, _)| i)
        } else {
            en
        }
    }

    fn en_punto(&self, donde: Point<Pixels>) -> usize {
        let Some(linea) = &self.linea else { return 0 };
        self.de_vista(linea.closest_index_for_x(donde.x - self.caja.left() + self.corrido)).min(self.texto.len())
    }

    fn abajo(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.foco, cx);
        let en = self.en_punto(e.position);
        match e.click_count {
            0 | 1 => {
                self.mover(en, e.modifiers.shift, cx);
                self.arrastrando = true;
            }
            2 => {
                self.elegido = self.palabra(self.vecina(en, true), false)..self.palabra(en, true);
                self.al_reves = false;
            }
            _ => {
                self.elegido = 0..self.texto.len();
                self.al_reves = false;
            }
        }
        cx.notify();
        cx.stop_propagation();
    }

    fn a_utf16(&self, en: usize) -> usize {
        self.texto[..en].encode_utf16().count()
    }

    fn de_utf16(&self, en: usize) -> usize {
        let mut cuenta = 0;
        for (i, c) in self.texto.char_indices() {
            if cuenta >= en {
                return i;
            }
            cuenta += c.len_utf16();
        }
        self.texto.len()
    }

    fn rango_de_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.de_utf16(r.start)..self.de_utf16(r.end)
    }

    fn rango_a_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.a_utf16(r.start)..self.a_utf16(r.end)
    }
}

impl EntityInputHandler for Campo {
    fn text_for_range(
        &mut self,
        rango: Range<usize>,
        ajustado: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.rango_de_utf16(&rango);
        *ajustado = Some(self.rango_a_utf16(&r));
        Some(self.texto[r].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.rango_a_utf16(&self.elegido), reversed: self.al_reves })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marcado.as_ref().map(|r| self.rango_a_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marcado = None;
    }

    fn replace_text_in_range(
        &mut self,
        rango: Option<Range<usize>>,
        texto: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = rango
            .map(|r| self.rango_de_utf16(&r))
            .or_else(|| self.marcado.take())
            .unwrap_or_else(|| self.elegido.clone());
        let a = self.cambiar(r, texto, true, cx);
        self.elegido = a..a;
        self.al_reves = false;
        self.marcado = None;
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        rango: Option<Range<usize>>,
        texto: &str,
        elegido: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = rango
            .map(|r| self.rango_de_utf16(&r))
            .or_else(|| self.marcado.take())
            .unwrap_or_else(|| self.elegido.clone());
        let desde = r.start;
        let hasta = self.cambiar(r, texto, true, cx);
        self.marcado = (hasta > desde).then_some(desde..hasta);
        self.elegido = elegido.map_or(hasta..hasta, |e| {
            let base = self.a_utf16(desde);
            self.rango_de_utf16(&(base + e.start..base + e.end))
        });
        self.al_reves = false;
    }

    fn bounds_for_range(
        &mut self,
        rango: Range<usize>,
        caja: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let linea = self.linea.as_ref()?;
        let r = self.rango_de_utf16(&rango);
        let x = |en| caja.left() + linea.x_for_index(self.a_vista(en)) - self.corrido;
        Some(Bounds::from_corners(point(x(r.start), caja.top()), point(x(r.end), caja.bottom())))
    }

    fn character_index_for_point(
        &mut self,
        donde: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.a_utf16(self.en_punto(donde)))
    }
}

impl Render for Campo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let yo = cx.entity();
        div()
            .id("campo")
            .key_context("Campo")
            .track_focus(&self.foco)
            .on_key_down(cx.listener(Self::tecla))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::abajo))
            .on_mouse_move(cx.listener(|yo, e: &MouseMoveEvent, _, cx| {
                if yo.arrastrando && e.dragging() {
                    let en = yo.en_punto(e.position);
                    yo.mover(en, true, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|yo, _: &MouseUpEvent, _, _| yo.arrastrando = false))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|yo, _: &MouseUpEvent, _, _| yo.arrastrando = false))
            .cursor(CursorStyle::IBeam)
            .size_full()
            .flex()
            .items_center()
            .child(renglon(yo))
    }
}

/// El texto, la selección y el cursor.
fn renglon(campo: Entity<Campo>) -> impl IntoElement {
    let dibujado = campo.clone();
    canvas(
        move |caja, window, cx| {
            let estilo = window.text_style();
            let tam = estilo.font_size.to_pixels(window.rem_size());
            let yo = campo.read(cx);
            let vacio = yo.texto.is_empty();
            let texto: SharedString = if vacio { yo.pista.clone() } else { yo.a_la_vista().into() };
            let trozo = |len, marcado: bool| TextRun {
                len,
                font: estilo.font(),
                color: if vacio { ca(SUAVE, 0.55) } else { estilo.color },
                background_color: None,
                underline: marcado.then(|| UnderlineStyle {
                    color: Some(estilo.color),
                    thickness: px(1.),
                    wavy: false,
                }),
                strikethrough: None,
            };
            let trozos: Vec<TextRun> = match (&yo.marcado, vacio) {
                (Some(m), false) => {
                    let (a, b) = (yo.a_vista(m.start), yo.a_vista(m.end));
                    [trozo(a, false), trozo(b - a, true), trozo(texto.len() - b, false)]
                        .into_iter()
                        .filter(|t| t.len > 0)
                        .collect()
                }
                _ => vec![trozo(texto.len(), false)],
            };
            let linea = window.text_system().shape_line(texto, tam, &trozos, None);
            campo.update(cx, |yo, _| {
                let x = if vacio { px(0.) } else { linea.x_for_index(yo.a_vista(yo.cursor())) };
                // El cursor siempre a la vista, y sin hueco al final si cabe todo.
                let ancho = caja.size.width - px(2.);
                yo.corrido = yo.corrido.min(x).max(x - ancho).min((linea.width - ancho).max(px(0.))).max(px(0.));
                yo.caja = caja;
                yo.linea = Some(linea.clone());
                (linea, x - yo.corrido, yo.corrido, vacio)
            })
        },
        move |caja, (linea, cursor, corrido, vacio), window, cx| {
            let (foco, elegido, enfocado) = {
                let yo = dibujado.read(cx);
                let x = |en| linea.x_for_index(yo.a_vista(en)) - corrido;
                let elegido = (!yo.elegido.is_empty() && !vacio).then(|| (x(yo.elegido.start), x(yo.elegido.end)));
                (yo.foco.clone(), elegido, yo.foco.is_focused(window))
            };
            window.handle_input(&foco, ElementInputHandler::new(caja, dibujado.clone()), cx);
            let alto = window.line_height();
            let arriba = caja.top() + (caja.size.height - alto) / 2.;
            window.with_content_mask(Some(gpui::ContentMask { bounds: caja }), |window| {
                if let Some((a, b)) = elegido.filter(|_| enfocado) {
                    let zona =
                        Bounds::from_corners(point(caja.left() + a, arriba), point(caja.left() + b, arriba + alto));
                    window.paint_quad(fill(zona, ca(VIOLETA, 0.35)));
                }
                let _ = linea.paint(point(caja.left() - corrido, arriba), alto, TextAlign::Left, None, window, cx);
                if enfocado {
                    let zona = Bounds::new(point(caja.left() + cursor, arriba + px(2.)), size(px(1.5), alto - px(4.)));
                    window.paint_quad(fill(zona, c(TINTA)));
                }
            });
        },
    )
    .size_full()
}
