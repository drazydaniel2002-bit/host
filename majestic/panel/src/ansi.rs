//! Las líneas del motor traen colores ANSI: aquí se pasan a los del panel y se mira si es un aviso o un error.
use crate::estilo::*;
use gpui::{FontWeight, HighlightStyle, Hsla, SharedString};
use majestic_host_nucleo::protocolo::{Linea, Origen};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nivel {
    Normal,
    Aviso,
    Error,
}

/// Una línea lista para dibujar.
pub struct Renglon {
    pub n: u64,
    pub origen: Origen,
    pub texto: SharedString,
    pub colores: Vec<(Range<usize>, HighlightStyle)>,
    pub nivel: Nivel,
}

/// Los 16 colores de una terminal, legibles sobre el fondo del panel. Los del acento no se usan: aquí el color dice algo.
const PALETA: [u32; 16] = [
    0x877ca0, 0xff5d73, 0x3ddc97, 0xffc857, 0x7ea6ff, 0xc792ff, 0x5cdcff, 0xd9d2ea, 0x877ca0, 0xff8a9a, 0x8ef2c6,
    0xffd98a, 0xa9c3ff, 0xdcb8ff, 0xa8ebff, 0xffffff,
];

fn de_256(n: u32) -> u32 {
    match n {
        0..=15 => PALETA[n as usize],
        16..=231 => {
            let n = n - 16;
            let v = |x: u32| if x == 0 { 0 } else { 55 + x * 40 };
            (v(n / 36) << 16) | (v(n / 6 % 6) << 8) | v(n % 6)
        }
        _ => {
            let v = 8 + (n.min(255) - 232) * 10;
            (v << 16) | (v << 8) | v
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Pinta {
    color: Option<u32>,
    tenue: bool,
    fuerte: bool,
    subrayado: bool,
}

impl Pinta {
    fn aplicar(&mut self, codigos: &str) {
        let mut numeros = codigos.split([';', ':']).map(|n| n.parse::<u32>().unwrap_or(0));
        while let Some(n) = numeros.next() {
            match n {
                0 => *self = Self::default(),
                1 => self.fuerte = true,
                2 => self.tenue = true,
                4 => self.subrayado = true,
                22 => (self.fuerte, self.tenue) = (false, false),
                24 => self.subrayado = false,
                30..=37 => self.color = Some(PALETA[n as usize - 30]),
                90..=97 => self.color = Some(PALETA[n as usize - 82]),
                39 => self.color = None,
                38 => match numeros.next() {
                    Some(5) => self.color = numeros.next().map(de_256),
                    Some(2) => {
                        let mut v = || numeros.next().unwrap_or(0).min(255);
                        self.color = Some((v() << 16) | (v() << 8) | v());
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }

    fn estilo(self) -> Option<HighlightStyle> {
        if self == Self::default() {
            return None;
        }
        // Los colores del texto del motor no pasan por el acento elegido.
        let puro = |hex: u32| -> Hsla { gpui::rgb(hex).into() };
        Some(HighlightStyle {
            color: match (self.color, self.tenue) {
                (Some(hex), _) => Some(puro(hex)),
                (None, true) => Some(puro(TENUE)),
                (None, false) => None,
            },
            font_weight: self.fuerte.then_some(FontWeight::BOLD),
            underline: self.subrayado.then(|| gpui::UnderlineStyle { thickness: gpui::px(1.), ..Default::default() }),
            ..Default::default()
        })
    }
}

pub fn renglon(linea: &Linea) -> Renglon {
    let mut texto = String::with_capacity(linea.texto.len());
    let mut colores: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let mut pinta = Pinta::default();
    let mut desde = 0;
    let mut letras = linea.texto.chars();
    let mut cerrar = |pinta: Pinta, desde: usize, hasta: usize| {
        if let (Some(estilo), true) = (pinta.estilo(), hasta > desde) {
            colores.push((desde..hasta, estilo));
        }
    };
    while let Some(c) = letras.next() {
        match c {
            '\u{1b}' => {
                if letras.next() != Some('[') {
                    continue;
                }
                let mut codigos = String::new();
                for c in letras.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&c) {
                        if c == 'm' {
                            cerrar(pinta, desde, texto.len());
                            desde = texto.len();
                            pinta.aplicar(&codigos);
                        }
                        break;
                    }
                    codigos.push(c);
                }
            }
            '\t' => texto.push_str("    "),
            c if c.is_control() => {}
            c => texto.push(c),
        }
    }
    cerrar(pinta, desde, texto.len());
    let nivel = nivel(&texto);
    Renglon { n: linea.n, origen: linea.origen, texto: texto.into(), colores, nivel }
}

/// La palabra del nivel va detrás de la hora; en otro sitio («0 errors») no cuenta.
fn nivel(texto: &str) -> Nivel {
    let cabeza = texto.split_whitespace().take(3);
    for palabra in cabeza {
        match palabra.trim_matches(['[', ']', ':']) {
            "WARN" => return Nivel::Aviso,
            "ERROR" => return Nivel::Error,
            _ => {}
        }
    }
    if texto.contains("panicked at") { Nivel::Error } else { Nivel::Normal }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linea(texto: &str) -> Renglon {
        renglon(&Linea { n: 1, origen: Origen::Motor, texto: texto.into() })
    }

    #[test]
    fn los_colores_caen_en_su_sitio_y_no_se_ven_los_codigos() {
        let r = linea("\u{1b}[2m02:20:02\u{1b}[0m \u{1b}[33m WARN\u{1b}[0m Ñandú \u{1b}[38;2;1;2;3mazul");
        assert_eq!(&*r.texto, "02:20:02  WARN Ñandú azul");
        assert_eq!(r.nivel, Nivel::Aviso);
        let trozos: Vec<&str> = r.colores.iter().map(|(z, _)| &r.texto[z.clone()]).collect();
        assert_eq!(trozos, ["02:20:02", " WARN", "azul"]);
    }

    #[test]
    fn el_nivel_no_se_confunde_con_el_texto() {
        assert_eq!(linea("02:20:02 INFO 0 errors, ERROR en una frase").nivel, Nivel::Normal);
        assert_eq!(linea("02:20:02 ERROR algo").nivel, Nivel::Error);
        assert_eq!(linea("thread 'main' panicked at x.rs:1").nivel, Nivel::Error);
        // Un código cortado no rompe nada.
        assert_eq!(&*linea("a\u{1b}[31").texto, "a");
    }
}
