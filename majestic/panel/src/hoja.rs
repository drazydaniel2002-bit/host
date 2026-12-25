//! El editor de archivos: un texto de muchas líneas, con números, colores, selección, portapapeles y deshacer. Solo se
//! mide y se pinta lo que se ve, así que un archivo de cincuenta mil líneas va igual que uno de diez.
use crate::estilo::*;
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, Entity, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, ScrollEvent, ShapedLine, SharedString, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, canvas,
    div, fill, point, prelude::*, px, size,
};
use std::ops::Range;

/// Lo que ha pasado en la hoja.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suceso {
    /// Ha cambiado el texto.
    Cambia,
    /// Ctrl+S.
    Guarda,
    /// Ctrl+F.
    Busca,
}

/// De qué se pinta cada trozo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clase {
    Normal,
    Comentario,
    Seccion,
    Clave,
    Texto,
    Valor,
}

impl Clase {
    fn color(self) -> Hsla {
        c(match self {
            Self::Normal => TINTA,
            Self::Comentario => TENUE,
            Self::Seccion => VIOLETA,
            Self::Clave => LILA,
            Self::Texto => VERDE_TEXTO,
            Self::Valor => 0xffd9b0,
        })
    }
}

/// Cómo se colorea un archivo, por su final.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sintaxis {
    #[default]
    Ninguna,
    /// `clave = valor` y `[sección]`: toml, properties, ini, cfg.
    Claves,
    /// `clave: valor`: yml.
    Dos,
    Json,
}

impl Sintaxis {
    pub fn de(archivo: &str) -> Self {
        match archivo.rsplit_once('.').map_or("", |(_, f)| f).to_ascii_lowercase().as_str() {
            "toml" | "properties" | "ini" | "cfg" | "conf" => Self::Claves,
            "yml" | "yaml" => Self::Dos,
            "json" | "mcmeta" => Self::Json,
            _ => Self::Ninguna,
        }
    }

    /// Los trozos de una línea, seguidos y enteros.
    fn trozos(self, linea: &str) -> Vec<(usize, Clase)> {
        let entero = |clase| vec![(linea.len(), clase)];
        let limpia = linea.trim_start();
        let sangria = linea.len() - limpia.len();
        let separa = match self {
            Self::Ninguna => return entero(Clase::Normal),
            _ if limpia.starts_with(['#', ';']) && self != Self::Json => return entero(Clase::Comentario),
            Self::Claves if limpia.starts_with('[') => return entero(Clase::Seccion),
            Self::Claves => '=',
            Self::Dos | Self::Json => ':',
        };
        let mut trozos = Vec::new();
        let mut resto = linea;
        // La clave: hasta el separador que no va entre comillas.
        let mut comillas = false;
        let corte = limpia.char_indices().find_map(|(i, letra)| {
            if letra == '"' {
                comillas = !comillas;
            }
            (letra == separa && !comillas).then_some(sangria + i)
        });
        if let Some(corte) = corte {
            trozos.push((corte, Clase::Clave));
            trozos.push((1, Clase::Normal));
            resto = &linea[corte + 1..];
        }
        // El valor: lo que va entre comillas, los números y las palabras; y un comentario al final.
        let letras: Vec<(usize, char)> = resto.char_indices().collect();
        let (mut i, mut desde) = (0, 0);
        let en = |i: usize| letras.get(i).map_or(resto.len(), |(b, _)| *b);
        let mut normal = |hasta: usize, clase: Clase, largo: usize, desde: &mut usize| {
            if hasta > *desde {
                trozos.push((hasta - *desde, Clase::Normal));
            }
            trozos.push((largo, clase));
            *desde = hasta + largo;
        };
        while let Some(&(byte, letra)) = letras.get(i) {
            let clase = match letra {
                '"' | '\'' => {
                    let mut j = i + 1;
                    while j < letras.len() && letras[j].1 != letra {
                        j += if letras[j].1 == '\\' { 2 } else { 1 };
                    }
                    i = (j + 1).min(letras.len());
                    Clase::Texto
                }
                '#' if self != Self::Json => {
                    i = letras.len();
                    Clase::Comentario
                }
                _ if letra.is_alphanumeric() || letra == '-' => {
                    while letras.get(i).is_some_and(|(_, l)| l.is_alphanumeric() || "-_.+".contains(*l)) {
                        i += 1;
                    }
                    Clase::Valor
                }
                _ => {
                    i += 1;
                    continue;
                }
            };
            normal(byte, clase, en(i) - byte, &mut desde);
        }
        if resto.len() > desde {
            trozos.push((resto.len() - desde, Clase::Normal));
        }
        trozos.retain(|(largo, _)| *largo > 0);
        trozos
    }
}

