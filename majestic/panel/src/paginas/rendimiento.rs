//! Rendimiento: cuánto PC se lleva el servidor.
use super::nuevo::{eleccion, en_trozos, este_equipo, razones};
use crate::{
    estilo::*,
    panel::{Editor, Panel},
    piezas::*,
};
use gpui::{ClickEvent, Context, Div, FontWeight, Window, div, prelude::*, px};
use majestic_host_nucleo::{
    ajustes::{Modo, Prioridad, Rendimiento, Variante},
    configuracion::Valor,
    equipo,
};

pub const MODOS: [(Modo, &str, &str, &str); 3] = [
    (Modo::Dedicado, "chip", "Todo para el servidor", "Usa todos los núcleos. Para un PC que solo aloja."),
    (Modo::Compartido, "usuario", "Compartido con el juego", "Deja la mitad del PC libre para que juegues en él."),
    (Modo::Ligero, "rayo", "De fondo", "Lo mínimo. Para un PC flojo o para pocos amigos."),
];

/// Las tarjetas de los tres modos; `cada` pone lo que pasa al pulsar.
pub fn modos(elegido: Modo, mut cada: impl FnMut(Modo, gpui::Stateful<Div>) -> gpui::Stateful<Div>) -> Div {
    let mut d = div().flex().gap(px(12.));
    for (i, (modo, dibujo, nombre, ayuda)) in MODOS.into_iter().enumerate() {
        let on = modo == elegido;
        d = d.child(cada(
            modo,
            eleccion(("modo", i), on)
                .child(icono(dibujo, 20., c(if on { VIOLETA } else { SUAVE })))
                .child(texto(15., FontWeight::SEMIBOLD, c(TINTA)).child(nombre))
                .child(texto(13., FontWeight::NORMAL, c(SUAVE)).line_height(px(18.)).child(ayuda)),
        ));
    }
    d
}

impl Panel {
    /// Cambia algo del rendimiento de este servidor.
    fn rendir(&mut self, cambio: impl FnOnce(&mut Rendimiento), cx: &mut Context<Self>) {
        self.ajustar(|a| cambio(&mut a.rendimiento), cx);
    }

