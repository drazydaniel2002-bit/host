//! Conexión: por qué dirección entra cada uno, y abrir el puerto en el router.
use super::nuevo::con_bedrock;
use crate::{
    estilo::*,
    panel::{Editor, Panel},
    piezas::*,
};
use gpui::{ClickEvent, Context, Div, FontWeight, div, prelude::*, px};
use majestic_host_nucleo::{configuracion::Valor, protocolo::Router};

impl Panel {
    pub(crate) fn pagina_red(&mut self, cx: &mut Context<Self>) -> Div {
        let (java, bedrock) = self.config().map_or((None, None), |c| (c.direccion_java(), c.direccion_bedrock()));
        let router = self.vivo().map(|v| v.router.clone()).unwrap_or_default();
        let abrir = self.ajustes().is_some_and(|a| a.red.abrir_router);
        let encendido = self.estado().encendido();
        let con = |ip: &str, puerto: u16, fabrica: u16| {
            if puerto == fabrica { ip.to_string() } else { format!("{ip}:{puerto}") }
        };
        let mut b =
            bloque("Por dónde se entra", "Copia la que le sirva a cada uno y que la ponga en «Añadir servidor».");
        let mut n = 0;
        let mut direccion = |yo: &Self, quien: &str, ayuda: &str, d: String, cx: &mut Context<Self>| {
            n += 1;
            let copiada = yo.copiado.as_deref() == Some(d.as_str());
            let copiar = d.clone();
            fila(
                quien.to_string(),
                ayuda.to_string(),
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(texto(15., FontWeight::MEDIUM, c(TINTA)).font_family(CONSOLA).child(d))
                    .child(
                        con_icono(
                            if copiada { "check" } else { "copiar" },
                            if copiada { "Copiada" } else { "Copiar" },
                            ("direccion", n as usize),
                            Tono::Secundario,
                            Tam::Chico,
                        )
                        .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.copiar(copiar.clone(), cx))),
                    ),
            )
        };
        if let Some(d) = java {
            b = b.child(direccion(self, "Tú, en este PC", "Java", con("localhost", d.port(), 25565), cx));
            if let Some(ip) = self.ip {
                let ayuda = "Java, conectados a tu mismo router";
                b = b.child(direccion(self, "Los de tu casa", ayuda, con(&ip.to_string(), d.port(), 25565), cx));
            }
            if let Router::Abierto { ip: Some(ip), puerto } = &router {
                b = b.child(direccion(self, "Cualquiera por internet", "Java", con(ip, *puerto, 25565), cx));
            }
        }
        if let Some(d) = bedrock {
            if let Some(ip) = self.ip {
                let ayuda = "Bedrock (móviles y Windows), en tu mismo router: IP y puerto";
                b = b.child(direccion(self, "Los de tu casa", ayuda, format!("{ip}:{}", d.port()), cx));
            }
            if let Router::Abierto { ip: Some(ip), .. } = &router {
                let ayuda = "Bedrock: IP y puerto";
                b = b.child(direccion(self, "Cualquiera por internet", ayuda, format!("{ip}:{}", d.port()), cx));
            }
        }
        if java.is_none() && bedrock.is_none() {
            b = b.child(vacio("sin-red", "No puede entrar nadie", "Java y Bedrock están apagados en Configuración."));
        }
        // Con qué Minecraft se entra.
        let hay_java = java.is_some();
        let mut quien = bloque("Quién puede entrar", "Se cambia cuando quieras: el mundo es el mismo.").child(
            con_bedrock("red-bedrock", bedrock.is_some(), |t| {
                let si = bedrock.is_none();
                t.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.poner_edicion(si, cx)))
            }),
        );
        if bedrock.is_some() {
            quien = quien.child(div().pt(px(14.)).child(aviso(
                "info",
                SUAVE,
                "Los de Bedrock entran al mismo mundo y llevan un punto delante del nombre. Las consolas no \
                 dejan escribir una dirección, así que desde ellas no se puede.",
            )));
        }
        if self.editor.as_ref().is_some_and(|e| e.falta_reiniciar) {
            quien = quien.child(div().pt(px(12.)).child(aviso("reloj", AMBAR, "Se nota al reiniciar el servidor.")));
        }
        let estado = match &router {
            Router::Abierto { ip: Some(ip), .. } => Some(aviso(
                "check",
                VERDE,
                format!("El router ha abierto el puerto. Tu dirección de internet es {ip}."),
            )),
            Router::Abierto { ip: None, .. } => Some(aviso(
                "check",
                VERDE,
                "El router ha abierto el puerto, pero no dice tu dirección de internet. Búscala en una página de «cuál es mi IP».",
            )),
            Router::Pidiendo => Some(aviso("reloj", AMBAR, "Pidiéndole al router que abra el puerto…")),
            Router::Fallo { texto } => Some(aviso("info", ROJO, texto.clone())),
            Router::Sin if abrir && !encendido => {
                Some(aviso("info", SUAVE, "El puerto se abre al encender el servidor y se cierra al apagarlo."))
            }
            Router::Sin => None,
        };
        let internet = bloque(
            "Que entren por internet",
            "Tu router no deja pasar a nadie de fuera hasta que se abre el puerto.",
        )
        .child(fila(
            "Abrir el puerto solo",
            "Se lo pide al router (UPnP) mientras el servidor está encendido. No todos los routers lo permiten.",
            interruptor("router", abrir).on_click(
                cx.listener(|yo, _: &ClickEvent, _, cx| yo.ajustar(|a| a.red.abrir_router = !a.red.abrir_router, cx)),
            ),
        ))
        .children(estado.map(|e| e.mb(px(14.))));
        let ip = self.ip.map_or_else(|| "la IP de este PC".into(), |ip| ip.to_string());
        let mut abre = Vec::new();
        if let Some(d) = java {
            abre.push(format!("el {} en TCP (Java)", d.port()));
        }
        if let Some(d) = bedrock {
            abre.push(format!("el {} en TCP y en UDP (Bedrock necesita los dos)", d.port()));
        }
        if !hay_java && bedrock.is_none() {
            abre.push("el 25565 en TCP".into());
        }
        let mano = [
            "Entra en la página de tu router (suele ser 192.168.1.1) y busca «abrir puertos» o «reenvío de puertos».".to_string(),
            format!("Abre hacia {ip}: {}.", abre.join(" y ")),
            "Si Windows pregunta por el cortafuegos la primera vez que enciendes el servidor, dile que sí.".to_string(),
            "Si aun así no entran, tu compañía puede tener tu línea detrás de CG-NAT: pídeles una IP pública o usa una red \
             como Tailscale o ZeroTier entre vosotros."
                .to_string(),
        ];
        let mut pasos = bloque("Si el router no deja, a mano", "");
        for (i, paso) in mano.into_iter().enumerate() {
            pasos = pasos.child(
                div()
                    .flex()
                    .gap(px(14.))
                    .py(px(8.))
                    .child(texto(14., FontWeight::BOLD, c(LILA)).w(px(14.)).flex_none().child((i + 1).to_string()))
                    .child(
                        texto(14., FontWeight::NORMAL, c(TINTA)).flex_1().min_w_0().line_height(px(21.)).child(paso),
                    ),
            );
        }
        div().flex().flex_col().gap(px(18.)).child(quien).child(b).child(internet).child(pasos)
    }

    /// Java y Bedrock, o solo Java. Se guarda en el momento.
    fn poner_edicion(&mut self, bedrock: bool, cx: &mut Context<Self>) {
        let Some(Editor { config: Ok(config), cambios, .. }) = &mut self.editor else { return };
        // Java se queda siempre: apagarlo es cosa de Configuración.
        for (clave, si) in [
            ("networking.java.enabled", true),
            ("networking.bedrock.enabled", bedrock),
            ("networking.bedrock.nethernet.enabled", true),
        ] {
            if config.poner(clave, Valor::Si(si)).is_ok() {
                cambios.insert(format!("cfg:{clave}"));
            }
        }
        if bedrock && config.valor("networking.bedrock.username_prefix").is_none_or(|v| v.texto().is_empty()) {
            // Sin el punto, alguien de Bedrock se podría llamar como un administrador de Java.
            let _ = config.poner("networking.bedrock.username_prefix", Valor::Texto(".".into()));
            cambios.insert("cfg:networking.bedrock.username_prefix".into());
        }
        self.guardar_config(cx);
    }
}