/// Un cambio que se puede deshacer: en `en` había `antes` y ahora hay `ahora`.
#[derive(Clone, Debug)]
struct Cambio {
    en: usize,
    antes: String,
    ahora: String,
}

const DESHACER: usize = 1000;

/// El texto y dónde empieza cada línea.
#[derive(Debug, Default)]
struct Documento {
    texto: String,
    inicios: Vec<usize>,
    antes: Vec<Cambio>,
    despues: Vec<Cambio>,
    /// El último cambio fue escribir: las letras seguidas se deshacen juntas.
    escribiendo: bool,
}

impl Documento {
    fn nuevo(texto: String) -> Self {
        let mut yo = Self { texto, ..Self::default() };
        yo.contar_desde(0);
        yo
    }

    /// Vuelve a buscar los principios de línea desde la que tiene `en`.
    fn contar_desde(&mut self, en: usize) {
        let linea = self.inicios.partition_point(|i| *i <= en).max(1);
        self.inicios.truncate(linea);
        if self.inicios.is_empty() {
            self.inicios.push(0);
        }
        let desde = self.inicios.last().copied().unwrap_or(0);
        self.inicios.extend(self.texto[desde..].match_indices('\n').map(|(i, _)| desde + i + 1));
    }

    fn lineas(&self) -> usize {
        self.inicios.len()
    }

    /// La línea en la que cae un byte.
    fn linea_de(&self, en: usize) -> usize {
        self.inicios.partition_point(|i| *i <= en).saturating_sub(1)
    }

    /// Los bytes de una línea, sin su salto.
    fn rango(&self, linea: usize) -> Range<usize> {
        let desde = self.inicios.get(linea).copied().unwrap_or(self.texto.len());
        let hasta = self.inicios.get(linea + 1).map_or(self.texto.len(), |i| i - 1);
        desde..hasta
    }

    fn poner(&mut self, en: usize, quita: usize, pone: &str) {
        self.texto.replace_range(en..en + quita, pone);
        self.contar_desde(en);
    }

    fn cambiar(&mut self, rango: Range<usize>, nuevo: &str, escribiendo: bool) {
        self.despues.clear();
        let sigue = escribiendo && self.escribiendo && !nuevo.starts_with(char::is_whitespace);
        match self.antes.last_mut().filter(|u| sigue && rango.is_empty() && u.en + u.ahora.len() == rango.start) {
            Some(ultimo) => ultimo.ahora.push_str(nuevo),
            None => {
                if self.antes.len() == DESHACER {
                    self.antes.remove(0);
                }
                let antes = self.texto[rango.clone()].to_string();
                self.antes.push(Cambio { en: rango.start, antes, ahora: nuevo.into() });
            }
        }
        self.escribiendo = escribiendo;
        self.poner(rango.start, rango.len(), nuevo);
    }

    /// Deshace o rehace. Devuelve dónde queda el cursor.
    fn volver(&mut self, atras: bool) -> Option<usize> {
        self.escribiendo = false;
        let cambio = if atras { self.antes.pop()? } else { self.despues.pop()? };
        let (quita, pone) = if atras { (&cambio.ahora, &cambio.antes) } else { (&cambio.antes, &cambio.ahora) };
        self.poner(cambio.en, quita.len(), pone);
        let cursor = cambio.en + pone.len();
        if atras {
            self.despues.push(cambio)
        } else {
            self.antes.push(cambio)
        }
        Some(cursor)
    }

    fn vecina(&self, en: usize, delante: bool) -> usize {
        if delante {
            self.texto[en..].chars().next().map_or(en, |c| en + c.len_utf8())
        } else {
            self.texto[..en].chars().next_back().map_or(en, |c| en - c.len_utf8())
        }
    }

