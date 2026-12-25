//! Jugadores: quién está dentro, y las listas de administradores, lista blanca y vetados.
use super::columnas;
use crate::{campo::Suceso, estilo::*, panel::Panel, piezas::*};
use gpui::{ClickEvent, Context, Div, FontWeight, Window, div, prelude::*, px};
use majestic_host_nucleo::{
    jugadores::{self, Apuntado, Lista, nombre_valido},
    protocolo::Jugador,
};
use std::time::Duration;

const LISTAS: [(Lista, &str, &str); 3] = [
    (Lista::Administradores, "Administradores", "Pueden usar todos los comandos dentro del juego."),
    (Lista::Blanca, "Lista blanca", "Con ella activada, solo entran estos (y los administradores)."),
    (Lista::Vetados, "Vetados", "No pueden entrar."),
];

/// El modo de juego como lo dice el motor.
fn modo(m: &str) -> &str {
    match m.to_ascii_lowercase().as_str() {
        "survival" => "Supervivencia",
        "creative" => "Creativo",
        "adventure" => "Aventura",
        "spectator" => "Espectador",
        _ => m,
    }
}

fn mundo(m: &str) -> &str {
    match m {
        "minecraft:overworld" => "Overworld",
        "minecraft:the_nether" => "Nether",
        "minecraft:the_end" => "End",
        _ => m,
    }
}

impl Panel {
    fn lista(&self, cual: Lista) -> &[Apuntado] {
        match cual {
            Lista::Administradores => &self.datos.administradores,
            Lista::Blanca => &self.datos.blanca,
            Lista::Vetados => &self.datos.vetados,
        }
    }

