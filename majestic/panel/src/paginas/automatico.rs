//! Automático: el nombre, qué pasa si se cae, y las tareas a su hora.
use crate::{estilo::*, panel::Panel, piezas::*};
use gpui::{ClickEvent, Context, Div, FontWeight, Window, div, prelude::*, px};
use majestic_host_nucleo::ajustes::{Accion, Cuando, Tarea};

const ACCIONES: [&str; 4] = ["Reiniciar", "Decir algo en el chat", "Mandar un comando", "Hacer una copia"];

/// La tarea que se está preparando.
#[derive(Default)]
pub struct TareaNueva {
    accion: usize,
    /// A una hora fija; si no, cada tantos minutos.
    diaria: bool,
}

fn en_claro(t: &Tarea) -> (String, String) {
    let que = match &t.accion {
        Accion::Reiniciar { aviso_s } => format!("Reiniciar, avisando {aviso_s} s antes"),
        Accion::Comando(texto) => format!("Comando: {texto}"),
        Accion::Anuncio(texto) => format!("Decir: {texto}"),
        Accion::Copia => "Hacer una copia".into(),
    };
    let cuando = match t.cuando {
        Cuando::CadaMin(1) => "Cada minuto con el servidor encendido".into(),
        Cuando::CadaMin(n) => format!("Cada {n} minutos con el servidor encendido"),
        Cuando::Diaria { hora, minuto } => format!("Todos los días a las {hora:02}:{minuto:02}"),
    };
    (que, cuando)
}