    /// El principio o el final de la palabra que hay hacia ese lado.
    fn palabra(&self, en: usize, delante: bool) -> usize {
        let de_palabra = |c: char| c.is_alphanumeric() || c == '_';
        let mut i = en;
        for dentro in [false, true] {
            loop {
                let otra = self.vecina(i, delante);
                let letra = self.texto[i.min(otra)..i.max(otra)].chars().next();
                if letra.is_none_or(|c| de_palabra(c) != dentro) {
                    break;
                }
                i = otra;
            }
        }
        i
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
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Arrastra {
    Nada,
    Texto,
    /// La barra de la derecha.
    Barra,
}

pub struct Hoja {
    foco: FocusHandle,
    doc: Documento,
    sintaxis: Sintaxis,
    /// En bytes; el cursor está en el principio si `al_reves`.
    elegido: Range<usize>,
    al_reves: bool,
    /// Lo que se está componiendo (una tilde a medias, un teclado chino).
    marcado: Option<Range<usize>>,
    /// Hacia qué altura van las flechas de arriba y abajo aunque pasen por una línea corta.
    columna: Option<Pixels>,
    corrido: Point<Pixels>,
    /// En el próximo dibujo, que el cursor quede a la vista.
    seguir: bool,
    /// Cómo se dibujó la última vez, para el ratón: el sitio del texto, el alto de línea y las líneas desde `primera`.
    caja: Bounds<Pixels>,
    alto: Pixels,
    primera: usize,
    vistas: Vec<ShapedLine>,
    /// La línea más ancha que se ha visto.
    ancho: Pixels,
    arrastra: Arrastra,
}

impl EventEmitter<Suceso> for Hoja {}

impl Focusable for Hoja {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.foco.clone()
    }
}

const NUMEROS: f32 = 58.;
const BARRA: f32 = 12.;

impl Hoja {
    pub fn nueva(texto: String, sintaxis: Sintaxis, cx: &mut Context<Self>) -> Self {
        Self {
            foco: cx.focus_handle().tab_stop(true),
            doc: Documento::nuevo(texto),
            sintaxis,
            elegido: 0..0,
            al_reves: false,
            marcado: None,
            columna: None,
            corrido: Point::default(),
            seguir: false,
            caja: Bounds::default(),
            alto: px(20.),
            primera: 0,
            vistas: Vec::new(),
            ancho: px(0.),
            arrastra: Arrastra::Nada,
        }
    }

    pub fn texto(&self) -> &str {
        &self.doc.texto
    }

    /// Línea y columna del cursor, desde 1.
    pub fn donde(&self) -> (usize, usize) {
        let cursor = self.cursor();
        let linea = self.doc.linea_de(cursor);
        (linea + 1, self.doc.texto[self.doc.rango(linea).start..cursor].chars().count() + 1)
    }

    /// Elige lo siguiente que coincida, sin mirar mayúsculas. Devuelve si hay algo.
    pub fn buscar(&mut self, que: &str, cx: &mut Context<Self>) -> bool {
        let que = que.to_lowercase();
        if que.is_empty() {
            return false;
        }
        // Línea a línea: así las letras que cambian de tamaño en minúsculas no descolocan lo demás.
        let (total, cursor) = (self.doc.lineas(), self.elegido.end);
        let empieza = self.doc.linea_de(cursor);
        for vuelta in 0..=total {
            let linea = (empieza + vuelta) % total;
            let rango = self.doc.rango(linea);
            let texto = &self.doc.texto[rango.clone()];
            let baja = texto.to_lowercase();
            let salta = if vuelta == 0 { cursor - rango.start } else { 0 };
            let Some(i) = baja.match_indices(&que).map(|(i, _)| i).find(|i| *i >= salta) else { continue };
            // Si al pasarla a minúsculas no mide lo mismo, se elige la línea entera.
            let hallado = if baja.len() == texto.len() && texto.is_char_boundary(i + que.len()) {
                rango.start + i..rango.start + i + que.len()
            } else {
                rango
            };
            self.elegido = hallado;
            self.al_reves = false;
            self.seguir = true;
            cx.notify();
            return true;
        }
        false
    }

    fn cursor(&self) -> usize {
        if self.al_reves { self.elegido.start } else { self.elegido.end }
    }

    fn mover(&mut self, a: usize, alargando: bool, cx: &mut Context<Self>) {
        let fijo = if alargando { if self.al_reves { self.elegido.end } else { self.elegido.start } } else { a };
        self.elegido = fijo.min(a)..fijo.max(a);
        self.al_reves = a < fijo;
        self.doc.escribiendo = false;
        self.columna = None;
        self.seguir = true;
        cx.notify();
    }

    /// Una línea medida como se pinta, aunque no esté a la vista.
    fn medir(&self, linea: usize, window: &mut Window) -> ShapedLine {
        if let Some(l) = linea.checked_sub(self.primera).and_then(|i| self.vistas.get(i)) {
            return l.clone();
        }
        medir(self, linea, window)
    }

