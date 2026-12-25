//! Lo que se ve: la lista de servidores, la cabecera del elegido y cada una de sus páginas.
pub mod archivos;
pub mod arranque;
pub mod automatico;
pub mod conexion;
pub mod configuracion;
pub mod consola;
pub mod jugadores;
pub mod motor;
pub mod mundo;
pub mod nuevo;
pub mod plugins;
pub mod preguntas;
pub mod rendimiento;
pub mod resumen;

use crate::{
    estilo::*,
    panel::{Motor, Pagina, Panel},
    piezas::*,
    ventana,
};
use gpui::{
    AnyElement, ClickEvent, Context, Div, ElementId, FontWeight, SharedString, Window, div, prelude::*, px, relative,
};
use majestic_host_nucleo::protocolo::{Estado, Orden, Router};

/// Cómo se dice un estado y de qué color.
pub fn estado_en_claro(estado: &Estado) -> (&'static str, u32) {
    match estado {
        Estado::Apagado => ("Apagado", TENUE),
        Estado::Arrancando => ("Arrancando", AMBAR),
        Estado::Encendido { .. } => ("Encendido", VERDE),
        Estado::Apagando => ("Guardando y apagando", AMBAR),
        Estado::Caido { reintento_s: 0, .. } => ("Se ha caído", ROJO),
        Estado::Caido { .. } => ("Se ha caído, vuelve a encenderse", ROJO),
    }
}

