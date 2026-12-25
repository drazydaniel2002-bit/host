//! Lo que el panel trae dentro: los iconos de línea y las letras de Majestic Launcher (Chakra Petch, Outfit y Geist Mono,
//! con licencia SIL OFL 1.1: `assets/fuentes/OFL-*.txt`).
use gpui::{AssetSource, SharedString};
use std::borrow::Cow;

macro_rules! archivos {
    ($($ruta:literal),* $(,)?) => {
        /// Rutas y bytes de cada archivo.
        pub static ARCHIVOS: &[(&str, &[u8])] =
            &[$((concat!("majestic-host/", $ruta), include_bytes!(concat!("../assets/", $ruta)))),*];
    };
}

archivos![
    "img/fondo-salon.webp",
    "img/logo-m.png",
    "img/marca-texto.png",
    "iconos/archivo.svg",
    "iconos/abajo.svg",
    "iconos/actualizar.svg",
    "iconos/apagar.svg",
    "iconos/barras.svg",
    "iconos/buscar.svg",
    "iconos/calendario.svg",
    "iconos/camiseta.svg",
    "iconos/campana.svg",
    "iconos/carpeta-abierta.svg",
    "iconos/carpeta.svg",
    "iconos/casa.svg",
    "iconos/cerrar.svg",
    "iconos/chat.svg",
    "iconos/check.svg",
    "iconos/chevron.svg",
    "iconos/chip.svg",
    "iconos/circulo.svg",
    "iconos/copiar.svg",
    "iconos/cuadrado.svg",
    "iconos/cubo.svg",
    "iconos/descargar.svg",
    "iconos/disco.svg",
    "iconos/engranaje.svg",
    "iconos/enlace.svg",
    "iconos/enviar.svg",
    "iconos/escudo.svg",
    "iconos/estrella.svg",
    "iconos/externo.svg",
    "iconos/filtro.svg",
    "iconos/flecha.svg",
    "iconos/girar.svg",
    "iconos/globo.svg",
    "iconos/info.svg",
    "iconos/jugar.svg",
    "iconos/lapiz.svg",
    "iconos/mas.svg",
    "iconos/maximizar.svg",
    "iconos/memoria.svg",
    "iconos/menos.svg",
    "iconos/minimizar.svg",
    "iconos/mira.svg",
    "iconos/ojo.svg",
    "iconos/papelera.svg",
    "iconos/paquete.svg",
    "iconos/pausa.svg",
    "iconos/pieza.svg",
    "iconos/rayo.svg",
    "iconos/recargar.svg",
    "iconos/reloj.svg",
    "iconos/servidor.svg",
    "iconos/sin-red.svg",
    "iconos/subir.svg",
    "iconos/terminal.svg",
    "iconos/usuario.svg",
    "iconos/volver.svg",
];

/// Las letras, para `cx.text_system().add_fonts`.
pub static FUENTES: &[&[u8]] = &[
    include_bytes!("../assets/fuentes/GeistMono-Regular.ttf"),
    include_bytes!("../assets/fuentes/chakra-500.ttf"),
    include_bytes!("../assets/fuentes/chakra-600.ttf"),
    include_bytes!("../assets/fuentes/chakra-700.ttf"),
    include_bytes!("../assets/fuentes/outfit-400.ttf"),
    include_bytes!("../assets/fuentes/outfit-500.ttf"),
    include_bytes!("../assets/fuentes/outfit-600.ttf"),
    include_bytes!("../assets/fuentes/outfit-700.ttf"),
    include_bytes!("../assets/fuentes/outfit-800.ttf"),
];

/// Un archivo de los de dentro. Majestic Launcher se lo pide para las rutas que empiezan por `majestic-host/`.
pub fn cargar(ruta: &str) -> Option<&'static [u8]> {
    ARCHIVOS.iter().find(|(r, _)| *r == ruta).map(|(_, bytes)| *bytes)
}

/// Los recursos cuando el panel es la aplicación.
pub struct Recursos;

impl AssetSource for Recursos {
    fn load(&self, ruta: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(cargar(ruta).map(Cow::Borrowed))
    }

    fn list(&self, ruta: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(ARCHIVOS.iter().filter(|(r, _)| r.starts_with(ruta)).map(|(r, _)| (*r).into()).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    fn codigo(en: &Path, salida: &mut String) {
        for entrada in fs::read_dir(en).unwrap().flatten() {
            let ruta = entrada.path();
            if ruta.is_dir() {
                codigo(&ruta, salida);
            } else {
                salida.push_str(&fs::read_to_string(ruta).unwrap());
            }
        }
    }

    /// Cada icono que nombra una pantalla tiene que venir dentro: si no, GPUI dibuja un hueco sin decir nada.
    #[test]
    fn cada_icono_que_se_usa_esta_dentro() {
        let mut todo = String::new();
        codigo(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")), &mut todo);
        let mut vistos = 0;
        for (llamada, carpeta, final_) in
            [("icono(\"", "iconos", ".svg"), ("con_icono(\"", "iconos", ".svg"), ("imagen(\"", "img", "")]
        {
            for trozo in todo.split(llamada).skip(1) {
                let nombre = trozo.split('"').next().unwrap();
                if nombre.contains('\\') || nombre.contains(',') {
                    continue;
                }
                let ruta = format!("majestic-host/{carpeta}/{nombre}{final_}");
                assert!(cargar(&ruta).is_some(), "falta {ruta}");
                vistos += 1;
            }
        }
        assert!(vistos > 20, "solo se han mirado {vistos}");
    }
}