/// `5:30`, `05:30` o `5`.
fn hora(texto: &str) -> Option<(u8, u8)> {
    let (h, m) = texto.trim().split_once([':', '.']).unwrap_or((texto.trim(), "0"));
    let (h, m) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

impl Panel {
    pub(crate) fn pagina_automatico(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(a) = self.ajustes().cloned() else { return div() };
        let nombre = self.campo("aj:nombre", |_| a.nombre.clone(), "", window, cx);
        let maximo = self.campo_numero("maximo", a.reinicio.maximo_por_hora, window, cx);
        let cuelga = self.campo_numero("cuelga", a.reinicio.si_se_cuelga_s, window, cx);
        let espera = self.campo_numero("espera", a.reinicio.espera_apagado_s, window, cx);
        let numero_de =
            |campo: &gpui::Entity<crate::campo::Campo>, unidad: &'static str, window: &Window, cx: &gpui::App| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .child(caja(campo, Some(84.), false, window, cx))
                    .when(!unidad.is_empty(), |d| d.child(texto(13.5, FontWeight::NORMAL, c(SUAVE)).child(unidad)))
            };
        let servidor = bloque("Este servidor", "")
            .child(fila(
                "Nombre",
                "Cómo se llama aquí. Lo que ven los demás está en Configuración.",
                caja(&nombre, Some(280.), false, window, cx),
            ))
            .child(fila(
                "Encenderlo al abrir Majestic Host",
                "Y sigue encendido aunque cierres la ventana: se apaga con su botón.",
                interruptor("al-abrir", a.encender_al_abrir).on_click(cx.listener(|yo, _: &ClickEvent, _, cx| {
                    yo.ajustar(|a| a.encender_al_abrir = !a.encender_al_abrir, cx)
                })),
            ));
        let caidas = bloque("Si algo va mal", "")
            .child(fila(
                "Volver a encenderlo si se cae",
                "",
                interruptor("si-se-cae", a.reinicio.si_se_cae).on_click(cx.listener(|yo, _: &ClickEvent, _, cx| {
                    yo.ajustar(|a| a.reinicio.si_se_cae = !a.reinicio.si_se_cae, cx)
                })),
            ))
            .child(fila(
                "Caídas seguidas que se perdonan",
                "En una hora. Al pasarse, se queda apagado.",
                numero_de(&maximo, "", window, cx),
            ))
            .child(fila(
                "Reiniciarlo si se queda colgado",
                "Segundos sin avanzar ni un tick. Con 0, nunca.",
                numero_de(&cuelga, "s", window, cx),
            ))
            .child(fila(
                "Lo que se espera al apagar",
                "Para que guarde el mundo. Pasado ese tiempo, se fuerza.",
                numero_de(&espera, "s", window, cx),
            ));

        // Las tareas.
        let nueva = (self.tarea_nueva.accion, self.tarea_nueva.diaria);
        let que = opciones("tarea-que", ACCIONES.iter().enumerate().map(|(i, n)| (*n, i == nueva.0)), |i, b| {
            b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                yo.tarea_nueva.accion = i;
                cx.notify();
            }))
        });
        let cuando = opciones("tarea-cuando", [("Cada", !nueva.1), ("Todos los días a las", nueva.1)], |i, b| {
            b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                yo.tarea_nueva.diaria = i == 1;
                cx.notify();
            }))
        });
        let cada = self.campo("tarea:cada", |_| "60".into(), "60", window, cx);
        let a_las = self.campo("tarea:hora", |_| "05:30".into(), "05:30", window, cx);
        let dice = self.campo("tarea:dice", |_| String::new(), "Bienvenidos al servidor", window, cx);
        let comando = self.campo("tarea:comando", |_| String::new(), "time set day", window, cx);
        let mut formulario = plano().flex().flex_col().gap(px(12.)).p(px(16.)).child(div().flex().child(que));
        match nueva.0 {
            1 => formulario = formulario.child(div().flex().child(caja(&dice, None, false, window, cx))),
            2 => {
                formulario =
                    formulario.child(div().flex().child(caja(&comando, None, false, window, cx).font_family(CONSOLA)))
            }
            _ => {}
        }
        formulario = formulario.child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(cuando)
                .child(caja(if nueva.1 { &a_las } else { &cada }, Some(80.), false, window, cx))
                .when(!nueva.1, |d| d.child(texto(13.5, FontWeight::NORMAL, c(SUAVE)).child("minutos")))
                .child(div().flex_1())
                .child(
                    con_icono("mas", "Añadir la tarea", "tarea-anadir", Tono::Principal, Tam::Chico)
                        .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.anadir_tarea(cx))),
                ),
        );
        let mut tareas = bloque("Tareas", "Lo que quieras que pase solo, a su hora o cada tanto.").child(formulario);
        for (i, t) in a.tareas.iter().enumerate() {
            let (que, cuando) = en_claro(t);
            tareas = tareas.child(
                fila(
                    que,
                    cuando,
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(interruptor(("tarea", i), t.activa).on_click(cx.listener(
                            move |yo, _: &ClickEvent, _, cx| {
                                yo.ajustar(
                                    |a| {
                                        if let Some(t) = a.tareas.get_mut(i) {
                                            t.activa = !t.activa;
                                        }
                                    },
                                    cx,
                                );
                            },
                        )))
                        .child(solo_icono("papelera", ("tarea-quitar", i), "Quitar").on_click(cx.listener(
                            move |yo, _: &ClickEvent, _, cx| {
                                yo.ajustar(
                                    |a| {
                                        if i < a.tareas.len() {
                                            a.tareas.remove(i);
                                        }
                                    },
                                    cx,
                                );
                            },
                        ))),
                )
                .when(i == 0, |d| d.mt(px(14.))),
            );
        }
        let borrar =
            bloque("Borrar el servidor", "Se borran su mundo y su configuración. Las copias, solo si lo dices.").child(
                div().flex().child(
                    con_icono("papelera", "Borrar este servidor", "borrar", Tono::Peligro, Tam::Chico).on_click(
                        cx.listener(|yo, _: &ClickEvent, _, cx| {
                            yo.pregunta = Some(crate::panel::Pregunta::Borrar { copias: false });
                            cx.notify();
                        }),
                    ),
                ),
            );
        div().flex().flex_col().gap(px(18.)).child(tareas).child(caidas).child(servidor).child(borrar)
    }

    fn anadir_tarea(&mut self, cx: &mut Context<Self>) {
        let cuando = if self.tarea_nueva.diaria {
            let Some((hora, minuto)) = hora(&self.escrito("tarea:hora", cx)) else {
                return self.error("La hora se escribe así: 05:30", cx);
            };
            Cuando::Diaria { hora, minuto }
        } else {
            match self.escrito("tarea:cada", cx).trim().parse::<u32>() {
                Ok(n) if n > 0 => Cuando::CadaMin(n),
                _ => return self.error("Los minutos tienen que ser un número de 1 en adelante.", cx),
            }
        };
        let escrito = |clave: &str| Some(self.escrito(clave, cx).trim().to_string()).filter(|t| !t.is_empty());
        let accion = match self.tarea_nueva.accion {
            0 => Some(Accion::Reiniciar { aviso_s: 60 }),
            1 => escrito("tarea:dice").map(Accion::Anuncio),
            2 => escrito("tarea:comando").map(|t| Accion::Comando(t.trim_start_matches('/').into())),
            _ => Some(Accion::Copia),
        };
        let Some(accion) = accion else {
            return self.error("Falta escribir qué dice o qué comando manda.", cx);
        };
        self.ajustar(|a| a.tareas.push(Tarea { activa: true, cuando, accion }), cx);
        self.escribir("tarea:dice", "", cx);
        self.escribir("tarea:comando", "", cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_hora_se_entiende_como_la_escribe_cualquiera() {
        assert_eq!(hora("5:30"), Some((5, 30)));
        assert_eq!(hora(" 05.30 "), Some((5, 30)));
        assert_eq!(hora("23"), Some((23, 0)));
        for mala in ["24:00", "5:60", "cinco", "", "5:"] {
            assert_eq!(hora(mala), None, "{mala}");
        }
    }
}