    /// Tantas líneas arriba o abajo, a la misma altura.
    fn saltar(&mut self, cuantas: isize, alargando: bool, window: &mut Window, cx: &mut Context<Self>) {
        let cursor = self.cursor();
        let linea = self.doc.linea_de(cursor);
        let x =
            self.columna.unwrap_or_else(|| self.medir(linea, window).x_for_index(cursor - self.doc.rango(linea).start));
        let destino = linea.saturating_add_signed(cuantas).min(self.doc.lineas() - 1);
        let a = if destino == linea {
            if cuantas < 0 { 0 } else { self.doc.texto.len() }
        } else {
            self.doc.rango(destino).start + self.medir(destino, window).closest_index_for_x(x)
        };
        self.mover(a, alargando, cx);
        self.columna = Some(x);
    }

    fn cambiar(&mut self, rango: Range<usize>, nuevo: &str, escribiendo: bool, cx: &mut Context<Self>) {
        let limpio: String = nuevo.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
        if rango.is_empty() && limpio.is_empty() {
            return;
        }
        let a = rango.start + limpio.len();
        self.doc.cambiar(rango, &limpio, escribiendo);
        self.puesto(a, cx);
    }

    /// Después de un cambio: el cursor en `a`.
    fn puesto(&mut self, a: usize, cx: &mut Context<Self>) {
        self.elegido = a..a;
        self.al_reves = false;
        self.columna = None;
        self.seguir = true;
        self.vistas.clear();
        cx.emit(Suceso::Cambia);
        cx.notify();
    }

    fn borrar(&mut self, hasta: usize, cx: &mut Context<Self>) {
        let en = self.elegido.start;
        let rango = if self.elegido.is_empty() { hasta.min(en)..hasta.max(en) } else { self.elegido.clone() };
        self.cambiar(rango, "", false, cx);
    }

    /// Mete o saca dos espacios delante de las líneas elegidas.
    fn sangrar(&mut self, saca: bool, cx: &mut Context<Self>) {
        let (primera, mut ultima) = (self.doc.linea_de(self.elegido.start), self.doc.linea_de(self.elegido.end));
        if ultima > primera && self.doc.rango(ultima).start == self.elegido.end {
            ultima -= 1;
        }
        let rango = self.doc.rango(primera).start..self.doc.rango(ultima).end;
        let nuevo: Vec<String> = self.doc.texto[rango.clone()]
            .split('\n')
            .map(|l| {
                if saca {
                    l.strip_prefix("  ").or_else(|| l.strip_prefix([' ', '\t'])).unwrap_or(l).to_string()
                } else if l.is_empty() {
                    String::new()
                } else {
                    format!("  {l}")
                }
            })
            .collect();
        let nuevo = nuevo.join("\n");
        if nuevo != self.doc.texto[rango.clone()] {
            let desde = rango.start;
            self.cambiar(rango, &nuevo, false, cx);
            self.elegido = desde..desde + nuevo.len();
        }
    }

