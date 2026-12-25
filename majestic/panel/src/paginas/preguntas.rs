//! Lo que se pregunta antes de hacer algo que no tiene vuelta atrás.
use crate::{
    estilo::*,
    panel::{Panel, Pregunta},
    piezas::*,
};
use gpui::{ClickEvent, Context, Div, FontWeight, MouseButton, Stateful, Window, div, prelude::*, px};
use majestic_host_nucleo::{archivos, cliente, copias, plugins, protocolo::Orden, servidores};
use std::time::Duration;

impl Panel {
    pub(crate) fn boton_cancelar(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        boton("cancelar", Tono::Secundario, Tam::Normal).child("Cancelar").on_click(cx.listener(
            |yo, _: &ClickEvent, _, cx| {
                yo.pregunta = None;
                cx.notify();
            },
        ))
    }

    pub(crate) fn dibujar_pregunta(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let nombre = self.servidor().map(|s| s.nombre().to_string()).unwrap_or_default();
        let (ancho, (cuerpo, pie)) = match self.pregunta.as_ref()? {
            Pregunta::Nuevo(_) => (700., self.dibujar_nuevo(window, cx)),
            Pregunta::Borrar { copias } => {
                let copias = *copias;
                let tambien = fila(
                    "Borrar también sus copias",
                    "",
                    interruptor("borrar-copias", copias).on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                        yo.pregunta = Some(Pregunta::Borrar { copias: !copias });
                        cx.notify();
                    })),
                );
                let dice = format!("Se borran el mundo y la configuración de «{nombre}». No se puede deshacer.");
                (500., self.seguro("Borrar el servidor", dice, Some(tambien), "Borrar", cx))
            }
            Pregunta::Restaurar(copia) => {
                let dice = format!(
                    "El mundo, los jugadores y la configuración de «{nombre}» vuelven a como estaban el {}. Lo de ahora se pierde.",
                    copia.cuando.get(..16).unwrap_or(&copia.cuando)
                );
                (500., self.seguro("Volver a esta copia", dice, None, "Volver a ella", cx))
            }
            Pregunta::BorrarCopia(copia) => {
                let dice = format!(
                    "Se borra la copia del {} ({}).",
                    copia.cuando.get(..16).unwrap_or(&copia.cuando),
                    tamano(copia.bytes)
                );
                (500., self.seguro("Borrar la copia", dice, None, "Borrar", cx))
            }
            Pregunta::Forzar => {
                let dice = "Se cierra sin guardar: se pierde lo que haya pasado desde el último guardado. Úsalo solo si \
                            no responde.";
                (500., self.seguro("Forzar el cierre", dice.into(), None, "Forzar", cx))
            }
            Pregunta::QuitarPlugin(p) => {
                let dice = format!("Se borra {} de este servidor. Sus datos (plugins/data) se quedan.", p.nombre);
                (500., self.seguro("Quitar el plugin", dice, None, "Quitar", cx))
            }
            Pregunta::Permisos(d) => (620., self.dibujar_permisos(&d.clone(), cx)),
            Pregunta::BorrarArchivo { ruta, carpeta } => {
                let que = if *carpeta { "la carpeta y todo lo que tiene dentro" } else { "el archivo" };
                let mut dice = format!("Se borra {que}: {ruta}. No se puede deshacer.");
                if self.servidor().is_some_and(|s| archivos::delicado(&s.carpeta, ruta)) {
                    dice.push_str(" Es parte del mundo o de la configuración del servidor.");
                    if self.estado().vivo() {
                        dice.push_str(" Y está encendido: apágalo antes, o se puede estropear.");
                    }
                }
                (500., self.seguro("Borrar", dice, None, "Borrar", cx))
            }
            Pregunta::PisarArchivo => {
                let dice = "Otro programa (o el propio servidor) lo ha cambiado desde que lo abriste. Si guardas, se \
                            pierde lo que puso.";
                (500., self.seguro("El archivo ha cambiado", dice.into(), None, "Guardar lo mío", cx))
            }
            Pregunta::DejarArchivo => {
                let dice = "Lo que has escrito y no has guardado se pierde.";
                (500., self.seguro("Cerrar sin guardar", dice.into(), None, "Cerrar sin guardar", cx))
            }
            Pregunta::Formato(formato) => {
                let dice = format!(
                    "Se hace una copia de «{nombre}» y luego se reescribe su mundo en formato {formato}. Con un mundo \
                     grande tarda unos minutos."
                );
                (500., self.seguro("Cambiar el formato del mundo", dice, None, "Copiar y cambiar", cx))
            }
            Pregunta::Motor => (820., self.dibujar_motor(cx)),
        };
        Some(
            div()
                .absolute()
                .size_full()
                .occlude()
                .bg(ca(0x000000, 0.62))
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|yo, _, _, cx| {
                        // Lo escrito para un servidor nuevo no se pierde por un clic de más.
                        if !matches!(yo.pregunta, Some(Pregunta::Nuevo(_))) {
                            yo.pregunta = None;
                            cx.notify();
                        }
                    }),
                )
                .child(
                    tarjeta()
                        .id("pregunta")
                        .occlude()
                        .bg(c(0x140d22))
                        .flex()
                        .flex_col()
                        .w(px(ancho))
                        .max_h_full()
                        .shadow(vec![sombra(0., 20., 60., ca(0x000000, 0.6))])
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .id("pregunta-cuerpo")
                                .min_h_0()
                                .overflow_y_scroll()
                                .px(px(28.))
                                .pt(px(26.))
                                .pb(px(12.))
                                .child(cuerpo),
                        )
                        .child(
                            pie.flex()
                                .flex_none()
                                .items_center()
                                .justify_end()
                                .gap(px(10.))
                                .px(px(28.))
                                .pt(px(12.))
                                .pb(px(24.)),
                        ),
                ),
        )
    }

    fn seguro(
        &self,
        nombre: &'static str,
        dice: String,
        mas: Option<Div>,
        boton_dice: &'static str,
        cx: &mut Context<Self>,
    ) -> (Div, Div) {
        let cuerpo = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(titular(21., c(TINTA)).child(nombre))
            .child(texto(14.5, FontWeight::NORMAL, c(SUAVE)).line_height(px(22.)).child(dice))
            .children(mas);
        let pie = div().child(self.boton_cancelar(cx)).child(
            boton("seguro", Tono::Peligro, Tam::Normal)
                .child(boton_dice)
                .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.contestar(cx))),
        );
        (cuerpo, pie)
    }

    /// Ha dicho que sí.
    fn contestar(&mut self, cx: &mut Context<Self>) {
        let Some(pregunta) = self.pregunta.take() else { return };
        cx.notify();
        let Some((id, carpeta)) = self.servidor().map(|s| (s.id.clone(), s.carpeta.clone())) else { return };
        match pregunta {
            Pregunta::Nuevo(_) | Pregunta::Permisos(_) | Pregunta::Motor => {}
            Pregunta::BorrarArchivo { ruta, .. } => {
                if let Err(e) = archivos::borrar(&carpeta, &ruta) {
                    self.error(format!("No se ha podido borrar: {e}"), cx);
                }
                self.leer_carpeta(cx);
            }
            Pregunta::PisarArchivo => self.guardar_archivo(true, cx),
            Pregunta::DejarArchivo => {
                self.archivos.abierto = None;
                self.leer_carpeta(cx);
            }
            Pregunta::Formato(formato) => self.cambiar_formato(formato, cx),
            Pregunta::Forzar => {
                self.mandar(Orden::Forzar);
            }
            Pregunta::BorrarCopia(copia) => {
                if let Err(e) = std::fs::remove_file(&copia.archivo) {
                    self.error(format!("No se ha podido borrar la copia: {e}"), cx);
                }
                self.refrescar(cx);
            }
            Pregunta::QuitarPlugin(p) => {
                let _ = plugins::olvidar(&carpeta, &p);
                if let Err(e) = std::fs::remove_file(&p.ruta) {
                    let e = if self.estado().vivo() { "apaga antes el servidor".into() } else { e.to_string() };
                    self.error(format!("No se ha podido quitar {}: {e}", p.nombre), cx);
                }
                self.refrescar(cx);
            }
            Pregunta::Restaurar(copia) => {
                self.mandar(Orden::Salir);
                self.hacer(
                    "Volviendo a la copia",
                    cx,
                    move |_| {
                        sin_guardian(&id)?;
                        copias::restaurar(&copia.archivo, &carpeta)
                            .map_err(|e| format!("No se ha podido volver a la copia: {e}"))
                    },
                    |yo, (), cx| {
                        yo.leer_config();
                        yo.decir("Listo: el servidor está como en la copia", VERDE, cx);
                    },
                );
            }
            Pregunta::Borrar { copias } => {
                self.mandar(Orden::Salir);
                self.hacer(
                    "Borrando el servidor",
                    cx,
                    move |_| {
                        sin_guardian(&id)?;
                        servidores::borrar(&id, copias).map_err(|e| format!("No se ha podido borrar: {e}"))
                    },
                    |yo, (), cx| {
                        yo.servidores = servidores::listar();
                        let primero = yo.servidores.first().map(|s| s.id.clone());
                        yo.elegir(primero, cx);
                    },
                );
            }
        }
    }
}

/// Espera a que el guardián guarde, apague y se cierre.
pub fn sin_guardian(id: &str) -> Result<(), String> {
    cliente::esperar_sin_guardian(id, Duration::from_secs(120)).map_err(|e| format!("{e}. Prueba otra vez."))
}
