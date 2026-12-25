//! Arranque: con qué se abre el motor. Los comandos del principio, los argumentos, las variables y el formato del mundo.
use crate::{
    campo::Suceso,
    estilo::*,
    panel::{Motor, Panel, Pregunta},
    piezas::*,
};
use gpui::{ClickEvent, Context, Div, FontWeight, Window, div, prelude::*, px};
use majestic_host_nucleo::{equipo, motor, mundos, protocolo::Orden};

/// Las que entiende el motor, para no tener que saberlas.
const NIVELES: [(&str, &str); 4] =
    [("", "Lo normal"), ("warn", "Solo avisos"), ("debug", "Con detalle"), ("trace", "Todo")];
const REGISTRO: &str = "RUST_LOG";

/// `NOMBRE=valor`, con el nombre en letras, números y guiones bajos.
fn variable(texto: &str) -> Option<(String, String)> {
    let (nombre, valor) = texto.trim().split_once('=')?;
    let nombre = nombre.trim();
    let vale = !nombre.is_empty()
        && !nombre.starts_with(|c: char| c.is_ascii_digit())
        && nombre.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    vale.then(|| (nombre.to_string(), valor.trim().to_string()))
}

impl Panel {
    pub(crate) fn pagina_arranque(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(ajustes) = self.ajustes() else { return div() };
        let a = ajustes.arranque.clone();
        let reparto = equipo::reparto(&ajustes.rendimiento, &self.equipo);
        let vivo = self.estado().vivo();
        let programa = motor::localizar(reparto.avx2)
            .and_then(|m| m.ruta.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| motor::archivo(reparto.avx2));
        let mut linea = programa;
        for argumento in &a.argumentos {
            linea.push(' ');
            linea.push_str(argumento);
        }
        if a.actualizar_mundo {
            linea.push_str(" --force-upgrade");
        }
        let variables = std::iter::once(format!("MAJESTIC_HILOS={}", reparto.hilos))
            .chain(std::iter::once(format!("MAJESTIC_HILOS_TERRENO={}", reparto.hilos_terreno)))
            .chain(a.variables.iter().map(|(n, v)| format!("{n}={v}")));
        let variables: Vec<String> = variables.collect();
        let copiada = self.copiado.as_deref() == Some(linea.as_str());
        let copia = linea.clone();
        let mando = bloque(
            "Cómo se abre",
            "El motor es un programa de Windows, no una máquina de Java: no hay -Xmx, ni recolector de basura, ni flags de \
             Aikar que poner. La memoria la coge y la suelta solo.",
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(14.))
                .py(px(11.))
                .rounded(px(4.))
                .bg(ca(0x000000, 0.4))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(4.))
                        .font_family(CONSOLA)
                        .child(div().text_size(px(12.5)).text_color(c(TENUE)).child(variables.join("  ")))
                        .child(div().text_size(px(14.)).text_color(c(TINTA)).child(linea)),
                )
                .child(
                    solo_icono(if copiada { "check" } else { "copiar" }, "arranque-copiar", "Copiar")
                        .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.copiar(copia.clone(), cx))),
                ),
        );

        let anadir = |id: &'static str, cual: &'static str, cx: &mut Context<Self>| {
            con_icono("mas", "Añadir", id, Tono::Secundario, Tam::Chico).on_click(cx.listener(
                move |yo, _: &ClickEvent, _, cx| {
                    let texto = yo.escrito(&format!("arr:{cual}"), cx);
                    yo.campo_arranque(cual, &texto, Suceso::Entra, cx);
                },
            ))
        };
        let renglon = |id: &'static str, i: usize, dice: String, cx: &mut Context<Self>| {
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .py(px(5.))
                .border_t_1()
                .border_color(ca(0xffffff, 0.06))
                .child(texto(13.5, FontWeight::NORMAL, c(TINTA)).font_family(CONSOLA).flex_1().min_w_0().child(dice))
                .child(solo_icono("papelera", (id, i), "Quitar").on_click(cx.listener(
                    move |yo, _: &ClickEvent, _, cx| {
                        yo.ajustar(
                            |a| {
                                let a = &mut a.arranque;
                                match id {
                                    "arr-comando" if i < a.comandos.len() => {
                                        a.comandos.remove(i);
                                    }
                                    "arr-argumento" if i < a.argumentos.len() => {
                                        a.argumentos.remove(i);
                                    }
                                    "arr-variable" => {
                                        if let Some(n) = a.variables.keys().nth(i).cloned() {
                                            a.variables.remove(&n);
                                        }
                                    }
                                    _ => {}
                                }
                            },
                            cx,
                        );
                    },
                )))
        };
        let entrada = |campo: &gpui::Entity<crate::campo::Campo>, boton, window: &Window, cx: &gpui::App| {
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .pb(px(12.))
                .child(caja(campo, None, false, window, cx).font_family(CONSOLA))
                .child(boton)
        };

        let campo = self.campo("arr:comando", |_| String::new(), "gamerule playersSleepingPercentage 50", window, cx);
        let b = anadir("arr-comando-mas", "comando", cx);
        let mut comandos = bloque(
            "Comandos al encender",
            "Se mandan a la consola, en orden, en cuanto el servidor termina de arrancar.",
        )
        .child(entrada(&campo, b, window, cx));
        for (i, comando) in a.comandos.iter().enumerate() {
            comandos = comandos.child(renglon("arr-comando", i, comando.clone(), cx));
        }

        let nivel = a.variables.get(REGISTRO).cloned().unwrap_or_default();
        let registro = opciones("arr-registro", NIVELES.iter().map(|(v, n)| (*n, *v == nivel)), |i, b| {
            b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                yo.ajustar(
                    |a| match NIVELES[i].0 {
                        "" => drop(a.arranque.variables.remove(REGISTRO)),
                        v => drop(a.arranque.variables.insert(REGISTRO.into(), v.into())),
                    },
                    cx,
                );
            }))
        });
        let campo_arg = self.campo("arr:argumento", |_| String::new(), "--argumento", window, cx);
        let campo_var = self.campo("arr:variable", |_| String::new(), "NOMBRE=valor", window, cx);
        let (b_arg, b_var) = (anadir("arr-argumento-mas", "argumento", cx), anadir("arr-variable-mas", "variable", cx));
        let mut avanzado = bloque("Flags y variables", "Para quien sepa lo que busca. Con nada puesto ya va a tope.")
            .child(fila(
                "Lo que cuenta la consola",
                "«Todo» llena el disco y frena el servidor: solo para buscar un fallo.",
                registro,
            ))
            .child(
                div()
                    .pt(px(12.))
                    .child(texto(14.5, FontWeight::MEDIUM, c(TINTA)).pb(px(8.)).child("Argumentos del motor"))
                    .child(entrada(&campo_arg, b_arg, window, cx)),
            );
        for (i, argumento) in a.argumentos.iter().enumerate() {
            avanzado = avanzado.child(renglon("arr-argumento", i, argumento.clone(), cx));
        }
        avanzado = avanzado.child(
            div()
                .pt(px(12.))
                .child(texto(14.5, FontWeight::MEDIUM, c(TINTA)).pb(px(8.)).child("Variables de entorno"))
                .child(entrada(&campo_var, b_var, window, cx)),
        );
        for (i, (nombre, valor)) in a.variables.iter().enumerate() {
            avanzado = avanzado.child(renglon("arr-variable", i, format!("{nombre}={valor}"), cx));
        }

        let formato = self.config().and_then(|c| c.valor("world.chunk.type")).map(|v| v.texto()).unwrap_or_default();
        let formatos = opciones("arr-formato", mundos::FORMATOS.iter().map(|(f, n)| (*n, *f == formato)), |i, b| {
            let (f, puesto) = (mundos::FORMATOS[i].0, mundos::FORMATOS[i].0 == formato);
            b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                if puesto {
                } else if yo.estado().vivo() {
                    yo.error("Apaga antes el servidor: no se puede cambiar el formato con el mundo abierto.", cx);
                } else {
                    yo.pregunta = Some(Pregunta::Formato(f));
                    cx.notify();
                }
            }))
        });
        let mundo = bloque("El mundo en el disco", "")
            .child(fila(
                "Formato",
                "Cambiarlo hace antes una copia y reescribe el mundo. Para llevártelo a otro servidor, Anvil.",
                formatos,
            ))
            .child(fila(
                "Poner al día un mundo antiguo",
                "Al encender la próxima vez, convierte de golpe todos los chunks de una versión anterior. Sin esto se hace \
                 poco a poco, según se visitan.",
                interruptor("arr-al-dia", a.actualizar_mundo).on_click(cx.listener(|yo, _: &ClickEvent, _, cx| {
                    yo.ajustar(|a| a.arranque.actualizar_mundo = !a.arranque.actualizar_mundo, cx);
                })),
            ));
        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .children(self.barra_de_tarea())
            .children(vivo.then(|| aviso("info", AMBAR, "Lo que cambies aquí se nota al reiniciar el servidor.")))
            .child(mando)
            .child(comandos)
            .child(mundo)
            .child(avanzado)
    }

    pub(crate) fn campo_arranque(&mut self, cual: &str, texto: &str, que: Suceso, cx: &mut Context<Self>) {
        let texto = texto.trim();
        if que != Suceso::Entra || texto.is_empty() {
            return;
        }
        match cual {
            "comando" => {
                let comando = texto.trim_start_matches('/').to_string();
                self.ajustar(|a| a.arranque.comandos.push(comando), cx);
            }
            "argumento" => self.ajustar(|a| a.arranque.argumentos.push(texto.to_string()), cx),
            _ => {
                let Some((nombre, valor)) = variable(texto) else {
                    return self.error("Una variable se escribe así: NOMBRE=valor", cx);
                };
                if nombre.to_ascii_uppercase().starts_with("MAJESTIC_") {
                    return self.error("Las MAJESTIC_ las pone Majestic Host: cámbialas en Rendimiento.", cx);
                }
                self.ajustar(|a| drop(a.arranque.variables.insert(nombre, valor)), cx);
            }
        }
        self.escribir(&format!("arr:{cual}"), "", cx);
    }

    /// Pasa el mundo a otro formato, con su copia antes.
    pub(crate) fn cambiar_formato(&mut self, formato: &'static str, cx: &mut Context<Self>) {
        let Some(id) = self.elegido.clone() else { return };
        let Motor::Listo(_) = self.motor else {
            return self.error("Primero hay que bajar el motor: es quien cambia el formato.", cx);
        };
        let Some(motor) = motor::localizar(self.equipo.avx2) else { return };
        if !self.guardar_config(cx) {
            return;
        }
        self.mandar(Orden::Salir);
        self.hacer(
            "Copiando y cambiando el formato del mundo",
            cx,
            move |_| {
                super::preguntas::sin_guardian(&id)?;
                mundos::convertir(&id, formato, &motor.ruta).map_err(|e| format!("No se ha podido cambiar: {e}"))
            },
            |yo, (), cx| {
                yo.leer_config();
                yo.decir("El mundo ya está en el formato nuevo", VERDE, cx);
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_variable_es_nombre_igual_a_valor() {
        assert_eq!(variable(" RUST_LOG = debug "), Some(("RUST_LOG".into(), "debug".into())));
        assert_eq!(variable("A=b=c"), Some(("A".into(), "b=c".into())));
        assert_eq!(variable("VACIA="), Some(("VACIA".into(), String::new())));
        for mala in ["RUST_LOG", "=x", "1A=x", "CON ESPACIO=x", "Ñ=x"] {
            assert_eq!(variable(mala), None, "{mala}");
        }
    }
}