    fn tecla(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &e.keystroke.modifiers;
        // AltGr llega en Windows como Ctrl+Alt: escribe @, # y |, no es un atajo.
        let mando = (m.control || m.platform) && !m.alt;
        let cursor = self.cursor();
        let linea = self.doc.rango(self.doc.linea_de(cursor));
        let pagina = ((self.caja.size.height / self.alto) as isize - 1).max(1);
        match e.keystroke.key.as_str() {
            "left" | "right" => {
                let delante = e.keystroke.key == "right";
                let a = if mando {
                    self.doc.palabra(cursor, delante)
                } else if !self.elegido.is_empty() && !m.shift {
                    if delante { self.elegido.end } else { self.elegido.start }
                } else {
                    self.doc.vecina(cursor, delante)
                };
                self.mover(a, m.shift, cx);
            }
            "up" => self.saltar(-1, m.shift, window, cx),
            "down" => self.saltar(1, m.shift, window, cx),
            "pageup" => self.saltar(-pagina, m.shift, window, cx),
            "pagedown" => self.saltar(pagina, m.shift, window, cx),
            "home" if mando => self.mover(0, m.shift, cx),
            "end" if mando => self.mover(self.doc.texto.len(), m.shift, cx),
            "home" => {
                // Primero a la primera letra y, si ya está ahí, al principio del todo.
                let texto = &self.doc.texto[linea.clone()];
                let letra = linea.start + texto.len() - texto.trim_start().len();
                self.mover(if cursor == letra { linea.start } else { letra }, m.shift, cx);
            }
            "end" => self.mover(linea.end, m.shift, cx),
            "backspace" => {
                let a = if mando { self.doc.palabra(cursor, false) } else { self.doc.vecina(cursor, false) };
                self.borrar(a, cx);
            }
            "delete" => {
                let a = if mando { self.doc.palabra(cursor, true) } else { self.doc.vecina(cursor, true) };
                self.borrar(a, cx);
            }
            "enter" => {
                // La línea nueva empieza a la misma altura.
                let texto = &self.doc.texto[linea.start..self.elegido.start.max(linea.start).min(linea.end)];
                let sangria: String = texto.chars().take_while(|c| matches!(c, ' ' | '\t')).collect();
                self.cambiar(self.elegido.clone(), &format!("\n{sangria}"), false, cx);
            }
            "tab" if m.shift => self.sangrar(true, cx),
            "tab" if self.doc.texto[self.elegido.clone()].contains('\n') => self.sangrar(false, cx),
            "tab" => self.cambiar(self.elegido.clone(), "  ", false, cx),
            "a" if mando => {
                self.elegido = 0..self.doc.texto.len();
                self.al_reves = false;
                cx.notify();
            }
            "c" | "x" if mando => {
                // Sin nada elegido, la línea entera.
                if self.elegido.is_empty() {
                    self.elegido = linea.start..(linea.end + 1).min(self.doc.texto.len());
                }
                cx.write_to_clipboard(ClipboardItem::new_string(self.doc.texto[self.elegido.clone()].into()));
                if e.keystroke.key == "x" {
                    self.borrar(cursor, cx);
                }
                cx.notify();
            }
            "v" if mando => {
                if let Some(texto) = cx.read_from_clipboard().and_then(|t| t.text()) {
                    self.cambiar(self.elegido.clone(), &texto, false, cx);
                }
            }
            "z" if mando && !m.shift => self.volver(true, cx),
            "y" | "z" if mando => self.volver(false, cx),
            "s" if mando => cx.emit(Suceso::Guarda),
            "f" if mando => cx.emit(Suceso::Busca),
            "escape" => window.blur(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn volver(&mut self, atras: bool, cx: &mut Context<Self>) {
        if let Some(cursor) = self.doc.volver(atras) {
            self.puesto(cursor, cx);
        }
    }

    /// El byte que hay bajo el ratón.
    fn en_punto(&self, donde: Point<Pixels>) -> usize {
        let y = (donde.y - self.caja.top() + self.corrido.y).max(px(0.));
        let linea = ((y / self.alto) as usize).min(self.doc.lineas() - 1);
        let rango = self.doc.rango(linea);
        // Al arrastrar fuera por arriba o por abajo la línea puede no estar medida.
        let Some(l) = linea.checked_sub(self.primera).and_then(|i| self.vistas.get(i)) else {
            return if donde.y < self.caja.top() { rango.start } else { rango.end };
        };
        rango.start + l.closest_index_for_x(donde.x - self.caja.left() + self.corrido.x).min(rango.len())
    }

    /// Lo que mide todo el texto, con un poco de aire al final.
    fn alto_total(&self) -> Pixels {
        self.alto * self.doc.lineas() as f32 + self.caja.size.height / 3.
    }

    fn limitar(&mut self) {
        let maximo = point(
            (self.ancho + px(40.) - self.caja.size.width).max(px(0.)),
            (self.alto_total() - self.caja.size.height).max(px(0.)),
        );
        self.corrido = point(self.corrido.x.max(px(0.)).min(maximo.x), self.corrido.y.max(px(0.)).min(maximo.y));
    }

    /// Lleva la barra a donde está el ratón.
    fn barra_a(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let parte = (y - self.caja.top()) / self.caja.size.height;
        self.corrido.y = self.alto_total() * parte - self.caja.size.height / 2.;
        self.limitar();
        cx.notify();
    }

    fn abajo(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.foco, cx);
        cx.stop_propagation();
        if e.position.x > self.caja.right() - px(BARRA) {
            self.arrastra = Arrastra::Barra;
            return self.barra_a(e.position.y, cx);
        }
        let en = self.en_punto(e.position);
        match e.click_count {
            0 | 1 => {
                self.mover(en, e.modifiers.shift, cx);
                self.arrastra = Arrastra::Texto;
            }
            2 => {
                self.elegido = self.doc.palabra(self.doc.vecina(en, true), false).min(en)..self.doc.palabra(en, true);
                self.al_reves = false;
            }
            _ => {
                let linea = self.doc.rango(self.doc.linea_de(en));
                self.elegido = linea.start..(linea.end + 1).min(self.doc.texto.len());
                self.al_reves = false;
            }
        }
        cx.notify();
    }

    fn arrastrado(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        match self.arrastra {
            _ if !e.dragging() => self.arrastra = Arrastra::Nada,
            Arrastra::Nada => {}
            Arrastra::Texto => {
                let en = self.en_punto(e.position);
                self.mover(en, true, cx);
            }
            Arrastra::Barra => self.barra_a(e.position.y, cx),
        }
    }

    fn rueda(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let mut paso = e.delta.pixel_delta(self.alto * 3.);
        if e.modifiers.shift && paso.x == px(0.) {
            paso = point(paso.y, px(0.));
        }
        self.corrido -= paso;
        self.limitar();
        cx.stop_propagation();
        cx.notify();
    }

    fn rango_de_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.doc.de_utf16(r.start)..self.doc.de_utf16(r.end)
    }

    fn rango_a_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.doc.a_utf16(r.start)..self.doc.a_utf16(r.end)
    }

