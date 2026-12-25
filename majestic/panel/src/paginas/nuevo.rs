//! Crear un servidor: para quién es, cuánto PC se lleva y cómo es el mundo. Lo demás está luego en Configuración.
use super::rendimiento::MODOS;
use crate::{
    campo::Suceso,
    estilo::*,
    panel::{Pagina, Panel, Pregunta},
    piezas::*,
};
use gpui::{ClickEvent, Context, Div, FontWeight, SharedString, Stateful, Window, div, prelude::*, px, relative};
use majestic_host_nucleo::{
    ajustes::{Modo, Prioridad, Rendimiento},
    equipo::{self, Distancias, Equipo, Recomendacion},
    servidores,
};

const MODOS_DE_JUEGO: [(&str, &str); 3] =
    [("Survival", "Supervivencia"), ("Creative", "Creativo"), ("Adventure", "Aventura")];
const DIFICULTADES: [(&str, &str); 4] =
    [("Peaceful", "Pacífico"), ("Easy", "Fácil"), ("Normal", "Normal"), ("Hard", "Difícil")];

/// Cuánto PC se lleva.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reglaje {
    /// Lo que se recomienda para este PC.
    EstePc,
    Modo(Modo),
    AMano,
}

/// Lo que se toca con «A mano».
#[derive(Clone, Copy)]
struct Mano {
    hilos: u16,
    terreno: u16,
    prioridad: Prioridad,
    distancias: Distancias,
    compresion: u8,
}

pub struct Nuevo {
    modo: usize,
    dificultad: usize,
    cuentas: bool,
    bedrock: bool,
    router: bool,
    reglaje: Reglaje,
    /// Minecraft va a correr en este mismo PC.
    juegas: bool,
    mano: Mano,
}

impl Mano {
    fn de(r: &Recomendacion) -> Self {
        Self {
            hilos: r.reparto.hilos,
            terreno: r.reparto.hilos_terreno,
            prioridad: r.reparto.prioridad,
            distancias: r.distancias,
            compresion: r.compresion,
        }
    }
}

/// El interruptor de Bedrock. Java está siempre; esto se suma si se quiere.
pub fn con_bedrock(id: &'static str, on: bool, pulsar: impl FnOnce(Stateful<Div>) -> Stateful<Div>) -> Div {
    plano()
        .flex()
        .items_center()
        .gap(px(16.))
        .p(px(16.))
        .child(icono("globo", 20., c(if on { VIOLETA } else { SUAVE })))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(texto(15., FontWeight::SEMIBOLD, c(TINTA)).child("Que entren también desde Bedrock"))
                .child(texto(13., FontWeight::NORMAL, c(SUAVE)).line_height(px(18.)).child(if on {
                    "Móviles y Bedrock de Windows, en el mismo mundo que los de Java. Lo hace el motor, sin Geyser."
                } else {
                    "Ahora solo entran con Minecraft Java. Apagado no gasta nada."
                })),
        )
        .child(pulsar(interruptor(id, on)))
}

/// Una tarjeta que se elige, junto a otras de su mismo ancho.
pub fn eleccion(id: impl Into<gpui::ElementId>, on: bool) -> Stateful<Div> {
    if on { tarjeta_elegida() } else { plano() }
        .id(id)
        .flex()
        .flex_col()
        .flex_basis(relative(0.))
        .flex_grow(1.)
        .min_w_0()
        .gap(px(7.))
        .p(px(16.))
        .cursor_pointer()
        .when(!on, |d| d.hover(|s| s.bg(ca(0xffffff, 0.06))))
}

/// El PC en una línea: «AMD Ryzen 7 5800X · 8 núcleos y 16 hilos · 16 GB · SSD».
pub fn este_equipo(e: &Equipo) -> String {
    let disco = match e.disco_solido {
        Some(true) => " · SSD",
        Some(false) => " · disco duro",
        None => "",
    };
    format!("{} · {} núcleos y {} hilos · {} de memoria{disco}", e.procesador, e.nucleos, e.hilos, tamano(e.memoria))
}

