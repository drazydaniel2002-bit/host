//! Mundos y copias: qué mundo se abre, traer uno que ya existe, y las copias.
use crate::{
    campo::Campo,
    estilo::*,
    panel::{Panel, Pregunta},
    piezas::*,
};
use gpui::{ClickEvent, Context, Div, Entity, FontWeight, PathPromptOptions, Window, div, prelude::*, px};
use majestic_host_nucleo::{
    mundos,
    protocolo::{EstadoCopia, Orden},
};

impl Panel {
    /// Un campo con un número de `majestic.toml`; se guarda con Intro o al salir.
    pub(crate) fn campo_numero(
        &mut self,
        clave: &str,
        valor: impl ToString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Campo> {
        self.campo(&format!("aj:{clave}"), |_| valor.to_string(), "", window, cx)
    }

    /// Lo escrito en uno de esos campos.
    pub(crate) fn campo_ajuste(&mut self, clave: &str, texto: &str, cx: &mut Context<Self>) {
        let texto = texto.trim().to_string();
        if clave == "nombre" {
            self.ajustar(|a| a.nombre = texto, cx);
        } else if let Ok(n) = texto.parse::<u32>() {
            self.ajustar(
                |a| match clave {
                    "cada" => a.copias.cada_min = n,
                    "guardar" => a.copias.guardar = n,
                    "nivel" => a.copias.nivel = n as i32,
                    "maximo" => a.reinicio.maximo_por_hora = n,
                    "cuelga" => a.reinicio.si_se_cuelga_s = n,
                    "espera" => a.reinicio.espera_apagado_s = n,
                    _ => {}
                },
                cx,
            );
        }
        // Lo que se ha guardado, que puede no ser lo escrito: un número fuera de sus límites vuelve a ellos.
        let Some(a) = self.ajustes() else { return };
        let queda = match clave {
            "nombre" => a.nombre.clone(),
            "cada" => a.copias.cada_min.to_string(),
            "guardar" => a.copias.guardar.to_string(),
            "nivel" => a.copias.nivel.to_string(),
            "maximo" => a.reinicio.maximo_por_hora.to_string(),
            "cuelga" => a.reinicio.si_se_cuelga_s.to_string(),
            "espera" => a.reinicio.espera_apagado_s.to_string(),
            _ => return,
        };
        self.escribir(&format!("aj:{clave}"), &queda, cx);
    }

    pub(crate) fn pagina_mundo(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let vivo = self.estado().vivo();
        let Some(copias) = self.ajustes().map(|a| a.copias.clone()) else { return div() };
        // Los mundos.
        let mut mundos_b = bloque("Mundos", "Un servidor puede tener varios; se abre el que esté puesto.");
        let importar = con_icono("descargar", "Traer un mundo mío", "importar", Tono::Secundario, Tam::Chico);
        mundos_b = mundos_b.child(
            div()
                .flex()
                .gap(px(10.))
                .pb(px(12.))
                .child(if vivo {
                    apagado(importar)
                } else {
                    importar.on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.elegir_mundo(cx)))
                })
                .child(
                    con_icono("carpeta", "Abrir la carpeta", "mundo-carpeta", Tono::Secundario, Tam::Chico).on_click(
                        cx.listener(|yo, _: &ClickEvent, _, cx| {
                            if let Some(s) = yo.servidor() {
                                cx.open_with_system(&s.carpeta);
                            }
                        }),
                    ),
                ),
        );
        if vivo {
            mundos_b = mundos_b.child(
                texto(13.5, FontWeight::NORMAL, c(SUAVE))
                    .pb(px(12.))
                    .child("Para cambiar de mundo o traer otro, apaga el servidor."),
            );
        }
        if self.datos.mundos.is_empty() {
            mundos_b = mundos_b.child(vacio(
                "cubo",
                "Todavía no hay ningún mundo",
                "Se crea al encender el servidor por primera vez, o trae uno tuyo.",
            ));
        }
        for (i, m) in self.datos.mundos.clone().into_iter().enumerate() {
            let nombre = m.nombre.clone();
            let control = if m.puesto {
                boton(("mundo-puesto", i), Tono::Estado, Tam::Chico).child("Se abre este")
            } else {
                let b = boton(("mundo-poner", i), Tono::Secundario, Tam::Chico).child("Usar este");
                if vivo {
                    apagado(b)
                } else {
                    b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.poner_mundo(&nombre, cx)))
                }
            };
            mundos_b = mundos_b.child(fila(m.nombre, tamano(m.bytes), control));
        }
        // Las copias.
        let haciendo = match self.vivo().and_then(|v| v.copia.as_ref()) {
            Some(EstadoCopia::Haciendo { hecho, total }) => Some(*hecho as f32 / (*total).max(1) as f32),
            _ => None,
        };
        let nota = self.campo("copia:nota", |_| String::new(), "Nota (opcional): antes de la boda", window, cx);
        let ahora = con_icono("mas", "Copiar ahora", "copiar", Tono::Principal, Tam::Chico);
        let mut copias_b = bloque(
            "Copias",
            "Guardan el mundo, los jugadores y la configuración. Se hacen con el servidor encendido, sin pararlo.",
        )
        .child(
            div().flex().items_center().gap(px(10.)).pb(px(12.)).child(caja(&nota, None, false, window, cx)).child(
                if haciendo.is_some() {
                    apagado(ahora)
                } else {
                    ahora.on_click(cx.listener(|yo, _: &ClickEvent, _, cx| {
                        let Some(id) = yo.elegido.clone() else { return };
                        let nota = yo.escrito("copia:nota", cx);
                        yo.escribir("copia:nota", "", cx);
                        yo.mandar_abriendo(&id, Orden::Copiar { nota });
                        cx.notify();
                    }))
                },
            ),
        );
        if let Some(parte) = haciendo {
            copias_b = copias_b.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .pb(px(14.))
                    .child(texto(13.5, FontWeight::MEDIUM, c(TINTA)).child(format!("Copiando: {:.0} %", parte * 100.)))
                    .child(progreso(parte)),
            );
        }
        if self.datos.copias.is_empty() {
            copias_b = copias_b.child(vacio(
                "disco",
                "Todavía no hay copias",
                "La primera sale sola al rato de encender, o hazla ahora.",
            ));
        }
        for (i, x) in self.datos.copias.clone().into_iter().enumerate() {
            let (restaurar, borrar) = (x.clone(), x.clone());
            let tipo = if x.automatica { "Automática" } else { "Hecha a mano" };
            let detalle = if x.nota.is_empty() {
                format!("{tipo} · {}", tamano(x.bytes))
            } else {
                format!("{tipo} · {} · {}", tamano(x.bytes), x.nota)
            };
            let volver = con_icono("girar", "Volver a esta", ("copia-volver", i), Tono::Secundario, Tam::Chico);
            copias_b = copias_b.child(fila(
                x.cuando.get(..16).unwrap_or(&x.cuando).to_string(),
                detalle,
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(if vivo {
                        apagado(volver).tooltip(|_, cx| cx.new(|_| Letrero("Apaga antes el servidor".into())).into())
                    } else {
                        volver.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                            yo.pregunta = Some(Pregunta::Restaurar(restaurar.clone()));
                            cx.notify();
                        }))
                    })
                    .child(solo_icono("papelera", ("copia-borrar", i), "Borrar la copia").on_click(cx.listener(
                        move |yo, _: &ClickEvent, _, cx| {
                            yo.pregunta = Some(Pregunta::BorrarCopia(borrar.clone()));
                            cx.notify();
                        },
                    ))),
            ));
        }
        // Cómo se hacen solas.
        let cada = self.campo_numero("cada", copias.cada_min, window, cx);
        let guardar = self.campo_numero("guardar", copias.guardar, window, cx);
        let nivel = self.campo_numero("nivel", copias.nivel, window, cx);
        let con_unidad = |campo: &Entity<Campo>, unidad: &'static str, window: &Window, cx: &gpui::App| {
            div()
                .flex()
                .items_center()
                .gap(px(9.))
                .child(caja(campo, Some(84.), false, window, cx))
                .child(texto(13.5, FontWeight::NORMAL, c(SUAVE)).child(unidad))
        };
        let solas = bloque("Copias solas", "")
            .child(fila(
                "Hacer copias solas",
                "Mientras el servidor está encendido.",
                interruptor("copias-activas", copias.activas).on_click(
                    cx.listener(|yo, _: &ClickEvent, _, cx| yo.ajustar(|a| a.copias.activas = !a.copias.activas, cx)),
                ),
            ))
            .child(fila("Cada cuánto", "", con_unidad(&cada, "min", window, cx)))
            .child(fila(
                "Cuántas se guardan",
                "Al pasarse, se borra la automática más vieja. Las hechas a mano no se borran solas.",
                con_unidad(&guardar, "copias", window, cx),
            ))
            .child(fila(
                "Solo si ha entrado alguien",
                "Sin nadie dentro el mundo no cambia: no hace falta repetirla.",
                interruptor("copias-gente", copias.solo_con_gente).on_click(cx.listener(
                    |yo, _: &ClickEvent, _, cx| yo.ajustar(|a| a.copias.solo_con_gente = !a.copias.solo_con_gente, cx),
                )),
            ))
            .child(fila(
                "Otra al apagar",
                "",
                interruptor("copias-apagar", copias.al_apagar).on_click(cx.listener(|yo, _: &ClickEvent, _, cx| {
                    yo.ajustar(|a| a.copias.al_apagar = !a.copias.al_apagar, cx)
                })),
            ))
            .child(fila(
                "Compresión",
                "De 1 (rápida) a 19 (la más pequeña y muy lenta). Con 3 va bien.",
                caja(&nivel, Some(84.), false, window, cx),
            ));
        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .children(self.barra_de_tarea())
            .child(copias_b)
            .child(solas)
            .child(mundos_b)
    }

    fn poner_mundo(&mut self, nombre: &str, cx: &mut Context<Self>) {
        let Some(carpeta) = self.servidor().map(|s| s.carpeta.clone()) else { return };
        if !self.guardar_config(cx) {
            return;
        }
        if let Err(e) = mundos::poner(&carpeta, nombre) {
            self.error(format!("No se ha podido cambiar de mundo: {e}"), cx);
        }
        self.leer_config();
        self.refrescar(cx);
    }

    fn elegir_mundo(&mut self, cx: &mut Context<Self>) {
        let Some(carpeta) = self.servidor().map(|s| s.carpeta.clone()) else { return };
        if !self.guardar_config(cx) {
            return;
        }
        let elige = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Traer este mundo".into()),
        });
        cx.spawn(async move |yo, cx| {
            let Ok(Ok(Some(elegidas))) = elige.await else { return };
            let Some(origen) = elegidas.into_iter().next() else { return };
            let _ = yo.update(cx, |yo, cx| {
                yo.hacer(
                    "Trayendo el mundo",
                    cx,
                    move |progreso| {
                        mundos::importar(&origen, &carpeta, |hecho, total| {
                            progreso(hecho, total);
                            true
                        })
                        .map_err(|e| format!("No se ha podido traer el mundo: {e}"))
                    },
                    |yo, nombre, cx| {
                        yo.leer_config();
                        yo.decir(format!("Mundo «{nombre}» listo: se abre al encender"), VERDE, cx);
                    },
                );
            });
        })
        .detach();
    }
}