    /// Lo que cambia el sistema al escribir: lo que diga él, lo que se compone o lo elegido.
    fn por_cambiar(&mut self, rango: Option<Range<usize>>) -> Range<usize> {
        let marcado = self.marcado.take();
        rango.map(|r| self.rango_de_utf16(&r)).or(marcado).unwrap_or_else(|| self.elegido.clone())
    }
}

impl EntityInputHandler for Hoja {
    fn text_for_range(
        &mut self,
        rango: Range<usize>,
        ajustado: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.rango_de_utf16(&rango);
        *ajustado = Some(self.rango_a_utf16(&r));
        Some(self.doc.texto[r].to_string())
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
        let r = self.por_cambiar(rango);
        self.cambiar(r, texto, true, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        rango: Option<Range<usize>>,
        texto: &str,
        elegido: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = self.por_cambiar(rango);
        let desde = r.start;
        self.cambiar(r, texto, true, cx);
        let hasta = self.elegido.end.max(desde);
        self.marcado = (hasta > desde).then_some(desde..hasta);
        if let Some(e) = elegido {
            let base = self.doc.a_utf16(desde);
            self.elegido = self.rango_de_utf16(&(base + e.start..base + e.end));
        }
    }

    fn bounds_for_range(
        &mut self,
        rango: Range<usize>,
        _: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let r = self.rango_de_utf16(&rango);
        let linea = self.doc.linea_de(r.start);
        let medida = self.medir(linea, window);
        let desde = self.doc.rango(linea).start;
        let arriba = self.caja.top() + self.alto * linea as f32 - self.corrido.y;
        let x = |en: usize| self.caja.left() + medida.x_for_index(en.saturating_sub(desde)) - self.corrido.x;
        Some(Bounds::from_corners(point(x(r.start), arriba), point(x(r.end), arriba + self.alto)))
    }

    fn character_index_for_point(
        &mut self,
        donde: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.doc.a_utf16(self.en_punto(donde)))
    }
}

impl Render for Hoja {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let yo = cx.entity();
        div()
            .id("hoja")
            .key_context("Hoja")
            .track_focus(&self.foco)
            .on_key_down(cx.listener(Self::tecla))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::abajo))
            .on_mouse_move(cx.listener(|yo, e: &MouseMoveEvent, _, cx| yo.arrastrado(e, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|yo, _: &MouseUpEvent, _, _| yo.arrastra = Arrastra::Nada))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|yo, _: &MouseUpEvent, _, _| yo.arrastra = Arrastra::Nada))
            .on_scroll(cx.listener(|yo, e: &ScrollEvent, _, cx| yo.rueda(e, cx)))
            .cursor(CursorStyle::IBeam)
            .size_full()
            .font_family(CONSOLA)
            .text_size(px(13.5))
            .line_height(px(20.))
            .child(dibujo(yo))
    }
}

fn medir(hoja: &Hoja, linea: usize, window: &mut Window) -> ShapedLine {
    let estilo = window.text_style();
    let tam = estilo.font_size.to_pixels(window.rem_size());
    let rango = hoja.doc.rango(linea);
    let texto = &hoja.doc.texto[rango.clone()];
    let marcado = hoja.marcado.as_ref().filter(|m| m.start >= rango.start && m.end <= rango.end);
    let trozo = |len, color, subrayado: bool| TextRun {
        len,
        font: gpui::Font { family: CONSOLA.into(), ..estilo.font() },
        color,
        background_color: None,
        underline: subrayado.then_some(UnderlineStyle { color: Some(color), thickness: px(1.), wavy: false }),
        strikethrough: None,
    };
    let trozos: Vec<TextRun> = match marcado {
        Some(m) => {
            let (a, b) = (m.start - rango.start, m.end - rango.start);
            [(a, false), (b - a, true), (texto.len() - b, false)]
                .into_iter()
                .filter(|(n, _)| *n > 0)
                .map(|(n, si)| trozo(n, c(TINTA), si))
                .collect()
        }
        None => hoja.sintaxis.trozos(texto).into_iter().map(|(n, clase)| trozo(n, clase.color(), false)).collect(),
    };
    // El tabulador no tiene letra: ocupa lo mismo que un espacio, sin mover los bytes de sitio.
    let texto: SharedString = texto.replace('\t', " ").into();
    window.text_system().shape_line(texto, tam, &trozos, None)
}