    pub(crate) fn pagina_jugadores(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let encendido = self.estado().encendido();
        let dentro = self.vivo().map(|v| v.jugadores.clone()).unwrap_or_default();
        let mut gente = bloque(
            &match dentro.len() {
                0 => "Conectados ahora".to_string(),
                n => format!("Conectados ahora: {n}"),
            },
            "",
        );
        if dentro.is_empty() {
            gente = gente.child(if encendido {
                vacio(
                    "usuario",
                    "Todavía no ha entrado nadie",
                    "Pásales la dirección de arriba. Si no les deja entrar, mira la página Conexión.",
                )
            } else {
                vacio("usuario", "El servidor está apagado", "Cuando esté encendido, aquí sale quién ha entrado.")
            });
        }
        for (i, j) in dentro.iter().enumerate() {
            gente = gente.child(self.jugador(i, j, cx));
        }
        let cual = self.lista_de;
        let (_, nombre, ayuda) = LISTAS.iter().copied().find(|(l, ..)| *l == cual).unwrap_or(LISTAS[0]);
        let pestanas = opciones("lista", LISTAS.iter().map(|(l, n, _)| (*n, *l == cual)), |i, b| {
            b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                yo.lista_de = LISTAS[i].0;
                cx.notify();
            }))
        });
        let campo = self.campo("jug:nombre", |_| String::new(), "Nombre del jugador", window, cx);
        let escrito = self.escrito("jug:nombre", cx);
        let vale = encendido && nombre_valido(escrito.trim());
        let anadir = con_icono("mas", "Añadir", "jug-anadir", Tono::Principal, Tam::Chico);
        let mut lista = bloque(nombre, ayuda).child(div().flex().pb(px(14.)).child(pestanas)).child(
            div().flex().items_center().gap(px(10.)).pb(px(12.)).child(caja(&campo, None, false, window, cx)).child(
                if vale {
                    anadir.on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.apuntar_jugador(cx)))
                } else {
                    apagado(anadir)
                },
            ),
        );
        if !encendido {
            lista = lista.child(
                texto(13.5, FontWeight::NORMAL, c(SUAVE))
                    .pb(px(12.))
                    .child("Para añadir a alguien, enciende el servidor. Quitar se puede siempre."),
            );
        }
        let apuntados = self.lista(cual).to_vec();
        if apuntados.is_empty() {
            lista =
                lista.child(texto(14., FontWeight::NORMAL, c(TENUE)).py(px(12.)).child("No hay nadie en esta lista."));
        }
        for (i, a) in apuntados.into_iter().enumerate() {
            let detalle = match cual {
                Lista::Administradores if !a.detalle.is_empty() => format!("Nivel {}", a.detalle),
                _ => a.detalle.clone(),
            };
            let quitar = a.clone();
            lista = lista.child(fila(
                a.nombre.clone(),
                detalle,
                con_icono("papelera", "Quitar", ("jug-quitar", i), Tono::Secundario, Tam::Chico)
                    .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.quitar_jugador(cual, &quitar, cx))),
            ));
        }
        columnas(gente, lista)
    }

    fn jugador(&self, i: usize, j: &Jugador, cx: &mut Context<Self>) -> Div {
        let es_admin = self.datos.administradores.iter().any(|a| a.uuid == j.uuid);
        let orden = |lista: Lista, anadir: bool| lista.comando(anadir, &j.nombre);
        let expulsar = nombre_valido(&j.nombre).then(|| format!("kick {}", j.nombre));
        let botones: [(&'static str, &'static str, Option<String>); 3] = [
            (
                "escudo",
                if es_admin { "Quitarle el mando" } else { "Hacerlo administrador" },
                orden(Lista::Administradores, !es_admin),
            ),
            ("subir", "Expulsar (puede volver a entrar)", expulsar),
            ("cerrar", "Vetar (no puede volver a entrar)", orden(Lista::Vetados, true)),
        ];
        let mut acciones = div().flex().gap(px(4.));
        for (k, (dibujo, dice, comando)) in botones.into_iter().enumerate() {
            let Some(comando) = comando else { continue };
            acciones = acciones.child(solo_icono(dibujo, ("jug-accion", i * 4 + k), dice).on_click(cx.listener(
                move |yo, _: &ClickEvent, _, cx| {
                    yo.comando(comando.clone(), cx);
                    yo.refrescar_luego(cx);
                },
            )));
        }
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .py(px(11.))
            .border_t_1()
            .border_color(ca(0xffffff, 0.06))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(36.))
                    .rounded(px(4.))
                    .bg(ca(0xffffff, 0.07))
                    .child(
                        titular(16., c(TINTA)).child(j.nombre.chars().next().unwrap_or('?').to_uppercase().to_string()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(texto(14.5, FontWeight::SEMIBOLD, c(TINTA)).truncate().child(j.nombre.clone()))
                            .children(es_admin.then(|| icono("escudo", 14., c(VIOLETA))))
                            .children(j.bedrock.then(|| texto(12., FontWeight::MEDIUM, c(SUAVE)).child("Bedrock"))),
                    )
                    .child(texto(13., FontWeight::NORMAL, c(SUAVE)).truncate().child(format!(
                        "{} ms · {} · {}",
                        j.ping,
                        mundo(&j.mundo),
                        modo(&j.modo)
                    ))),
            )
            .child(acciones)
    }

    /// El motor escribe sus listas un momento después de obedecer.
    fn refrescar_luego(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |yo, cx| {
            for _ in 0..3 {
                cx.background_executor().timer(Duration::from_millis(700)).await;
                if yo.update(cx, |yo, cx| yo.refrescar(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn campo_jugadores(&mut self, _: &str, que: Suceso, cx: &mut Context<Self>) {
        if que == Suceso::Entra {
            self.apuntar_jugador(cx);
        }
    }

    fn apuntar_jugador(&mut self, cx: &mut Context<Self>) {
        let nombre = self.escrito("jug:nombre", cx);
        match self.lista_de.comando(true, nombre.trim()) {
            Some(comando) if self.estado().encendido() => {
                self.comando(comando, cx);
                self.escribir("jug:nombre", "", cx);
                self.refrescar_luego(cx);
            }
            Some(_) => self.error("Para añadir a alguien, enciende el servidor.", cx),
            None => self.error("Ese nombre no vale: letras, números y _.", cx),
        }
    }

    fn quitar_jugador(&mut self, lista: Lista, quien: &Apuntado, cx: &mut Context<Self>) {
        if self.estado().encendido() {
            match lista.comando(false, &quien.nombre) {
                Some(comando) => self.comando(comando, cx),
                None => self.error("El servidor no entiende ese nombre: apágalo y quítalo entonces.", cx),
            }
            return self.refrescar_luego(cx);
        }
        // Mientras arranca o se apaga, el motor escribe estos mismos archivos.
        if self.estado().vivo() {
            return self.error("Espera a que termine de encenderse o de apagarse.", cx);
        }
        let Some(carpeta) = self.servidor().map(|s| s.carpeta.clone()) else { return };
        if let Err(e) = jugadores::quitar(&carpeta, lista, &quien.uuid) {
            self.error(format!("No se ha podido quitar: {e}"), cx);
        }
        self.refrescar(cx);
    }
}