/// Los datos de una recomendación, en trozos.
pub fn en_trozos(r: &Recomendacion) -> Div {
    let prioridad = match r.reparto.prioridad {
        Prioridad::Alta => "alta",
        Prioridad::Baja => "baja",
        _ => "normal",
    };
    let trozos = [
        ("chip", format!("{} hilos", r.reparto.hilos)),
        ("cubo", format!("{} para terreno", r.reparto.hilos_terreno)),
        ("ojo", format!("Se ve a {} chunks", r.distancias.vista)),
        ("rayo", format!("Se mueve a {}", r.distancias.simulacion)),
        ("usuario", format!("{} jugadores", r.jugadores)),
        ("subir", format!("Prioridad {prioridad}")),
    ];
    div().flex().flex_wrap().gap(px(8.)).children(trozos.into_iter().map(|(dibujo, dice)| {
        div()
            .flex()
            .items_center()
            .gap(px(7.))
            .h(px(30.))
            .px(px(11.))
            .rounded(px(3.))
            .bg(ca(VIOLETA, 0.12))
            .child(icono(dibujo, 14., c(LILA)))
            .child(texto(13., FontWeight::MEDIUM, c(TINTA)).whitespace_nowrap().child(dice))
    }))
}

/// Las razones, una por renglón.
pub fn razones(r: &Recomendacion) -> Div {
    div().flex().flex_col().gap(px(7.)).children(r.razones.iter().map(|razon| {
        div().flex().gap(px(10.)).child(icono("check", 15., c(VERDE)).mt(px(2.))).child(
            texto(13.5, FontWeight::NORMAL, c(SUAVE)).flex_1().min_w_0().line_height(px(19.)).child(razon.clone()),
        )
    }))
}

/// Un número con sus botones de menos y más. `cada` recibe el valor al que lleva cada botón.
pub fn contador(
    id: &'static str,
    ahora: u16,
    rango: std::ops::RangeInclusive<u16>,
    unidad: &str,
    mut cada: impl FnMut(u16, Stateful<Div>) -> Stateful<Div>,
) -> Div {
    let nombre = |que: &str| gpui::ElementId::Name(format!("{id}-{que}").into());
    let (menos, mas) = (ahora.saturating_sub(1).max(*rango.start()), (ahora + 1).min(*rango.end()));
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(cada(menos, solo_icono("menos", nombre("menos"), "Uno menos")))
        .child(
            texto(14.5, FontWeight::SEMIBOLD, c(TINTA)).min_w(px(92.)).text_center().child(SharedString::from(
                if unidad.is_empty() { ahora.to_string() } else { format!("{ahora} {unidad}") },
            )),
        )
        .child(cada(mas, solo_icono("mas", nombre("mas"), "Uno más")))
}

impl Panel {
    pub(crate) fn preguntar_nuevo(&mut self, cx: &mut Context<Self>) {
        self.campos.retain(|c, _| !c.starts_with("nuevo:"));
        // La memoria libre cambia: se mira la de ahora.
        let disco = (self.equipo.disco_libre, self.equipo.disco_solido);
        self.equipo = Equipo::sin_disco();
        (self.equipo.disco_libre, self.equipo.disco_solido) = disco;
        self.pregunta = Some(Pregunta::Nuevo(Nuevo {
            modo: 0,
            dificultad: 2,
            cuentas: true,
            bedrock: false,
            router: false,
            reglaje: Reglaje::EstePc,
            juegas: true,
            mano: Mano::de(&equipo::recomendar(&self.equipo, true)),
        }));
        cx.notify();
    }

    fn cambiar_nuevo(&mut self, cambio: impl FnOnce(&mut Nuevo), cx: &mut Context<Self>) {
        if let Some(Pregunta::Nuevo(n)) = &mut self.pregunta {
            cambio(n);
            cx.notify();
        }
    }

    /// Si se va a jugar en este mismo PC. Los jugadores siguen a lo recomendado mientras no se toquen.
    fn cambiar_juegas(&mut self, cx: &mut Context<Self>) {
        let Some(Pregunta::Nuevo(n)) = &self.pregunta else { return };
        let (antes, ahora) = (equipo::recomendar(&self.equipo, n.juegas), equipo::recomendar(&self.equipo, !n.juegas));
        if self.escrito("nuevo:jugadores", cx) == antes.jugadores.to_string() {
            self.escribir("nuevo:jugadores", &ahora.jugadores.to_string(), cx);
        }
        self.cambiar_nuevo(
            |n| {
                n.juegas = !n.juegas;
                if n.reglaje != Reglaje::AMano {
                    n.mano = Mano::de(&ahora);
                    n.reglaje = Reglaje::EstePc;
                }
            },
            cx,
        );
    }

