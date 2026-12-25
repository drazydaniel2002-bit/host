//! Consola: lo que dice el servidor, con filtros y búsqueda, y donde se le mandan comandos.
use crate::{
    ansi::{Nivel, Renglon},
    campo::Suceso,
    estilo::*,
    panel::Panel,
    piezas::*,
};
use gpui::{
    ClickEvent, Context, Div, FollowMode, FontWeight, ListAlignment, ListState, StyledText, Window, div, list,
    prelude::*, px,
};
use majestic_host_nucleo::protocolo::Origen;
use std::collections::VecDeque;

const FILTROS: [&str; 4] = ["Todo", "Avisos y errores", "Errores", "Comandos"];

pub struct Consola {
    lista: ListState,
    filtro: usize,
    buscar: String,
    /// Las líneas que se ven, por su número desde el principio (contando las tiradas), y hasta cuál se ha mirado.
    vista: VecDeque<u64>,
    hasta: u64,
    /// Lo que se ha mandado, y por dónde se va con las flechas.
    mandados: Vec<String>,
    en: Option<usize>,
}

impl Consola {
    pub fn nueva() -> Self {
        let lista = ListState::new(0, ListAlignment::Top, px(400.));
        lista.set_follow_mode(FollowMode::Tail);
        Self {
            lista,
            filtro: 0,
            buscar: String::new(),
            vista: VecDeque::new(),
            hasta: 0,
            mandados: Vec::new(),
            en: None,
        }
    }

    /// Se mira otro servidor.
    pub fn otra(&mut self) {
        let mandados = std::mem::take(&mut self.mandados);
        let filtro = self.filtro;
        *self = Self { mandados, filtro, ..Self::nueva() };
    }

    fn rehacer(&mut self) {
        self.vista.clear();
        self.hasta = 0;
        self.lista.reset(0);
        self.lista.set_follow_mode(FollowMode::Tail);
        self.lista.scroll_to_end();
    }

    fn entra(&self, r: &Renglon) -> bool {
        let pasa = match self.filtro {
            1 => r.nivel != Nivel::Normal,
            2 => r.nivel == Nivel::Error,
            3 => r.origen == Origen::Comando,
            _ => true,
        };
        pasa && (self.buscar.is_empty() || r.texto.to_lowercase().contains(&self.buscar))
    }

    /// Mira las líneas nuevas y quita las que ya no están.
    fn poner_al_dia(&mut self, lineas: &VecDeque<Renglon>, tiradas: u64) {
        let fuera = self.vista.iter().take_while(|n| **n < tiradas).count();
        if fuera > 0 {
            self.vista.drain(..fuera);
            self.lista.splice(0..fuera, 0);
        }
        let antes = self.vista.len();
        let desde = self.hasta.saturating_sub(tiradas) as usize;
        for (i, r) in lineas.iter().enumerate().skip(desde) {
            if self.entra(r) {
                self.vista.push_back(tiradas + i as u64);
            }
        }
        self.hasta = tiradas + lineas.len() as u64;
        if self.vista.len() > antes {
            self.lista.splice(antes..antes, self.vista.len() - antes);
        }
    }
}

