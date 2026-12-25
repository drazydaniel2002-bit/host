//! Crear un servidor: lo justo para jugar ya; lo demás está luego en Configuración.
use super::rendimiento::modos;
use crate::{
    campo::Suceso,
    estilo::*,
    panel::{Pagina, Panel, Pregunta},
    piezas::*,
};
use gpui::{ClickEvent, Context, Div, FontWeight, Window, div, prelude::*, px};
use majestic_host_nucleo::{ajustes::Modo, servidores};

const MODOS: [(&str, &str); 3] = [("Survival", "Supervivencia"), ("Creative", "Creativo"), ("Adventure", "Aventura")];
const DIFICULTADES: [(&str, &str); 4] =
    [("Peaceful", "Pacífico"), ("Easy", "Fácil"), ("Normal", "Normal"), ("Hard", "Difícil")];

pub struct Nuevo {
    modo: usize,
    dificultad: usize,
    cuentas: bool,
    bedrock: bool,
    rendimiento: Modo,
}

impl Panel {
    pub(crate) fn preguntar_nuevo(&mut self, cx: &mut Context<Self>) {
        self.campos.retain(|c, _| !c.starts_with("nuevo:"));
        self.pregunta = Some(Pregunta::Nuevo(Nuevo {
            modo: 0,
            dificultad: 2,
            cuentas: true,
            bedrock: false,
            rendimiento: Modo::default(),
        }));
        cx.notify();
    }

    fn cambiar_nuevo(&mut self, cambio: impl FnOnce(&mut Nuevo), cx: &mut Context<Self>) {
        if let Some(Pregunta::Nuevo(n)) = &mut self.pregunta {
            cambio(n);
            cx.notify();
        }
    }

    /// El formulario y sus botones, que se quedan siempre a la vista.
    pub(crate) fn dibujar_nuevo(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (Div, Div) {
        let Some(Pregunta::Nuevo(n)) = &self.pregunta else { return (div(), div()) };
        let (modo, dificultad, cuentas, bedrock, rendimiento) =
            (n.modo, n.dificultad, n.cuentas, n.bedrock, n.rendimiento);
        let nuevo = !self.campos.contains_key("nuevo:nombre");
        let nombre = self.campo("nuevo:nombre", |_| String::new(), "Mi servidor", window, cx);
        if nuevo {
            window.focus(&gpui::Focusable::focus_handle(nombre.read(cx), cx), cx);
        }
        let semilla = self.campo("nuevo:semilla", |_| String::new(), "Al azar", window, cx);
        let jugadores = self.campo("nuevo:jugadores", |_| "20".into(), "20", window, cx);
        let puerto =
            self.campo("nuevo:puerto", |_| servidores::puerto_para_uno_nuevo().to_string(), "25565", window, cx);
        let modo_c = opciones("nuevo-modo", MODOS.iter().enumerate().map(|(i, (_, n))| (*n, i == modo)), |i, b| {
            b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.cambiar_nuevo(|n| n.modo = i, cx)))
        });
        let dificultad_c = opciones(
            "nuevo-dificultad",
            DIFICULTADES.iter().enumerate().map(|(i, (_, n))| (*n, i == dificultad)),
            |i, b| b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.cambiar_nuevo(|n| n.dificultad = i, cx))),
        );
        let modos = modos(rendimiento, |m, t| {
            t.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.cambiar_nuevo(|n| n.rendimiento = m, cx)))
        });
        let cuerpo = div()
            .flex()
            .flex_col()
            .child(titular(24., c(TINTA)).pb(px(18.)).child("Nuevo servidor"))
            .child(caja(&nombre, None, false, window, cx).flex_none().h(px(44.)).text_size(px(16.)))
            .child(div().pt(px(16.)).pb(px(6.)).child(modos))
            .child(fila("Modo de juego", "", modo_c).border_t_0())
            .child(fila("Dificultad", "", dificultad_c))
            .child(fila("Semilla", "La misma semilla hace el mismo mundo.", caja(&semilla, Some(230.), false, window, cx)))
            .child(fila(
                "Jugadores a la vez",
                "",
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(caja(&jugadores, Some(76.), false, window, cx))
                    .child(texto(14.5, FontWeight::MEDIUM, c(TINTA)).pl(px(16.)).child("Puerto"))
                    .child(caja(&puerto, Some(92.), false, window, cx)),
            ))
            .child(fila(
                "Solo cuentas de Minecraft compradas",
                "Apagado, entra cualquiera con el nombre que quiera: ponle un plugin de contraseñas o una lista blanca.",
                interruptor("nuevo-cuentas", cuentas)
                    .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.cambiar_nuevo(|n| n.cuentas = !n.cuentas, cx))),
            ))
            .child(fila(
                "También Bedrock",
                "Consolas, móviles y Windows, además de Java.",
                interruptor("nuevo-bedrock", bedrock)
                    .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.cambiar_nuevo(|n| n.bedrock = !n.bedrock, cx))),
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
        let puerto = escrito("nuevo:puerto").parse::<u16>().ok().filter(|p| *p > 0);
        let nombre = Some(escrito("nuevo:nombre")).filter(|n| !n.is_empty()).unwrap_or_else(|| "Mi servidor".into());
        let (Some(jugadores), Some(puerto)) = (jugadores, puerto) else {
            return self.error("Los jugadores y el puerto (de 1 a 65535) tienen que ser números.", cx);
        };
        let nuevo = servidores::Nuevo {
            nombre,
            semilla: escrito("nuevo:semilla"),
            modo_juego: MODOS[n.modo].0.into(),
            dificultad: DIFICULTADES[n.dificultad].0.into(),
            jugadores,
            puerto,
            cuentas: n.cuentas,
            bedrock: n.bedrock,
            rendimiento: n.rendimiento,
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