impl Panel {
    pub(crate) fn lateral(&mut self, cx: &mut Context<Self>) -> Div {
        let marca = (!self.opciones.dentro).then(|| {
            ventana::arrastre(div().id("marca").flex().items_center().gap(px(12.)).h(px(74.)).px(px(20.)).flex_none())
                .child(imagen("logo-m.png").flex_none().w(px(40.)).h(px(26.)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(imagen("marca-texto.png").flex_none().w(px(112.)).h(px(9.)))
                        .child(texto(11., FontWeight::BOLD, c(LILA)).child(espaciado("HOST"))),
                )
        });
        let mut lista =
            div().id("servidores").flex().flex_col().gap(px(4.)).px(px(12.)).flex_1().min_h_0().overflow_y_scroll();
        for s in &self.servidores {
            let id = s.id.clone();
            let elegido = self.elegido.as_ref() == Some(&s.id);
            let vivo = self.vivos.get(&s.id);
            let estado = vivo.map(|v| v.estado.clone()).unwrap_or_default();
            let (dice, color) = estado_en_claro(&estado);
            let detalle = match vivo.and_then(|v| v.ultima().map(|m| (v, m))) {
                Some((v, m)) => {
                    let n = v.jugadores.len();
                    let gente = if n == 1 { "1 jugador".to_string() } else { format!("{n} jugadores") };
                    format!("{gente} · {} TPS", numero(m.tps, 1))
                }
                None => dice.to_string(),
            };
            lista = lista.child(
                div()
                    .id(ElementId::Name(format!("servidor-{id}").into()))
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(12.))
                    .py(px(11.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(elegido, |d| d.bg(ca(0xffffff, 0.08)))
                    .when(!elegido, |d| d.hover(|s| s.bg(ca(0xffffff, 0.04))))
                    .children(elegido.then(|| {
                        div().absolute().left_0().top(px(10.)).bottom(px(10.)).w(px(3.)).rounded_full().bg(c(VIOLETA))
                    }))
                    .child(punto(color))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(texto(14.5, FontWeight::SEMIBOLD, c(TINTA)).truncate().child(s.nombre().to_string()))
                            .child(texto(12.5, FontWeight::NORMAL, c(SUAVE)).truncate().child(detalle)),
                    )
                    .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                        if yo.sin_nada_a_medias(cx) {
                            yo.elegir(Some(id.clone()), cx);
                        }
                    })),
            );
        }
        div()
            .flex()
            .flex_none()
            .flex_col()
            .w(px(264.))
            .h_full()
            .bg(ca(PANEL, 0.75))
            .border_r_1()
            .border_color(ca(0xffffff, 0.06))
            .children(marca)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .pl(px(24.))
                    .pr(px(14.))
                    .py(px(10.))
                    .child(texto(13., FontWeight::SEMIBOLD, c(SUAVE)).child("Tus servidores"))
                    .child(solo_icono("mas", "nuevo-arriba", "Nuevo servidor").on_click(cx.listener(
                        |yo, _: &ClickEvent, _, cx| {
                            if yo.sin_nada_a_medias(cx) {
                                yo.preguntar_nuevo(cx);
                            }
                        },
                    ))),
            )
            .child(lista)
            .child(self.este_pc(cx))
    }

    /// Abajo a la izquierda: el PC y el motor.
    fn este_pc(&self, cx: &mut Context<Self>) -> Div {
        let e = &self.equipo;
        let motor: AnyElement = match &self.motor {
            Motor::Falta => con_icono("descargar", "Bajar el motor", "motor", Tono::Secundario, Tam::Chico)
                .w_full()
                .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.bajar_motor(cx)))
                .into_any_element(),
            Motor::Bajando { hecho, total } => div()
                .flex()
                .flex_col()
                .gap(px(7.))
                .child(texto(12.5, FontWeight::MEDIUM, c(TINTA)).child(format!(
                    "Bajando el motor: {} de {}",
                    tamano(*hecho),
                    tamano(*total)
                )))
                .child(progreso(*hecho as f32 / (*total).max(1) as f32))
                .into_any_element(),
            Motor::Listo(_) if self.motor_nuevo.is_some() => {
                con_icono("actualizar", "Actualizar el motor", "motor", Tono::Secundario, Tam::Chico)
                    .w_full()
                    .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.bajar_motor(cx)))
                    .into_any_element()
            }
            Motor::Listo(version) => texto(12.5, FontWeight::NORMAL, c(TENUE))
                .truncate()
                .child(if version.is_empty() { "Motor listo".to_string() } else { format!("Motor {version}") })
                .into_any_element(),
        };
        let sobre_el_motor = texto(12.5, FontWeight::MEDIUM, c(LILA))
            .id("sobre-el-motor")
            .cursor_pointer()
            .hover(|s| s.text_color(c(TINTA)))
            .child("Majestic Core frente a los demás")
            .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| {
                yo.pregunta = Some(crate::panel::Pregunta::Motor);
                cx.notify();
            }));
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(4.))
            .px(px(24.))
            .py(px(16.))
            .border_t_1()
            .border_color(ca(0xffffff, 0.06))
            .child(texto(12.5, FontWeight::MEDIUM, c(SUAVE)).truncate().child(e.procesador.clone()))
            .child(texto(12.5, FontWeight::NORMAL, c(TENUE)).child(format!(
                "{} hilos · {} de memoria",
                e.hilos,
                tamano(e.memoria)
            )))
            .child(motor)
            .child(sobre_el_motor)
    }

    pub(crate) fn bienvenida(&mut self, cx: &mut Context<Self>) -> Div {
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(
                gpui::img("majestic-host/img/fondo-salon.webp")
                    .absolute()
                    .size_full()
                    .object_fit(gpui::ObjectFit::Cover)
                    .opacity(0.55),
            )
            .child(
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .gap(px(16.))
                    .p(px(56.))
                    .bg(gpui::linear_gradient(
                        0.,
                        gpui::linear_color_stop(ca(FONDO, 0.96), 0.),
                        gpui::linear_color_stop(ca(FONDO, 0.1), 1.),
                    ))
                    .child(titular(40., c(TINTA)).line_height(px(46.)).child("Tu servidor, en tu PC"))
                    .child(texto(16., FontWeight::NORMAL, c(SUAVE)).max_w(px(560.)).line_height(px(24.)).child(
                        "Minecraft 26.4 para Java y Bedrock, sin pagar un hosting. Elige cuánto PC le dejas y \
                                 en menos de un segundo está encendido.",
                    ))
                    .child(
                        div().flex().pt(px(8.)).child(
                            boton("nuevo-grande", Tono::Principal, Tam::Grande)
                                .child(icono("mas", 18., c(SOBRE)))
                                .child("Crear un servidor")
                                .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.preguntar_nuevo(cx))),
                        ),
                    ),
            )
    }

    /// El nombre del servidor, cómo está, su dirección y los botones de encender y apagar.
    pub(crate) fn cabecera(&mut self, cx: &mut Context<Self>) -> Div {
        let estado = self.estado();
        let (dice, color) = estado_en_claro(&estado);
        let nombre = self.servidor().map(|s| s.nombre().to_string()).unwrap_or_default();
        let direccion = self.direccion_para_amigos();
        let copiada = self.copiado.as_ref().is_some_and(|x| Some(x) == direccion.as_ref());
        let mut botones = div().flex().flex_none().items_center().gap(px(10.));
        match &estado {
            Estado::Apagado | Estado::Caido { reintento_s: 0, .. } => {
                let bajando = matches!(self.motor, Motor::Bajando { .. });
                let b = boton("encender", Tono::Principal, Tam::Normal)
                    .child(icono("apagar", 17., c(SOBRE)))
                    .child(if bajando { "Bajando el motor…" } else { "Encender" });
                botones = botones.child(if bajando {
                    apagado(b)
                } else {
                    b.on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.encender_elegido(cx)))
                });
            }
            Estado::Encendido { .. } => {
                botones = botones
                    .child(
                        con_icono("recargar", "Reiniciar", "reiniciar", Tono::Secundario, Tam::Normal)
                            .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.reiniciar(cx))),
                    )
                    .child(con_icono("apagar", "Apagar", "apagar", Tono::Secundario, Tam::Normal).on_click(
                        cx.listener(|yo, _: &ClickEvent, _, _| {
                            yo.mandar(Orden::Apagar);
                        }),
                    ));
            }
            Estado::Arrancando | Estado::Apagando => {
                botones = botones.child(
                    con_icono("cerrar", "Forzar cierre", "forzar", Tono::Secundario, Tam::Normal).on_click(
                        cx.listener(|yo, _: &ClickEvent, _, cx| {
                            yo.pregunta = Some(crate::panel::Pregunta::Forzar);
                            cx.notify();
                        }),
                    ),
                );
            }
            // Vuelve a encenderse solo: apagar lo para.
            Estado::Caido { .. } => {
                botones = botones.child(
                    con_icono("cuadrado", "Dejarlo apagado", "dejar", Tono::Secundario, Tam::Normal).on_click(
                        cx.listener(|yo, _: &ClickEvent, _, _| {
                            yo.mandar(Orden::Apagar);
                        }),
                    ),
                );
            }
        }
        let mut pestanas = div().flex().flex_wrap().gap_x(px(20.));
        for (pagina, nombre) in Pagina::TODAS {
            let on = pagina == self.pagina;
            pestanas = pestanas.child(
                div()
                    .id(SharedString::from(format!("pagina-{nombre}")))
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(44.))
                    .cursor_pointer()
                    .group("pagina")
                    .children(on.then(|| div().absolute().left_0().right_0().bottom_0().h(px(3.)).bg(c(VIOLETA))))
                    .child(
                        texto(
                            14.5,
                            if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM },
                            if on { c(0xffffff) } else { c(SUAVE) },
                        )
                        .whitespace_nowrap()
                        .group_hover("pagina", |s| s.text_color(c(0xffffff)))
                        .child(nombre),
                    )
                    .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.ir(pagina, cx))),
            );
        }
        div()
            .flex()
            .flex_none()
            .flex_col()
            .px(px(32.))
            .when(self.opciones.dentro, |d| d.pt(px(20.)))
            .border_b_1()
            .border_color(ca(0xffffff, 0.07))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(20.))
                    .pb(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(6.))
                            .child(titular(27., c(TINTA)).line_height(px(33.)).truncate().child(nombre))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(9.))
                                    .child(punto(color))
                                    .child(texto(14., FontWeight::MEDIUM, c(TINTA)).whitespace_nowrap().child(dice))
                                    .children(direccion.map(|d| {
                                        let copiar = d.clone();
                                        div()
                                            .id("direccion")
                                            .flex()
                                            .items_center()
                                            .gap(px(7.))
                                            .ml(px(8.))
                                            .px(px(9.))
                                            .py(px(3.))
                                            .rounded(px(3.))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(ca(0xffffff, 0.07)))
                                            .child(
                                                texto(14., FontWeight::NORMAL, c(SUAVE)).font_family(CONSOLA).child(d),
                                            )
                                            .child(icono(
                                                if copiada { "check" } else { "copiar" },
                                                14.,
                                                c(if copiada { VERDE } else { SUAVE }),
                                            ))
                                            .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                                                yo.copiar(copiar.clone(), cx)
                                            }))
                                    })),
                            ),
                    )
                    .child(botones),
            )
            .child(pestanas)
    }

    /// Debajo de las pestañas: que hay plugins esperando una respuesta.
    pub(crate) fn aviso_sin_decidir(&self, cx: &mut Context<Self>) -> Option<Div> {
        let n = self.sin_decidir().count();
        if n == 0 || self.pagina == Pagina::Plugins {
            return None;
        }
        let dice = if n == 1 {
            "Un plugin no cargará hasta que decidas qué se le permite.".to_string()
        } else {
            format!("{n} plugins no cargarán hasta que decidas qué se les permite.")
        };
        let decidir = boton("decidir-plugins", Tono::Secundario, Tam::Chico).child("Decidir").on_click(cx.listener(
            |yo, _: &ClickEvent, _, cx| {
                yo.decidir_siguiente(false, cx);
            },
        ));
        Some(div().flex_none().px(px(32.)).pt(px(16.)).child(aviso("escudo", AMBAR, dice).py(px(8.)).child(decidir)))
    }

    /// La dirección que sirve a más gente: la de internet si el router la ha abierto y, si no, la de casa.
    pub(crate) fn direccion_para_amigos(&self) -> Option<SharedString> {
        let puerto = self.config()?.direccion_java()?.port();
        let ip = match self.vivo().map(|v| &v.router) {
            Some(Router::Abierto { ip: Some(ip), .. }) => ip.clone(),
            _ => self.ip.map_or_else(|| "localhost".into(), |ip| ip.to_string()),
        };
        // Minecraft pone el 25565 solo.
        Some(if puerto == 25565 { ip } else { format!("{ip}:{puerto}") }.into())
    }

    pub(crate) fn dibujar_pagina(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(Err(e)) = self.servidor().map(|s| s.ajustes.clone()) {
            return div()
                .p(px(32.))
                .child(aviso("info", ROJO, format!("majestic.toml está roto y no se puede abrir este servidor: {e}")))
                .into_any_element();
        }
        let dentro: AnyElement = match self.pagina {
            // La consola, los archivos y la configuración llevan su propio desplazamiento.
            Pagina::Consola => return self.pagina_consola(window, cx).into_any_element(),
            Pagina::Archivos => return self.pagina_archivos(window, cx).into_any_element(),
            Pagina::Configuracion => return self.pagina_configuracion(window, cx).into_any_element(),
            Pagina::Resumen => self.pagina_resumen(cx).into_any_element(),
            Pagina::Jugadores => self.pagina_jugadores(window, cx).into_any_element(),
            Pagina::Rendimiento => self.pagina_rendimiento(window, cx).into_any_element(),
            Pagina::Mundo => self.pagina_mundo(window, cx).into_any_element(),
            Pagina::Plugins => self.pagina_plugins(window, cx).into_any_element(),
            Pagina::Red => self.pagina_red(cx).into_any_element(),
            Pagina::Arranque => self.pagina_arranque(window, cx).into_any_element(),
            Pagina::Automatico => self.pagina_automatico(window, cx).into_any_element(),
        };
        div()
            .id("pagina")
            .track_scroll(&self.scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(div().flex().flex_col().gap(px(18.)).px(px(32.)).py(px(24.)).w_full().max_w(px(1240.)).child(dentro))
            .into_any_element()
    }

    /// Una barra con lo que se está haciendo, para las páginas que hacen cosas largas.
    pub(crate) fn barra_de_tarea(&self) -> Option<Div> {
        let (que, parte) = self.tarea.as_ref()?;
        Some(
            plano()
                .flex()
                .flex_col()
                .gap(px(9.))
                .px(px(18.))
                .py(px(14.))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(texto(14., FontWeight::MEDIUM, c(TINTA)).child(que.clone()))
                        .child(texto(14., FontWeight::NORMAL, c(SUAVE)).child(format!("{:.0} %", parte * 100.))),
                )
                .child(progreso(*parte)),
        )
    }
}

/// Dos columnas que caben juntas si hay sitio.
pub fn columnas(izquierda: impl IntoElement, derecha: impl IntoElement) -> Div {
    let una = || div().flex().flex_col().gap(px(18.)).flex_basis(relative(0.)).flex_grow(1.).min_w(px(330.));
    div().flex().flex_wrap().gap(px(18.)).items_start().child(una().child(izquierda)).child(una().child(derecha))
}
