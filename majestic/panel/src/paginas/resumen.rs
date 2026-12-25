//! Resumen: cómo va el servidor ahora y en los últimos minutos.
use super::columnas;
use crate::{
    estilo::*,
    grafica::{Grafica, grafica},
    panel::{Pagina, Panel},
    piezas::*,
};
use gpui::{ClickEvent, Context, Div, FontWeight, div, prelude::*, px};
use majestic_host_nucleo::protocolo::{Estado, Medida};
use std::time::{SystemTime, UNIX_EPOCH};

/// Lo que enseñan las gráficas: cinco minutos.
const CABEN: usize = 300;

impl Panel {
    pub(crate) fn pagina_resumen(&mut self, cx: &mut Context<Self>) -> Div {
        let estado = self.estado();
        let Estado::Encendido { desde } = estado else { return self.resumen_apagado(&estado, cx) };
        let Some(vivo) = self.vivo() else { return div() };
        let m = vivo.ultima().copied().unwrap_or_default();
        let saca = |f: fn(&Medida) -> f32| -> Vec<f32> {
            let sobran = vivo.medidas.len().saturating_sub(CABEN);
            vivo.medidas.iter().skip(sobran).map(f).collect()
        };
        let mspt = saca(|m| m.mspt);
        let cpu = saca(|m| m.cpu);
        let memoria = saca(|m| (m.memoria >> 20) as f32);
        let gente = saca(|m| m.jugadores as f32);
        let ahora = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let maximo = self
            .config()
            .and_then(|c| c.valor("networking.java.max_players"))
            .map_or_else(String::new, |v| format!(" de {}", v.texto()));
        let (juicio, color) = juicio(&m);
        let total = self.equipo.memoria;

        let grande = |nombre: &'static str, valor: String, detalle: String, g: Div| {
            tarjeta()
                .flex()
                .flex_col()
                .gap(px(4.))
                .px(px(20.))
                .pt(px(16.))
                .pb(px(14.))
                .child(texto(13.5, FontWeight::MEDIUM, c(SUAVE)).child(nombre))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(9.))
                        .child(titular(30., c(TINTA)).line_height(px(36.)).whitespace_nowrap().child(valor))
                        .child(texto(13.5, FontWeight::NORMAL, c(SUAVE)).truncate().child(detalle)),
                )
                .child(g.mt(px(8.)))
        };
        let g_mspt = grafica(
            "g-mspt",
            Grafica {
                valores: mspt,
                caben: CABEN,
                tope_minimo: 10.,
                referencia: Some((50., "50 ms: a partir de aquí va lento")),
                escribir: |v| format!("{} ms", numero(v, if v < 10. { 1 } else { 0 })),
            },
            self.raton("mspt"),
            112.,
        );
        let g_cpu = grafica(
            "g-cpu",
            Grafica {
                valores: cpu,
                caben: CABEN,
                tope_minimo: 25.,
                referencia: None,
                escribir: |v| format!("{} %", numero(v, 0)),
            },
            self.raton("cpu"),
            112.,
        );
        let g_memoria = grafica(
            "g-memoria",
            Grafica {
                valores: memoria,
                caben: CABEN,
                tope_minimo: 200.,
                referencia: None,
                escribir: |v| tamano((v as u64) << 20),
            },
            self.raton("memoria"),
            112.,
        );
        let g_gente = grafica(
            "g-gente",
            Grafica { valores: gente, caben: CABEN, tope_minimo: 5., referencia: None, escribir: |v| numero(v, 0) },
            self.raton("gente"),
            112.,
        );
        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(punto(color))
                    .child(texto(15.5, FontWeight::SEMIBOLD, c(TINTA)).child(juicio))
                    .child(texto(14., FontWeight::NORMAL, c(SUAVE)).child(format!(
                        "Lleva {} encendido · {} chunks cargados · {} entidades",
                        duracion(ahora.saturating_sub(desde)),
                        m.chunks,
                        m.entidades
                    ))),
            )
            .child(columnas(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .child(grande(
                        "Tiempo por tick",
                        format!("{} ms", numero(m.mspt, 1)),
                        format!("{} TPS · el peor, {} ms", numero(m.tps, 1), numero(m.mspt_max, 0)),
                        g_mspt,
                    ))
                    .child(grande(
                        "Memoria del servidor",
                        tamano(m.memoria),
                        format!("de {} que tiene el PC", tamano(total)),
                        g_memoria,
                    )),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .child(grande(
                        "Procesador",
                        format!("{} %", numero(m.cpu, 0)),
                        format!("de los {} hilos del PC", self.equipo.hilos),
                        g_cpu,
                    ))
                    .child(grande("Jugadores", format!("{}{maximo}", m.jugadores), String::new(), g_gente)),
            ))
    }

    fn resumen_apagado(&mut self, estado: &Estado, cx: &mut Context<Self>) -> Div {
        let mut d = div().flex().flex_col().gap(px(18.));
        if let Estado::Caido { motivo, reintento_s } = estado {
            let sigue = if *reintento_s > 0 {
                format!(" Vuelve a encenderse en {reintento_s} s.")
            } else {
                " Mira la consola: las últimas líneas suelen decir por qué.".into()
            };
            d = d.child(aviso("info", ROJO, format!("{motivo}.{sigue}")));
        }
        let (Some(ajustes), Some(config)) = (self.ajustes(), self.config()) else { return d };
        let reparto = majestic_host_nucleo::equipo::reparto(&ajustes.rendimiento, &self.equipo);
        let dice = |clave: &str| {
            let valor = config.valor(clave)?;
            Some(majestic_host_nucleo::configuracion::opcion(clave)?.mostrar(&valor))
        };
        let copia = self.datos.copias.first().map_or_else(
            || "Todavía ninguna".to_string(),
            |x| format!("{} ({})", x.cuando.get(..16).unwrap_or(&x.cuando), tamano(x.bytes)),
        );
        let mundo = self
            .datos
            .mundos
            .iter()
            .find(|m| m.puesto)
            .map_or_else(|| "Se crea al encender".to_string(), |m| format!("{} ({})", m.nombre, tamano(m.bytes)));
        let activos = self.datos.plugins.iter().filter(|(p, ..)| p.activo).count();
        let plugins = match self.sin_decidir().count() {
            0 => activos.to_string(),
            n => format!("{activos} ({n} sin decidir)"),
        };
        let datos: [(&str, String, Pagina); 8] = [
            ("Modo de juego", dice("default_gamemode").unwrap_or_default(), Pagina::Configuracion),
            ("Dificultad", dice("default_difficulty").unwrap_or_default(), Pagina::Configuracion),
            ("Jugadores como mucho", dice("networking.java.max_players").unwrap_or_default(), Pagina::Configuracion),
            ("Distancia de visión", dice("networking.java.view_distance").unwrap_or_default(), Pagina::Configuracion),
            ("Lo que usa del PC", format!("{} de {} hilos", reparto.hilos, self.equipo.hilos), Pagina::Rendimiento),
            ("Mundo", mundo, Pagina::Mundo),
            ("Última copia", copia, Pagina::Mundo),
            ("Plugins", plugins, Pagina::Plugins),
        ];
        let mut b = tarjeta().flex().flex_col().px(px(10.)).py(px(8.));
        for (i, (nombre, valor, pagina)) in datos.into_iter().enumerate() {
            b = b.child(
                div()
                    .id(("dato", i))
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .px(px(14.))
                    .py(px(13.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(0xffffff, 0.04)))
                    .when(i > 0, |d| d.border_t_1().border_color(ca(0xffffff, 0.05)))
                    .child(texto(14.5, FontWeight::NORMAL, c(SUAVE)).w(px(210.)).flex_none().child(nombre))
                    .child(texto(14.5, FontWeight::MEDIUM, c(TINTA)).flex_1().min_w_0().truncate().child(valor))
                    .child(icono("chevron", 14., c(TENUE)))
                    .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.ir(pagina, cx))),
            );
        }
        d.child(b)
    }
}

/// Lo que importa de las medidas, en una frase.
fn juicio(m: &Medida) -> (&'static str, u32) {
    if m.cuando == 0 {
        ("Midiendo…", TENUE)
    } else if m.tps < 15. || m.mspt > 50. {
        ("Va lento: el PC no da para lo que se le pide", ROJO)
    } else if m.tps < 19. || m.mspt_p95 > 45. {
        ("Va justo: hay tirones de vez en cuando", AMBAR)
    } else {
        ("Va fluido", VERDE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_juicio_mira_los_ticks_y_no_solo_la_media() {
        let m = |tps, mspt, mspt_p95| Medida { cuando: 1, tps, mspt, mspt_p95, ..Medida::default() };
        assert_eq!(juicio(&m(20., 4., 9.)).1, VERDE);
        assert_eq!(juicio(&m(20., 20., 48.)).1, AMBAR);
        assert_eq!(juicio(&m(12., 80., 90.)).1, ROJO);
        assert_eq!(juicio(&Medida::default()).1, TENUE);
    }
}