    /// Un número de hilos: 0 es «los del modo».
    fn hilos(
        &self,
        id: &'static str,
        puesto: u16,
        del_modo: u16,
        pone: fn(&mut Rendimiento, u16),
        cx: &mut Context<Self>,
    ) -> Div {
        let todos = self.equipo.hilos.max(1);
        let boton_de = |dibujo: &'static str, a: u16, dice: &'static str, cx: &mut Context<Self>| {
            solo_icono(dibujo, gpui::ElementId::Name(format!("{id}-{dibujo}").into()), dice)
                .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.rendir(|r| pone(r, a), cx)))
        };
        let ahora = if puesto == 0 { del_modo } else { puesto };
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(boton_de("menos", ahora.saturating_sub(1).max(1), "Uno menos", cx))
            .child(texto(14.5, FontWeight::SEMIBOLD, c(TINTA)).min_w(px(120.)).text_center().child(if puesto == 0 {
                format!("{del_modo} (automático)")
            } else {
                puesto.to_string()
            }))
            .child(boton_de("mas", (ahora + 1).min(todos), "Uno más", cx))
            .when(puesto != 0, |d| d.child(boton_de("girar", 0, "Automático", cx)))
    }

    pub(crate) fn pagina_rendimiento(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(ajustes) = self.ajustes() else { return div() };
        let r = ajustes.rendimiento.clone();
        let reparto = equipo::reparto(&r, &self.equipo);
        let automatico = |hilos: u16, terreno: u16| {
            equipo::reparto(&Rendimiento { hilos, hilos_terreno: terreno, ..r.clone() }, &self.equipo)
        };
        let vivo = self.estado().vivo();
        let modo = modos(r.modo, |m, t| {
            t.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.rendir(|r| r.modo = m, cx)))
        });
        let prioridades = [
            (Prioridad::Automatica, "La del modo"),
            (Prioridad::Baja, "Baja"),
            (Prioridad::Normal, "Normal"),
            (Prioridad::Superior, "Superior"),
            (Prioridad::Alta, "Alta"),
        ];
        let prioridad = opciones("prioridad", prioridades.iter().map(|(p, n)| (*n, *p == r.prioridad)), |i, b| {
            b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.rendir(|r| r.prioridad = prioridades[i].0, cx)))
        });
        let variantes =
            [(Variante::Automatica, "La mejor"), (Variante::Avx2, "AVX2"), (Variante::Compatible, "Compatible")];
        let variante = opciones("variante", variantes.iter().map(|(v, n)| (*n, *v == r.variante)), |i, b| {
            b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.rendir(|r| r.variante = variantes[i].0, cx)))
        });
        // Los hilos del PC, para dejarle solo unos.
        let mut nucleos = div().flex().flex_wrap().gap(px(5.)).pt(px(4.)).pb(px(12.));
        for h in 0..self.equipo.hilos {
            let on = r.fijar_a.is_empty() || r.fijar_a.contains(&h);
            nucleos = nucleos.child(
                div()
                    .id(("hilo", h as usize))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(34.))
                    .rounded(px(3.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(ca(VIOLETA, 0.2)).border_1().border_color(ca(VIOLETA, 0.55)))
                    .when(!on, |d| d.bg(ca(0xffffff, 0.04)).border_1().border_color(ca(0xffffff, 0.08)))
                    .child(texto(13., FontWeight::SEMIBOLD, c(if on { TINTA } else { TENUE })).child(h.to_string()))
                    .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                        let todos = yo.equipo.hilos;
                        yo.rendir(
                            |r| {
                                let mut puestos: Vec<u16> =
                                    if r.fijar_a.is_empty() { (0..todos).collect() } else { r.fijar_a.clone() };
                                if let Some(i) = puestos.iter().position(|x| *x == h) {
                                    puestos.remove(i);
                                } else {
                                    puestos.push(h);
                                    puestos.sort_unstable();
                                }
                                // Ninguno o todos es lo mismo: en cualquiera.
                                r.fijar_a = if puestos.len() == todos as usize { Vec::new() } else { puestos };
                            },
                            cx,
                        );
                    })),
            );
        }
        let distancias = equipo::distancias(r.modo, &self.equipo);
        let ahora = |clave: &str| self.config().and_then(|c| c.valor(clave)).map(|v| v.texto()).unwrap_or_default();
        let (vista, simulacion) =
            (ahora("networking.java.view_distance"), ahora("networking.java.simulation_distance"));
        let puestas = vista == distancias.vista.to_string() && simulacion == distancias.simulacion.to_string();
        let poner = con_icono("check", "Usar las recomendadas", "distancias", Tono::Secundario, Tam::Chico);
        let distancia = fila(
            "Distancias",
            format!(
                "Ahora: cada jugador ve a {vista} chunks y se mueven los {simulacion} de alrededor. Para este PC y este modo: \
                 {} y {}.",
                distancias.vista, distancias.simulacion
            ),
            if puestas {
                boton("distancias-puestas", Tono::Estado, Tam::Chico).child("Son las recomendadas")
            } else {
                poner.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.poner_distancias(distancias, cx)))
            },
        );
        let juegas = r.modo != Modo::Dedicado;
        let recomienda = equipo::recomendar(&self.equipo, juegas);
        let compresion = ahora("networking.java.compression.level");
        let puesto = r
            == Rendimiento { modo: recomienda.modo, sin_suspender: r.sin_suspender, ..Rendimiento::default() }
            && vista == recomienda.distancias.vista.to_string()
            && simulacion == recomienda.distancias.simulacion.to_string()
            && (compresion.is_empty() || compresion == recomienda.compresion.to_string());
        let recomendada = bloque("Recomendado para este PC", &este_equipo(&self.equipo))
            .child(en_trozos(&recomienda))
            .child(div().pt(px(14.)).pb(px(16.)).child(razones(&recomienda)))
            .child(div().flex().items_center().gap(px(12.)).child(if puesto {
                boton("recomendada-puesta", Tono::Estado, Tam::Chico).child("Ya lo tienes así")
            } else {
                con_icono("estrella", "Ponerlo así", "recomendada", Tono::Principal, Tam::Chico)
                    .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.poner_recomendado(juegas, cx)))
            }));
        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .children(vivo.then(|| aviso("info", AMBAR, "Lo que cambies aquí se nota al reiniciar el servidor.")))
            .child(recomendada)
            .child(
                bloque("Para qué es este PC", "")
                    .child(modo)
                    .child(
                        texto(14., FontWeight::NORMAL, c(SUAVE)).line_height(px(21.)).pt(px(16.)).child(format!(
                            "Con esto, el servidor usa {} de los {} hilos del procesador ({} de ellos para crear terreno), \
                             con prioridad {} y el motor {}.",
                            reparto.hilos,
                            self.equipo.hilos,
                            reparto.hilos_terreno,
                            match reparto.prioridad {
                                Prioridad::Baja => "baja",
                                Prioridad::Superior => "superior",
                                Prioridad::Alta => "alta",
                                _ => "normal",
                            },
                            if reparto.avx2 { "para procesadores con AVX2" } else { "compatible" },
                        )),
                    )
                    .child(div().pt(px(14.)).child(distancia)),
            )
            .child(
                bloque("A mano", "Encima de lo que pone el modo.")
                    .child(fila(
                        "Hilos del servidor",
                        "Los que puede usar a la vez para el juego, la red y el terreno.",
                        self.hilos("hilos", r.hilos, automatico(0, r.hilos_terreno).hilos, |r, n| r.hilos = n, cx),
                    ))
                    .child(fila(
                        "Hilos para crear terreno",
                        "Más hilos: el mundo nuevo aparece antes. Menos: molesta menos al resto.",
                        self.hilos(
                            "terreno",
                            r.hilos_terreno,
                            automatico(r.hilos, 0).hilos_terreno,
                            |r, n| r.hilos_terreno = n,
                            cx,
                        ),
                    ))
                    .child(fila("Prioridad en Windows", "Quién pasa delante cuando el procesador va lleno.", prioridad))
                    .child(fila(
                        "Motor",
                        if self.equipo.avx2 {
                            "Tu procesador entiende AVX2: la versión para él es la más rápida."
                        } else {
                            "Tu procesador no entiende AVX2: se usa la compatible."
                        },
                        variante,
                    ))
                    .child(fila(
                        "Que el PC no se suspenda",
                        "Con el servidor encendido, el PC no se duerme solo. La pantalla sí se puede apagar.",
                        interruptor("sin-suspender", r.sin_suspender).on_click(cx.listener(
                            |yo, _: &ClickEvent, _, cx| yo.rendir(|r| r.sin_suspender = !r.sin_suspender, cx),
                        )),
                    )),
            )
            .child(
                bloque(
                    "En qué hilos del procesador puede correr",
                    "Todos encendidos: el sistema elige, que casi siempre es lo mejor. Apaga algunos para reservarlos a otra cosa.",
                )
                .child(nucleos),
            )
    }

    /// Todo lo de esta página como se recomienda: el modo sin nada a mano, las distancias y la compresión.
    fn poner_recomendado(&mut self, juegas: bool, cx: &mut Context<Self>) {
        let r = equipo::recomendar(&self.equipo, juegas);
        self.rendir(
            |de| *de = Rendimiento { modo: r.modo, sin_suspender: de.sin_suspender, ..Rendimiento::default() },
            cx,
        );
        let clave = "networking.java.compression.level";
        if let Some(Editor { config: Ok(config), cambios, .. }) = &mut self.editor
            && config.poner(clave, Valor::Entero(r.compresion.into())).is_ok()
        {
            cambios.insert(format!("cfg:{clave}"));
        }
        self.escribir(&format!("cfg:{clave}"), &r.compresion.to_string(), cx);
        self.poner_distancias(r.distancias, cx);
    }

    fn poner_distancias(&mut self, d: equipo::Distancias, cx: &mut Context<Self>) {
        for (clave, v) in [
            ("networking.java.view_distance", d.vista),
            ("networking.java.simulation_distance", d.simulacion),
            ("networking.bedrock.view_distance", d.vista),
            ("networking.bedrock.simulation_distance", d.simulacion),
        ] {
            let Some(editor) = &mut self.editor else { return };
            let Ok(config) = &mut editor.config else { return };
            if config.poner(clave, Valor::Entero(v.into())).is_ok() {
                editor.cambios.insert(format!("cfg:{clave}"));
            }
            self.escribir(&format!("cfg:{clave}"), &v.to_string(), cx);
        }
        self.guardar_config(cx);
    }
}