impl Panel {
    pub(crate) fn pagina_consola(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if let Some(vivo) = self.elegido.as_ref().and_then(|id| self.vivos.get(id)) {
            self.consola.poner_al_dia(&vivo.lineas, vivo.tiradas);
        }
        let buscar = self.campo("consola:buscar", |_| String::new(), "Buscar en la consola", window, cx);
        let mandar = self.campo("consola:mandar", |_| String::new(), "Escribe un comando y pulsa Intro", window, cx);
        let encendido = self.estado().encendido();
        let filtro = self.consola.filtro;
        let filtros = opciones("consola-filtro", FILTROS.iter().enumerate().map(|(i, n)| (*n, i == filtro)), |i, b| {
            b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                yo.consola.filtro = i;
                yo.consola.rehacer();
                cx.notify();
            }))
        });
        let barra = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .child(filtros)
            .child(caja(&buscar, None, false, window, cx))
            .child(
                con_icono(
                    if self.copiado.as_deref() == Some("consola") { "check" } else { "copiar" },
                    "Copiar todo",
                    "consola-copiar",
                    Tono::Secundario,
                    Tam::Chico,
                )
                .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| {
                    let Some(vivo) = yo.vivo() else { return };
                    let texto: Vec<&str> = yo
                        .consola
                        .vista
                        .iter()
                        .filter_map(|n| vivo.lineas.get((n - vivo.tiradas) as usize))
                        .map(|r| &*r.texto)
                        .collect();
                    let texto = texto.join("\n");
                    yo.copiar(texto, cx);
                })),
            )
            .child(con_icono("carpeta", "Registros", "consola-carpeta", Tono::Secundario, Tam::Chico).on_click(
                cx.listener(|yo, _: &ClickEvent, _, cx| {
                    if let Some(s) = yo.servidor() {
                        let logs = s.carpeta.join("logs");
                        cx.open_with_system(if logs.is_dir() { &logs } else { &s.carpeta });
                    }
                }),
            ));
        let cuerpo = if self.consola.vista.is_empty() {
            let hay = self.vivo().is_some_and(|v| !v.lineas.is_empty());
            if hay {
                vacio("buscar", "Nada que enseñar", "Ninguna línea pasa ese filtro.")
            } else {
                vacio(
                    "terminal",
                    "La consola está vacía",
                    "Aquí sale todo lo que dice el servidor cuando lo enciendas.",
                )
            }
            .size_full()
            .justify_center()
        } else {
            let filas = cx.processor(|yo: &mut Self, i: usize, _, _| {
                let r = yo.vivo().and_then(|v| {
                    let n = *yo.consola.vista.get(i)?;
                    v.lineas.get(n.checked_sub(v.tiradas)? as usize)
                });
                r.map_or_else(div, linea).into_any_element()
            });
            div().size_full().child(list(self.consola.lista.clone(), filas).size_full())
        };
        let entrada = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .px(px(14.))
            .py(px(12.))
            .border_t_1()
            .border_color(ca(0xffffff, 0.07))
            .when(!encendido, |d| d.opacity(0.5))
            .child(icono("chevron", 14., c(LILA)))
            .child(caja(&mandar, None, false, window, cx).font_family(CONSOLA).text_size(px(13.5)))
            .child(con_icono("enviar", "Mandar", "consola-mandar", Tono::Principal, Tam::Chico).on_click(cx.listener(
                |yo, _: &ClickEvent, _, cx| {
                    let texto = yo.escrito("consola:mandar", cx);
                    yo.mandar_escrito(&texto, cx);
                },
            )));
        div().flex().flex_col().flex_1().min_h_0().gap(px(14.)).px(px(32.)).py(px(20.)).child(barra).child(
            tarjeta()
                .bg(ca(0x000000, 0.4))
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(div().flex_1().min_h_0().py(px(8.)).child(cuerpo))
                .child(entrada),
        )
    }

    fn mandar_escrito(&mut self, texto: &str, cx: &mut Context<Self>) {
        let texto = texto.trim().trim_start_matches('/').to_string();
        if texto.is_empty() {
            return;
        }
        if self.estado().encendido() {
            self.consola.mandados.retain(|m| *m != texto);
            self.consola.mandados.push(texto.clone());
            self.consola.en = None;
            self.escribir("consola:mandar", "", cx);
            self.consola.lista.scroll_to_end();
        }
        self.comando(texto, cx);
    }

    pub(crate) fn campo_consola(&mut self, cual: &str, texto: &str, que: Suceso, cx: &mut Context<Self>) {
        if cual == "buscar" {
            if que == Suceso::Cambia {
                self.consola.buscar = texto.trim().to_lowercase();
                self.consola.rehacer();
            }
            return;
        }
        let n = self.consola.mandados.len();
        match que {
            Suceso::Entra => self.mandar_escrito(texto, cx),
            Suceso::Arriba if n > 0 => {
                let i = self.consola.en.map_or(n - 1, |i| i.saturating_sub(1));
                self.consola.en = Some(i);
                let comando = self.consola.mandados[i].clone();
                self.escribir("consola:mandar", &comando, cx);
            }
            Suceso::Abajo => {
                let i = self.consola.en.map(|i| i + 1).filter(|i| *i < n);
                self.consola.en = i;
                let comando = i.map(|i| self.consola.mandados[i].clone()).unwrap_or_default();
                self.escribir("consola:mandar", &comando, cx);
            }
            _ => {}
        }
    }
}

fn linea(r: &Renglon) -> Div {
    let base = div()
        .w_full()
        .px(px(16.))
        .py(px(1.5))
        .font_family(CONSOLA)
        .text_size(px(13.))
        .line_height(px(19.))
        .font_weight(FontWeight::NORMAL);
    let texto = StyledText::new(r.texto.clone()).with_highlights(r.colores.iter().cloned());
    match (r.origen, r.nivel) {
        (Origen::Comando, _) => base.text_color(c(LILA)).child(format!("> {}", r.texto)),
        (Origen::Host, _) => base.text_color(c(LILA)).child(texto),
        (_, Nivel::Error) => base.bg(ca(ROJO, 0.09)).text_color(c(ROJO_TEXTO)).child(texto),
        (_, Nivel::Aviso) => base.text_color(c(0xffd9b0)).child(texto),
        _ => base.text_color(c(TINTA)).child(texto),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ansi::renglon;
    use majestic_host_nucleo::protocolo::Linea;

    #[test]
    fn el_filtro_sigue_en_su_sitio_cuando_se_tiran_lineas_viejas() {
        let linea = |n: u64, texto: &str| renglon(&Linea { n, origen: Origen::Motor, texto: texto.into() });
        let mut lineas: VecDeque<Renglon> = [linea(1, "x INFO a"), linea(2, "x ERROR b"), linea(3, "x WARN c")].into();
        let mut consola = Consola::nueva();
        consola.filtro = 1;
        consola.poner_al_dia(&lineas, 0);
        assert_eq!(consola.vista, [1, 2]);
        // Se tiran las dos primeras y llega otra.
        lineas.drain(..2);
        lineas.push_back(linea(4, "x ERROR d"));
        consola.poner_al_dia(&lineas, 2);
        assert_eq!(consola.vista, [2, 3]);
        assert_eq!(consola.lista.item_count(), 2);
        consola.buscar = "d".into();
        consola.rehacer();
        consola.poner_al_dia(&lineas, 2);
        assert_eq!(consola.vista, [3]);
    }
}