    /// El formulario y sus botones, que se quedan siempre a la vista.
    pub(crate) fn dibujar_nuevo(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (Div, Div) {
        let Some(Pregunta::Nuevo(n)) = &self.pregunta else { return (div(), div()) };
        let (modo, dificultad, cuentas, bedrock, router, reglaje, juegas, mano) =
            (n.modo, n.dificultad, n.cuentas, n.bedrock, n.router, n.reglaje, n.juegas, n.mano);
        let recomendado = equipo::recomendar(&self.equipo, juegas);
        let nuevo = !self.campos.contains_key("nuevo:nombre");
        let nombre = self.campo("nuevo:nombre", |_| String::new(), "Mi servidor", window, cx);
        if nuevo {
            window.focus(&gpui::Focusable::focus_handle(nombre.read(cx), cx), cx);
        }
        let semilla = self.campo("nuevo:semilla", |_| String::new(), "Al azar", window, cx);
        let gente = recomendado.jugadores.to_string();
        let jugadores = self.campo("nuevo:jugadores", |_| gente, "20", window, cx);
        let (puerto_java, puerto_bedrock) =
            if self.campos.contains_key("nuevo:puerto") { (0, 0) } else { servidores::puertos_para_uno_nuevo() };
        let puerto = self.campo("nuevo:puerto", |_| puerto_java.to_string(), "25565", window, cx);
        let puerto_b = self.campo("nuevo:bedrock", |_| puerto_bedrock.to_string(), "19132", window, cx);
        let modo_c =
            opciones("nuevo-modo", MODOS_DE_JUEGO.iter().enumerate().map(|(i, (_, n))| (*n, i == modo)), |i, b| {
                b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.cambiar_nuevo(|n| n.modo = i, cx)))
            });
        let dificultad_c = opciones(
            "nuevo-dificultad",
            DIFICULTADES.iter().enumerate().map(|(i, (_, n))| (*n, i == dificultad)),
            |i, b| b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.cambiar_nuevo(|n| n.dificultad = i, cx))),
        );
        let quien = con_bedrock("nuevo-bedrock", bedrock, |t| {
            t.on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.cambiar_nuevo(|n| n.bedrock = !n.bedrock, cx)))
        });

        let on = reglaje == Reglaje::EstePc;
        let este = if on { tarjeta_elegida() } else { plano() }
            .id("reglaje-este-pc")
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(18.))
            .cursor_pointer()
            .when(!on, |d| d.hover(|s| s.bg(ca(0xffffff, 0.06))))
            .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| {
                yo.cambiar_nuevo(|n| n.reglaje = Reglaje::EstePc, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icono("estrella", 19., c(if on { VIOLETA } else { SUAVE })))
                    .child(texto(16., FontWeight::SEMIBOLD, c(TINTA)).flex_1().child("Recomendado para este PC"))
                    .child(texto(13., FontWeight::NORMAL, c(SUAVE)).child("Juego en este mismo PC"))
                    .child(interruptor("nuevo-juegas", juegas).on_click(cx.listener(|yo, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        yo.cambiar_juegas(cx);
                    }))),
            )
            .child(texto(13., FontWeight::NORMAL, c(SUAVE)).child(este_equipo(&self.equipo)))
            .child(en_trozos(&recomendado))
            .children(on.then(|| razones(&recomendado)));
        let mut otros = div().flex().gap(px(10.));
        for (i, (m, dibujo, nombre, ayuda)) in MODOS.into_iter().enumerate() {
            let on = reglaje == Reglaje::Modo(m);
            otros = otros.child(tarjeta_chica(("reglaje", i), dibujo, nombre, ayuda, on).on_click(
                cx.listener(move |yo, _: &ClickEvent, _, cx| yo.cambiar_nuevo(|n| n.reglaje = Reglaje::Modo(m), cx)),
            ));
        }
        let otros = otros.child(
            tarjeta_chica(
                ("reglaje", MODOS.len()),
                "engranaje",
                "A mano",
                "Elige tú los hilos, las distancias y lo demás.",
                reglaje == Reglaje::AMano,
            )
            .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| {
                yo.cambiar_nuevo(|n| n.reglaje = Reglaje::AMano, cx);
            })),
        );
        let a_mano = (reglaje == Reglaje::AMano).then(|| self.dibujar_mano(mano, cx));

        let cuerpo = div()
            .flex()
            .flex_col()
            .child(titular(24., c(TINTA)).pb(px(18.)).child("Nuevo servidor"))
            .child(caja(&nombre, None, false, window, cx).flex_none().h(px(44.)).text_size(px(16.)))
            .child(apartado("Quién puede entrar"))
            .child(quien)
            .child(apartado("Cuánto PC se lleva"))
            .child(este)
            .child(div().pt(px(10.)).child(otros))
            .children(a_mano)
            .child(apartado("El mundo"))
            .child(fila("Modo de juego", "", modo_c).border_t_0())
            .child(fila("Dificultad", "", dificultad_c))
            .child(fila("Semilla", "La misma semilla hace el mismo mundo.", caja(&semilla, Some(230.), false, window, cx)))
            .child(fila("Jugadores a la vez", "", caja(&jugadores, Some(92.), false, window, cx)))
            .child(apartado("La conexión"))
            .child(
                fila(
                    if bedrock { "Puertos" } else { "Puerto" },
                    "Los de siempre salvo que ya los use otro servidor tuyo.",
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .when(bedrock, |d| d.child(texto(13.5, FontWeight::NORMAL, c(SUAVE)).child("Java")))
                        .child(caja(&puerto, Some(84.), false, window, cx))
                        .when(bedrock, |d| {
                            d.child(texto(13.5, FontWeight::NORMAL, c(SUAVE)).pl(px(8.)).child("Bedrock"))
                                .child(caja(&puerto_b, Some(84.), false, window, cx))
                        }),
                )
                .border_t_0(),
            )
            .child(fila(
                "Que entren por internet",
                "Le pide al router que abra el puerto mientras esté encendido. Si no puede, en Conexión se explica cómo.",
                interruptor("nuevo-router", router)
                    .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.cambiar_nuevo(|n| n.router = !n.router, cx))),
            ))
            .child(fila(
                "Solo cuentas de Minecraft compradas",
                "Apagado, entra cualquiera con el nombre que quiera: ponle un plugin de contraseñas o una lista blanca.",
                interruptor("nuevo-cuentas", cuentas)
                    .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.cambiar_nuevo(|n| n.cuentas = !n.cuentas, cx))),
            ));
        let pie = div()
            .child(self.boton_cancelar(cx))
            .child(
                boton("nuevo-crear", Tono::Secundario, Tam::Normal)
                    .child("Solo crear")
                    .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.crear(false, cx))),
            )
            .child(
                con_icono("apagar", "Crear y encender", "nuevo-encender", Tono::Principal, Tam::Normal)
                    .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.crear(true, cx))),
            );
        (cuerpo, pie)
    }

    fn dibujar_mano(&self, m: Mano, cx: &mut Context<Self>) -> Div {
        let todos = self.equipo.hilos.max(1);
        let cambia = |cambio: fn(&mut Mano, u16)| {
            move |a: u16, b: Stateful<Div>, cx: &mut Context<Self>| {
                b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                    yo.cambiar_nuevo(|n| cambio(&mut n.mano, a), cx);
                }))
            }
        };
        let hilos = cambia(|m, a| {
            m.hilos = a;
            m.terreno = m.terreno.min(a);
        });
        let terreno = cambia(|m, a| m.terreno = a);
        let vista = cambia(|m, a| {
            m.distancias.vista = a as u8;
            m.distancias.simulacion = m.distancias.simulacion.min(a as u8);
        });
        let simulacion = cambia(|m, a| m.distancias.simulacion = a as u8);
        let compresion = cambia(|m, a| m.compresion = a as u8);
        let prioridades = [
            (Prioridad::Baja, "Baja"),
            (Prioridad::Normal, "Normal"),
            (Prioridad::Superior, "Superior"),
            (Prioridad::Alta, "Alta"),
        ];
        let prioridad = opciones("mano-prioridad", prioridades.iter().map(|(p, n)| (*n, *p == m.prioridad)), |i, b| {
            b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                yo.cambiar_nuevo(|n| n.mano.prioridad = prioridades[i].0, cx);
            }))
        });
        div()
            .flex()
            .flex_col()
            .pt(px(12.))
            .child(
                fila(
                    "Hilos del servidor",
                    format!("Tu procesador tiene {todos}. Los que no le des se quedan para el juego y para Windows."),
                    contador("mano-hilos", m.hilos, 1..=todos, "", |a, b| hilos(a, b, cx)),
                )
                .border_t_0(),
            )
            .child(fila(
                "Hilos para crear terreno",
                "Cuántos chunks nuevos se hacen a la vez.",
                contador("mano-terreno", m.terreno, 1..=m.hilos, "", |a, b| terreno(a, b, cx)),
            ))
            .child(fila(
                "Distancia de visión",
                "Hasta dónde se ve. Doblarla cuesta cuatro veces más memoria y red.",
                contador("mano-vista", m.distancias.vista.into(), 2..=32, "chunks", |a, b| vista(a, b, cx)),
            ))
            .child(fila(
                "Distancia de simulación",
                "Hasta dónde se mueven criaturas, cultivos y redstone. Es lo que más procesador gasta.",
                contador(
                    "mano-simulacion",
                    m.distancias.simulacion.into(),
                    2..=m.distancias.vista.into(),
                    "chunks",
                    |a, b| simulacion(a, b, cx),
                ),
            ))
            .child(fila(
                "Compresión de la red",
                "1 gasta menos procesador; 9, menos internet. 4 es el punto medio.",
                contador("mano-compresion", m.compresion.into(), 1..=9, "", |a, b| compresion(a, b, cx)),
            ))
            .child(fila("Prioridad en Windows", "Quién pasa delante cuando el procesador va lleno.", prioridad))
    }

    pub(crate) fn campo_nuevo(&mut self, _: &str, que: Suceso, cx: &mut Context<Self>) {
        match que {
            Suceso::Entra => self.crear(true, cx),
            Suceso::Escapa => {
                self.pregunta = None;
                cx.notify();
            }
            _ => {}
        }
    }

    fn crear(&mut self, encender: bool, cx: &mut Context<Self>) {
        let Some(Pregunta::Nuevo(n)) = &self.pregunta else { return };
        let escrito = |clave: &str| self.escrito(clave, cx).trim().to_string();
        let jugadores = escrito("nuevo:jugadores").parse::<u32>().ok().filter(|n| *n <= 100_000);
        let puerto = |clave: &str| escrito(clave).parse::<u16>().ok().filter(|p| *p > 0);
        let nombre = Some(escrito("nuevo:nombre")).filter(|n| !n.is_empty()).unwrap_or_else(|| "Mi servidor".into());
        let (Some(jugadores), Some(puerto), Some(puerto_bedrock)) =
            (jugadores, puerto("nuevo:puerto"), puerto("nuevo:bedrock"))
        else {
            return self.error("Los jugadores y los puertos (de 1 a 65535) tienen que ser números.", cx);
        };
        let base = servidores::Nuevo::default();
        let recomendado = equipo::recomendar(&self.equipo, n.juegas);
        let (rendimiento, distancias, compresion) = match n.reglaje {
            Reglaje::EstePc => (
                Rendimiento { modo: recomendado.modo, ..base.rendimiento },
                Some(recomendado.distancias),
                recomendado.compresion,
            ),
            Reglaje::Modo(modo) => (Rendimiento { modo, ..base.rendimiento }, None, base.compresion),
            Reglaje::AMano => (
                Rendimiento {
                    modo: recomendado.modo,
                    hilos: n.mano.hilos,
                    hilos_terreno: n.mano.terreno,
                    prioridad: n.mano.prioridad,
                    ..base.rendimiento
                },
                Some(n.mano.distancias),
                n.mano.compresion,
            ),
        };
        let nuevo = servidores::Nuevo {
            nombre,
            semilla: escrito("nuevo:semilla"),
            modo_juego: MODOS_DE_JUEGO[n.modo].0.into(),
            dificultad: DIFICULTADES[n.dificultad].0.into(),
            jugadores,
            puerto,
            cuentas: n.cuentas,
            bedrock: n.bedrock,
            puerto_bedrock,
            rendimiento,
            distancias,
            compresion,
            abrir_router: n.router,
        };
        match servidores::crear(&nuevo, &self.equipo) {
            Ok(id) => {
                self.pregunta = None;
                self.servidores = servidores::listar();
                self.pagina = Pagina::Resumen;
                self.elegir(Some(id.clone()), cx);
                if encender {
                    self.encender(&id, cx);
                }
            }
            Err(e) => self.error(format!("No se ha podido crear: {e}"), cx),
        }
    }
}

fn apartado(nombre: &str) -> Div {
    texto(15., FontWeight::SEMIBOLD, c(TINTA)).pt(px(24.)).pb(px(10.)).child(nombre.to_string())
}

fn tarjeta_chica(id: (&'static str, usize), dibujo: &str, nombre: &str, ayuda: &str, on: bool) -> Stateful<Div> {
    eleccion(id, on)
        .p(px(13.))
        .gap(px(5.))
        .child(icono(dibujo, 18., c(if on { VIOLETA } else { SUAVE })))
        .child(texto(14., FontWeight::SEMIBOLD, c(TINTA)).child(nombre.to_string()))
        .child(texto(12.5, FontWeight::NORMAL, c(SUAVE)).line_height(px(17.)).child(ayuda.to_string()))
}
