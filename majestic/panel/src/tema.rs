//! Los colores de lo que se pulsa, los mismos de Majestic Launcher: dentro de él, el panel usa el acento que haya elegido
//! el jugador ([`usar`]). El código nombra los colores por lo que son (`estilo::VIOLETA`, `estilo::PANEL`…) y aquí los del
//! acento se cambian por los que se usan: `estilo::c` y `estilo::ca` pasan siempre por [`color`].
use super::estilo::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// El color de los botones y de lo que está encendido. Lo demás es siempre el mismo negro morado:
/// violeta sobre violeta no destacaba, así que lo que se pulsa va en otro color.
pub struct Acento {
    pub id: &'static str,
    /// El de las líneas y los iconos, el de los botones principales, el hondo (para degradados) y
    /// el claro (letra sobre oscuro).
    pub acento: u32,
    pub boton: u32,
    pub hondo: u32,
    pub claro: u32,
    /// La letra encima de un botón principal.
    pub sobre: u32,
}

pub const ACENTOS: [Acento; 4] = [
    Acento { id: "oro", acento: 0xffcb52, boton: 0xffbf2f, hondo: 0xd98a00, claro: 0xffd98a, sobre: 0x1d1200 },
    Acento { id: "ender", acento: 0x3cf0ae, boton: 0x22e39c, hondo: 0x009a70, claro: 0xa0f5d3, sobre: 0x00190f },
    Acento { id: "cian", acento: 0x5cdcff, boton: 0x38d3ff, hondo: 0x0a7cff, claro: 0xa8ebff, sobre: 0x001720 },
    Acento { id: "blanco", acento: 0xf3eeff, boton: 0xf3eeff, hondo: 0xb3a6d6, claro: 0xffffff, sobre: 0x150a26 },
];

static ACENTO: AtomicUsize = AtomicUsize::new(0);

pub fn acento() -> &'static Acento {
    &ACENTOS[ACENTO.load(Ordering::Relaxed).min(ACENTOS.len() - 1)]
}

/// Usa el acento con ese nombre; si no lo conoce, lo deja como está.
pub fn usar(id: &str) {
    if let Some(i) = ACENTOS.iter().position(|a| a.id == id) {
        ACENTO.store(i, Ordering::Relaxed);
    }
}

/// Uno de los colores de `estilo`, con el acento de ahora; cualquier otro, tal cual.
pub fn color(hex: u32) -> u32 {
    let a = acento();
    match hex {
        VIOLETA => a.acento,
        VIOLETA_VIVO => a.boton,
        INDIGO => a.hondo,
        LILA => a.claro,
        SOBRE => a.sobre,
        otro => otro,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luz(hex: u32) -> f32 {
        let l = |v: u32| {
            let v = (v & 255) as f32 / 255.;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * l(hex >> 16) + 0.7152 * l(hex >> 8) + 0.0722 * l(hex)
    }

    fn contraste(a: u32, b: u32) -> f32 {
        let (a, b) = (luz(a), luz(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Toda la letra se lee: 4,5 a 1 sobre el panel, sobre el fondo y encima de los botones.
    #[test]
    fn every_accent_reads_on_panels_and_buttons() {
        for letra in [TINTA, SUAVE, TENUE] {
            for detras in [PANEL, FONDO] {
                assert!(contraste(letra, detras) >= 4.5, "{letra:x}");
            }
        }
        for a in &ACENTOS {
            for detras in [PANEL, FONDO] {
                // Un botón tiene que saltar a la vista, no solo leerse.
                assert!(contraste(a.boton, detras) >= 7., "{}: botón", a.id);
                assert!(contraste(a.claro, detras) >= 7., "{}: claro", a.id);
            }
            let k = contraste(a.sobre, a.boton);
            assert!(k >= 7., "{}: letra del botón {k:.2}", a.id);
        }
    }
}
