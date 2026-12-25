//! Plugins: los que tiene el servidor, y añadir, apagar y quitar.
use crate::{
    estilo::*,
    panel::{Panel, Pregunta},
    piezas::*,
};
use gpui::{ClickEvent, Context, Div, FontWeight, PathPromptOptions, div, prelude::*, px};
use majestic_host_nucleo::plugins::{self, Plugin};

impl Panel {
    pub(crate) fn pagina_plugins(&mut self, cx: &mut Context<Self>) -> Div {
        let lista = self.datos.plugins.clone();
        let vivo = self.estado().vivo();
        let botones = div()
            .flex()
            .gap(px(10.))
            .child(
                con_icono("mas", "Añadir un plugin", "plugin-anadir", Tono::Principal, Tam::Chico)
                    .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.elegir_plugin(cx))),
            )
            .child(con_icono("carpeta", "Abrir la carpeta", "plugin-carpeta", Tono::Secundario, Tam::Chico).on_click(
                cx.listener(|yo, _: &ClickEvent, _, cx| {
                    if let Some(s) = yo.servidor() {
                        let carpeta = plugins::carpeta(&s.carpeta);
                        let _ = std::fs::create_dir_all(&carpeta);
                        cx.open_with_system(&carpeta);
                    }
                }),
            ));
        let mut b = bloque(
            "Plugins",
            "Son los hechos para Pumpkin, el motor de Majestic Host: archivos .wasm y programas del sistema. Los .jar de \
             Paper o Spigot no valen aquí.",
        )
        .child(div().pb(px(14.)).child(botones));
        if lista.is_empty() {
            b = b.child(vacio(
                "pieza",
                "Sin plugins",
                "El servidor funciona igual sin ellos. Añade uno cuando te haga falta.",
            ));
        }
        for (i, p) in lista.into_iter().enumerate() {
            let detalle = if p.nativo {
                format!("{} · Programa del sistema: puede hacer cualquier cosa en tu PC", tamano(p.bytes))
            } else {
                format!("{} · Corre encerrado y pide permiso para lo que necesita", tamano(p.bytes))
            };
            let (cambia, quita) = (p.clone(), p.clone());
            b = b.child(fila(
                p.nombre.clone(),
                detalle,
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(interruptor(("plugin", i), p.activo).on_click(cx.listener(
                        move |yo, _: &ClickEvent, _, cx| {
                            yo.cambiar_plugin(&cambia, cx);
                        },
                    )))
                    .child(solo_icono("papelera", ("plugin-quitar", i), "Quitar").on_click(cx.listener(
                        move |yo, _: &ClickEvent, _, cx| {
                            yo.pregunta = Some(Pregunta::QuitarPlugin(quita.clone()));
                            cx.notify();
                        },
                    ))),
            ));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .children(vivo.then(|| aviso("info", AMBAR, "Los cambios de aquí se notan al reiniciar el servidor.")))
            .child(b)
            .child(
                texto(13.5, FontWeight::NORMAL, c(SUAVE))
                    .line_height(px(20.))
                    .child("Los permisos de cada plugin están en Configuración, en la sección Plugins."),
            )
    }

    fn cambiar_plugin(&mut self, p: &Plugin, cx: &mut Context<Self>) {
        if let Err(e) = plugins::activar(p, !p.activo) {
            // En Windows, un .dll cargado no se puede renombrar.
            let e = if self.estado().vivo() { "apaga antes el servidor".to_string() } else { e.to_string() };
            self.error(format!("No se ha podido cambiar {}: {e}", p.nombre), cx);
        }
        self.refrescar(cx);
    }

    fn elegir_plugin(&mut self, cx: &mut Context<Self>) {
        let Some(carpeta) = self.servidor().map(|s| s.carpeta.clone()) else { return };
        let elige = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Añadir".into()),
        });
        cx.spawn(async move |yo, cx| {
            let Ok(Ok(Some(archivos))) = elige.await else { return };
            let _ = yo.update(cx, |yo, cx| {
                for archivo in &archivos {
                    if let Err(e) = plugins::anadir(&carpeta, archivo) {
                        yo.error(format!("No se ha podido añadir: {e}"), cx);
                    }
                }
                yo.refrescar(cx);
            });
        })
        .detach();
    }
}
