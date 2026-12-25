//! Consola: lo que dice el servidor, con filtros y búsqueda, y donde se le mandan comandos.
use crate::{
    ansi::{Nivel, Renglon},
    campo::Suceso,
    estilo::*,
    grafica::{Grafica, grafica},
    panel::Panel,
    piezas::*,
};
use gpui::{
    ClickEvent, Context, Div, FollowMode, FontWeight, ListAlignment, ListState, Stateful, StyledText, Window, div,
    list, prelude::*, px,
};
use majestic_host_nucleo::protocolo::{Estado, Medida, Orden, Origen};
use std::{
    collections::VecDeque,
    time::{SystemTime, UNIX_EPOCH},
};

const FILTROS: [&str; 4] = ["Todo", "Avisos y errores", "Errores", "Comandos"];
/// Lo que se manda a menudo, a un clic.
const RAPIDOS: [(&str, &str, &str); 6] = [
    ("disco", "Guardar", "save-all"),
    ("usuario", "Quién está", "list"),
    ("reloj", "De día", "time set day"),
    ("circulo", "Despejar", "weather clear"),
    ("escudo", "Lista blanca", "whitelist on"),
    ("rayo", "Cómo va", "tps"),
];
/// Los minutos que enseñan las gráficas de al lado, en segundos.
const CABEN: usize = 120;
const PROPUESTAS: usize = 8;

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
    /// Con qué se puede seguir lo escrito: desde qué byte, las opciones y por cuál va el tabulador.
    seguir: (usize, Vec<String>, Option<usize>),
    /// La última pregunta hecha al motor: lo que conteste a otra anterior ya no vale.
    pregunta: u32,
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
            seguir: Default::default(),
            pregunta: 0,
        }
    }

    /// Lo que contesta el motor a [`Orden::Completar`].
    pub fn propuestas(&mut self, n: u32, desde: usize, opciones: &[String]) {
        if n == self.pregunta {
            self.seguir = (desde, opciones.to_vec(), None);
        }
    }

    /// Se mira otro servidor.
    pub fn otra(&mut self) {
        let mandados = std::mem::take(&mut self.mandados);
        let (filtro, pregunta) = (self.filtro, self.pregunta + 1);
        *self = Self { mandados, filtro, pregunta, ..Self::nueva() };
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
        let mandar = self.campo(
            "consola:mandar",
            |_| String::new(),
            "Escribe un comando: Tab lo completa, Intro lo manda",
            window,
            cx,
        );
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
        let propuestas = self.dibujar_propuestas(encendido, cx);
        let lado = self.lado_de_consola(cx);
        div().flex().flex_col().flex_1().min_h_0().gap(px(14.)).px(px(32.)).py(px(20.)).child(barra).child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .gap(px(14.))
                .child(
                    tarjeta()
                        .bg(ca(0x000000, 0.4))
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .child(div().flex_1().min_h_0().py(px(8.)).child(cuerpo))
                        .children(propuestas)
                        .child(entrada),
                )
                .child(lado),
        )
    }

    /// Encima de donde se escribe: con qué se puede seguir el comando.
    fn dibujar_propuestas(&self, encendido: bool, cx: &mut Context<Self>) -> Option<Div> {
        let (_, opciones, cual) = &self.consola.seguir;
        let escrito = self.escrito("consola:mandar", cx);
        if !encendido || escrito.is_empty() || opciones.is_empty() {
            return None;
        }
        // La ventana de opciones sigue a la elegida.
        let desde = cual.map_or(0, |i| i / PROPUESTAS * PROPUESTAS);
        let quedan = opciones.len().saturating_sub(desde + PROPUESTAS);
        let una = |(i, o): (usize, &String)| {
            let on = *cual == Some(i);
            texto(13., FontWeight::MEDIUM, c(if on { SOBRE } else { LILA }))
                .id(("propuesta", i))
                .font_family(CONSOLA)
                .px(px(9.))
                .py(px(4.))
                .rounded(px(3.))
                .bg(if on { c(VIOLETA) } else { ca(VIOLETA, 0.13) })
                .cursor_pointer()
                .hover(|s| s.bg(ca(VIOLETA, 0.35)))
                .whitespace_nowrap()
                .child(o.clone())
                .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.completar(i, cx)))
        };
        Some(
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .px(px(14.))
                .pt(px(10.))
                .children(opciones.iter().enumerate().skip(desde).take(PROPUESTAS).map(una))
                .children(
                    (quedan > 0).then(|| texto(12.5, FontWeight::NORMAL, c(TENUE)).child(format!("y {quedan} más"))),
                ),
        )
    }

    /// Al lado de la consola: cómo va el servidor y lo que se manda a menudo.
    fn lado_de_consola(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let estado = self.estado();
        let m = self.vivo().and_then(|v| v.ultima().copied());
        let saca = |yo: &Self, f: fn(&Medida) -> f32| -> Vec<f32> {
            let Some(v) = yo.vivo().filter(|_| estado.encendido()) else { return Vec::new() };
            v.medidas.iter().skip(v.medidas.len().saturating_sub(CABEN)).map(f).collect()
        };
        let ahora = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let maximo = self.config().and_then(|c| c.valor("networking.java.max_players")).map(|v| v.texto());
        let (dice, color) = super::estado_en_claro(&estado);
        let tiempo = match estado {
            Estado::Encendido { desde } => duracion(ahora.saturating_sub(desde)),
            _ => String::new(),
        };
        let raya = "—".to_string();
        let valor = |f: &dyn Fn(&Medida) -> String| m.as_ref().map_or_else(|| raya.clone(), f);
        let dato = |nombre: &'static str, valor: String, detalle: String| {
            plano()
                .flex()
                .flex_col()
                .gap(px(2.))
                .px(px(14.))
                .py(px(10.))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_baseline()
                        .child(texto(12.5, FontWeight::MEDIUM, c(SUAVE)).child(nombre))
                        .child(texto(12., FontWeight::NORMAL, c(TENUE)).whitespace_nowrap().child(detalle)),
                )
                .child(titular(19., c(TINTA)).line_height(px(24.)).whitespace_nowrap().child(valor))
        };
        let (cpu, memoria) = (saca(self, |m| m.cpu), saca(self, |m| (m.memoria >> 20) as f32));
        let mspt = saca(self, |m| m.mspt);
        let dibujo = |id: &'static str, valores, tope_minimo, escribir, raton| {
            grafica(id, Grafica { valores, caben: CABEN, tope_minimo, referencia: None, escribir }, raton, 44.)
                .mt(px(4.))
        };
        let g_cpu = dibujo("lado-cpu", cpu, 25., |v| format!("{} %", numero(v, 0)), self.raton("lado-cpu"));
        let g_memoria = dibujo("lado-mem", memoria, 200., |v| tamano((v as u64) << 20), self.raton("lado-mem"));
        let g_mspt = dibujo("lado-mspt", mspt, 10., |v| format!("{} ms", numero(v, 1)), self.raton("lado-mspt"));
        let mut rapidos = div().flex().flex_wrap().gap(px(8.));
        for (i, (dibujo, nombre, comando)) in RAPIDOS.into_iter().enumerate() {
            let b = con_icono(dibujo, nombre, ("rapido", i), Tono::Secundario, Tam::Chico);
            rapidos = rapidos.child(if estado.encendido() {
                b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.comando(comando, cx)))
            } else {
                apagado(b)
            });
        }
        div()
            .id("consola-lado")
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(10.))
            .w(px(252.))
            .overflow_y_scroll()
            .child(
                plano()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(14.))
                    .py(px(12.))
                    .child(punto(color))
                    .child(texto(14., FontWeight::SEMIBOLD, c(TINTA)).flex_1().min_w_0().truncate().child(dice))
                    .child(texto(13., FontWeight::NORMAL, c(SUAVE)).whitespace_nowrap().child(tiempo)),
            )
            .child(
                dato(
                    "Procesador",
                    valor(&|m| format!("{} %", numero(m.cpu, 0))),
                    format!("de {} hilos", self.equipo.hilos),
                )
                .child(g_cpu),
            )
            .child(
                dato("Memoria", valor(&|m| tamano(m.memoria)), format!("de {}", tamano(self.equipo.memoria)))
                    .child(g_memoria),
            )
            .child(
                dato(
                    "Tiempo por tick",
                    valor(&|m| format!("{} ms", numero(m.mspt, 1))),
                    m.as_ref().map(|m| format!("{} TPS", numero(m.tps, 1))).unwrap_or_default(),
                )
                .child(g_mspt),
            )
            .child(dato(
                "Jugadores",
                valor(&|m| m.jugadores.to_string()),
                maximo.map(|n| format!("de {n}")).unwrap_or_default(),
            ))
            .child(dato(
                "Mundo",
                valor(&|m| format!("{} chunks", m.chunks)),
                m.as_ref().map(|m| format!("{} entidades", m.entidades)).unwrap_or_default(),
            ))
            .child(rapidos)
    }

    /// Le pregunta al motor cómo puede seguir lo escrito.
    fn preguntar_como_sigue(&mut self, texto: &str) {
        self.consola.pregunta += 1;
        self.consola.seguir = Default::default();
        if !texto.is_empty() && self.estado().encendido() {
            self.mandar(Orden::Completar { n: self.consola.pregunta, texto: texto.to_string() });
        }
    }

    /// Cambia el final de lo escrito por esa propuesta. Las demás se quedan, para ir pasando con el tabulador.
    fn completar(&mut self, cual: usize, cx: &mut Context<Self>) {
        let (desde, opciones, elegida) = &mut self.consola.seguir;
        let Some(opcion) = opciones.get(cual).cloned() else { return };
        *elegida = Some(cual);
        let desde = *desde;
        let escrito = self.escrito("consola:mandar", cx);
        let Some(principio) = escrito.get(..desde.min(escrito.len())) else { return };
        let nuevo = format!("{principio}{opcion}");
        self.escribir("consola:mandar", &nuevo, cx);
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
            self.consola.seguir = Default::default();
            self.consola.pregunta += 1;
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
            Suceso::Cambia => self.preguntar_como_sigue(texto),
            Suceso::Tab => match (&self.consola.seguir.1, self.consola.seguir.2) {
                // Con una ya puesta y sola no hay más que decir: se pregunta por lo que viene detrás.
                (todas, Some(_)) if todas.len() == 1 => {
                    let texto = format!("{texto} ");
                    self.escribir("consola:mandar", &texto, cx);
                    self.preguntar_como_sigue(&texto);
                }
                (todas, _) if todas.is_empty() => self.preguntar_como_sigue(texto),
                (todas, elegida) => {
                    let siguiente = elegida.map_or(0, |i| (i + 1) % todas.len());
                    self.completar(siguiente, cx);
                }
            },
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