/// Lo que se calcula antes de pintar.
struct Pintura {
    lineas: Vec<ShapedLine>,
    primera: usize,
    corrido: Point<Pixels>,
    texto: Bounds<Pixels>,
    alto: Pixels,
    total: Pixels,
}

fn dibujo(hoja: Entity<Hoja>) -> impl IntoElement {
    let pintada = hoja.clone();
    canvas(
        move |caja, window, cx| {
            let alto = window.line_height();
            hoja.update(cx, |yo, _| {
                yo.caja = Bounds::from_corners(point(caja.left() + px(NUMEROS), caja.top()), caja.bottom_right());
                yo.alto = alto;
                if std::mem::take(&mut yo.seguir) {
                    let cursor = yo.cursor();
                    let linea = yo.doc.linea_de(cursor);
                    let y = alto * linea as f32;
                    let x = medir(yo, linea, window).x_for_index(cursor - yo.doc.rango(linea).start);
                    let (w, h) = (yo.caja.size.width - px(BARRA + 24.), yo.caja.size.height - alto);
                    yo.corrido = point(yo.corrido.x.min(x).max(x - w), yo.corrido.y.min(y).max(y - h));
                    yo.ancho = yo.ancho.max(x);
                }
                yo.limitar();
                let primera = (yo.corrido.y / alto) as usize;
                let caben = (yo.caja.size.height / alto) as usize + 2;
                let lineas: Vec<ShapedLine> =
                    (primera..(primera + caben).min(yo.doc.lineas())).map(|i| medir(yo, i, window)).collect();
                yo.ancho = lineas.iter().map(|l| l.width).fold(yo.ancho, Pixels::max);
                yo.primera = primera;
                yo.vistas.clone_from(&lineas);
                Pintura { lineas, primera, corrido: yo.corrido, texto: yo.caja, alto, total: yo.alto_total() }
            })
        },
        move |caja, p, window, cx| {
            let yo = pintada.read(cx);
            let foco = yo.foco.clone();
            let enfocado = foco.is_focused(window);
            let (elegido, cursor) = (yo.elegido.clone(), yo.cursor());
            let del_cursor = yo.doc.linea_de(cursor);
            let rangos: Vec<Range<usize>> = (0..p.lineas.len()).map(|i| yo.doc.rango(p.primera + i)).collect();
            window.handle_input(&foco, ElementInputHandler::new(p.texto, pintada.clone()), cx);
            let y_de = |i: usize| p.texto.top() + p.alto * (p.primera + i) as f32 - p.corrido.y;
            let estilo = window.text_style();
            let tam = px(12.);
            window.with_content_mask(Some(gpui::ContentMask { bounds: caja }), |window| {
                for i in 0..p.lineas.len() {
                    let n = p.primera + i;
                    let texto: SharedString = (n + 1).to_string().into();
                    let trozo = TextRun {
                        len: texto.len(),
                        font: gpui::Font { family: CONSOLA.into(), ..estilo.font() },
                        color: ca(if n == del_cursor { SUAVE } else { TENUE }, 0.75),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let numero = window.text_system().shape_line(texto, tam, &[trozo], None);
                    let x = p.texto.left() - px(16.) - numero.width;
                    let _ = numero.paint(point(x, y_de(i)), p.alto, TextAlign::Left, None, window, cx);
                }
            });
            window.with_content_mask(Some(gpui::ContentMask { bounds: p.texto }), |window| {
                for (i, (linea, rango)) in p.lineas.iter().zip(&rangos).enumerate() {
                    let (x0, y) = (p.texto.left() - p.corrido.x, y_de(i));
                    if enfocado && p.primera + i == del_cursor && elegido.is_empty() {
                        let zona = Bounds::new(point(p.texto.left(), y), size(p.texto.size.width, p.alto));
                        window.paint_quad(fill(zona, ca(0xffffff, 0.035)));
                    }
                    let (a, b) = (elegido.start.max(rango.start), elegido.end.min(rango.end));
                    if !elegido.is_empty() && a <= b && elegido.end > rango.start {
                        // El salto de línea elegido se ve como un trozo más.
                        let salto = if elegido.end > rango.end { px(7.) } else { px(0.) };
                        let zona = Bounds::from_corners(
                            point(x0 + linea.x_for_index(a - rango.start), y),
                            point(x0 + linea.x_for_index(b - rango.start) + salto, y + p.alto),
                        );
                        window.paint_quad(fill(zona, ca(VIOLETA, if enfocado { 0.35 } else { 0.18 })));
                    }
                    let _ = linea.paint(point(x0, y), p.alto, TextAlign::Left, None, window, cx);
                    if enfocado && p.primera + i == del_cursor {
                        let x = x0 + linea.x_for_index(cursor - rango.start);
                        window.paint_quad(fill(
                            Bounds::new(point(x, y + px(2.)), size(px(1.5), p.alto - px(4.))),
                            c(TINTA),
                        ));
                    }
                }
                let ventana = p.texto.size.height;
                if p.total > ventana {
                    let alto = (ventana * (ventana / p.total)).max(px(28.));
                    let y = (ventana - alto) * (p.corrido.y / (p.total - ventana));
                    let zona = Bounds::new(
                        point(p.texto.right() - px(BARRA - 3.), p.texto.top() + y),
                        size(px(BARRA - 6.), alto),
                    );
                    window.paint_quad(fill(zona, ca(0xffffff, 0.2)).corner_radii(px(3.)));
                }
            });
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clases(s: Sintaxis, linea: &str) -> Vec<(&str, Clase)> {
        let mut en = 0;
        let trozos = s.trozos(linea);
        assert_eq!(trozos.iter().map(|(n, _)| n).sum::<usize>(), linea.len(), "{linea}");
        trozos
            .into_iter()
            .map(|(n, clase)| {
                en += n;
                (&linea[en - n..en], clase)
            })
            .collect()
    }

    #[test]
    fn las_lineas_siguen_en_su_sitio_al_cambiar() {
        let mut d = Documento::nuevo("uno\ndos\n\nñandú".into());
        assert_eq!((d.lineas(), d.rango(1), d.rango(2), d.rango(3)), (4, 4..7, 8..8, 9..16));
        assert_eq!((d.linea_de(3), d.linea_de(4), d.linea_de(16)), (0, 1, 3));
        // Escribir seguido se deshace junto; pegar, aparte.
        for (i, letra) in ["a", "b"].iter().enumerate() {
            d.cambiar(3 + i..3 + i, letra, true);
        }
        d.cambiar(0..0, "x\ny\n", false);
        assert_eq!((d.texto.as_str(), d.lineas()), ("x\ny\nunoab\ndos\n\nñandú", 6));
        assert_eq!(d.volver(true), Some(0));
        assert_eq!(d.volver(true), Some(3));
        assert_eq!(d.volver(true), None);
        assert_eq!(d.texto, "uno\ndos\n\nñandú");
        assert_eq!(d.volver(false), Some(5));
        assert_eq!(d.texto, "unoab\ndos\n\nñandú");
        d.cambiar(5..10, "", false);
        assert_eq!((d.texto.as_str(), d.lineas()), ("unoab\nñandú", 2));
        // Un documento vacío tiene una línea.
        let mut d = Documento::nuevo(String::new());
        assert_eq!((d.lineas(), d.rango(0)), (1, 0..0));
        d.cambiar(0..0, "\n", true);
        assert_eq!(d.lineas(), 2);
        assert_eq!(Documento::nuevo("hola mundo_1 = ñ".into()).palabra(5, true), 12);
        assert_eq!(Documento::nuevo("hola mundo_1 = ñ".into()).palabra(13, false), 5);
    }

    #[test]
    fn los_colores_cubren_la_linea_entera() {
        use Clase::*;
        assert_eq!(
            clases(Sintaxis::Claves, "  motd = \"a # = b\" # hola"),
            [
                ("  motd ", Clave),
                ("=", Normal),
                (" ", Normal),
                ("\"a # = b\"", Texto),
                (" ", Normal),
                ("# hola", Comentario)
            ]
        );
        assert_eq!(clases(Sintaxis::Claves, "[networking.java]"), [("[networking.java]", Seccion)]);
        assert_eq!(
            clases(Sintaxis::Json, "\"a:ñ\": [1, true],"),
            [
                ("\"a:ñ\"", Clave),
                (":", Normal),
                (" [", Normal),
                ("1", Valor),
                (", ", Normal),
                ("true", Valor),
                ("],", Normal)
            ]
        );
        for linea in ["", "=", "\"sin cerrar", "a = \"x\\", "ñ: 'é' # ü", "\t"] {
            for s in [Sintaxis::Ninguna, Sintaxis::Claves, Sintaxis::Dos, Sintaxis::Json] {
                clases(s, linea);
            }
        }
    }
}
