//! Plugins: los que tiene el servidor, qué pide cada uno, y la tienda para traer más.
use crate::{
    campo::Suceso as DeCampo,
    estilo::*,
    panel::{Motor, Panel, Pregunta},
    piezas::*,
};
use gpui::{ClickEvent, Context, Div, FontWeight, PathPromptOptions, Window, div, prelude::*, px};
use majestic_host_nucleo::{
    motor,
    plugins::{self, Ficha, Plugin, Situacion},
    puente,
    tienda::{self, DeTienda, Vale},
};
use std::collections::BTreeSet;

/// Lo que se ve de la tienda de una vez: más no se lee.
const TANDA: usize = 30;
const FILTROS: [&str; 3] = ["Los que valen", "Gratis", "Todos"];

/// Lo que se le puede dejar al Java del puente, en MB.
const MEMORIAS: [(u32, &str); 5] = [(768, "768 MB"), (1024, "1 GB"), (1536, "1,5 GB"), (2048, "2 GB"), (4096, "4 GB")];

/// Qué se mira en la página.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Parte {
    #[default]
    Instalados,
    Tienda,
    Paper,
}

/// La página de plugins, y la tienda mientras se mira.
#[derive(Default)]
pub struct Tienda {
    parte: Parte,
    /// `None`: aún no ha llegado.
    lista: Option<Result<Vec<DeTienda>, String>>,
    buscar: String,
    filtro: usize,
    clase: Option<String>,
    caben: usize,
}

/// Lo que se decide de un plugin que pide permisos.
#[derive(Clone)]
pub struct Decidir {
    plugin: Plugin,
    ficha: Ficha,
    si: BTreeSet<String>,
    /// Al acabar de decidir, encender el servidor.
    encender: bool,
}

/// Un plugin con lo que se sabe de él.
pub type Conocido = (Plugin, Option<Ficha>, Situacion);

fn clase_en_claro(clase: &str) -> &str {
    match clase {
        "Utilities" => "Utilidades",
        "Admin Tools" => "Administrar",
        "World Management" => "Mundos",
        "Fun" => "Diversión",
        "Economy" => "Economía",
        "Chat" => "Chat",
        "Other" => "Otros",
        otra => otra,
    }
}

impl Panel {
    /// Le pregunta al motor por los plugins que aún no conoce.
    pub(crate) fn conocer_plugins(&mut self, cx: &mut Context<Self>) {
        let sin_mirar = self.datos.plugins.iter().any(|(_, _, s)| *s == Situacion::SinMirar);
        if !sin_mirar || self.conociendo || !matches!(self.motor, Motor::Listo(_)) {
            return;
        }
        let Some((id, carpeta)) = self.servidor().map(|s| (s.id.clone(), s.carpeta.clone())) else { return };
        let Some(motor) = motor::localizar(self.equipo.avx2) else { return };
        self.conociendo = true;
        let mira = cx.background_spawn(async move {
            plugins::describir(&carpeta, &motor.ruta).map(|()| plugins::mirar(&carpeta)).map_err(|e| e.to_string())
        });
        cx.spawn(async move |yo, cx| {
            let visto = mira.await;
            let _ = yo.update(cx, |yo, cx| {
                yo.conociendo = false;
                if yo.elegido.as_ref() == Some(&id) {
                    match visto {
                        Ok(lista) => {
                            yo.datos.plugins = lista;
                            yo.decidir_siguiente(false, cx);
                        }
                        Err(e) => yo.error(format!("No se sabe qué piden los plugins: {e}"), cx),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Los que no cargarán porque nadie ha decidido qué se les deja hacer.
    pub(crate) fn sin_decidir(&self) -> impl Iterator<Item = &Conocido> {
        self.datos.plugins.iter().filter(|(p, _, s)| p.activo && matches!(s, Situacion::FaltaDecidir(_)))
    }

    /// Pregunta por el siguiente sin decidir. Devuelve si había alguno.
    pub(crate) fn decidir_siguiente(&mut self, encender: bool, cx: &mut Context<Self>) -> bool {
        if self.pregunta.is_some() {
            return true;
        }
        let siguiente = self.sin_decidir().find_map(|(p, f, _)| f.clone().map(|f| (p.clone(), f)));
        let Some((plugin, ficha)) = siguiente else { return false };
        self.preguntar_permisos(plugin, ficha, encender, cx);
        true
    }

    fn preguntar_permisos(&mut self, plugin: Plugin, ficha: Ficha, encender: bool, cx: &mut Context<Self>) {
        let Some(carpeta) = self.servidor().map(|s| s.carpeta.clone()) else { return };
        let antes = plugins::concedidos(&carpeta, &plugin);
        // Lo que no puede hacer daño va puesto; lo demás lo marca quien decide.
        let si = ficha.permisos.iter().filter(|p| antes.contains(p) || !plugins::permiso(p).1).cloned().collect();
        self.pregunta = Some(Pregunta::Permisos(Decidir { plugin, ficha, si, encender }));
        cx.notify();
    }

    pub(crate) fn dibujar_permisos(&self, d: &Decidir, cx: &mut Context<Self>) -> (Div, Div) {
        let autores = d.ficha.autores.join(", ");
        let de = if autores.is_empty() { String::new() } else { format!(" de {autores}") };
        let mut cuerpo = div()
            .flex()
            .flex_col()
            .child(titular(21., c(TINTA)).child(format!("¿Qué puede hacer {}?", d.ficha.nombre)))
            .child(texto(14., FontWeight::NORMAL, c(SUAVE)).pt(px(12.)).line_height(px(21.)).child(format!(
                "{} {}{de}. {}",
                d.ficha.nombre,
                d.ficha.version,
                if d.ficha.firmado {
                    "Viene firmado por la tienda: nadie lo ha cambiado por el camino."
                } else {
                    "No está firmado: asegúrate de que sabes de dónde ha salido."
                }
            )))
            .child(texto(14., FontWeight::NORMAL, c(SUAVE)).py(px(12.)).line_height(px(21.)).child(
                "Corre encerrado: solo puede hacer lo que marques aquí. Si le niegas algo que necesita, esa parte no le \
                 funcionará.",
            ));
        for (i, permiso) in d.ficha.permisos.iter().filter(|p| *p != "network.loopback").enumerate() {
            let (dice, ojo) = plugins::permiso(permiso);
            let p = permiso.clone();
            let ayuda =
                if ojo { format!("{permiso} · Piénsalo antes: es un permiso con poder") } else { permiso.clone() };
            cuerpo = cuerpo.child(fila_de(
                dice,
                ayuda,
                if ojo { AMBAR } else { TENUE },
                false,
                interruptor(("permiso", i), d.si.contains(permiso)).on_click(cx.listener(
                    move |yo, _: &ClickEvent, _, cx| {
                        if let Some(Pregunta::Permisos(d)) = &mut yo.pregunta
                            && !d.si.remove(&p)
                        {
                            d.si.insert(p.clone());
                        }
                        cx.notify();
                    },
                )),
            ));
        }
        let pie = div()
            .child(
                boton("permisos-no", Tono::Secundario, Tam::Normal)
                    .child("No cargarlo")
                    .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.decidir_plugin(false, cx))),
            )
            .child(
                con_icono(
                    "check",
                    if d.encender { "Permitir y encender" } else { "Permitir lo marcado" },
                    "permisos-si",
                    Tono::Principal,
                    Tam::Normal,
                )
                .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.decidir_plugin(true, cx))),
            );
        (cuerpo, pie)
    }

    fn decidir_plugin(&mut self, cargar: bool, cx: &mut Context<Self>) {
        let Some(Pregunta::Permisos(d)) = self.pregunta.take() else { return };
        let Some(carpeta) = self.servidor().map(|s| s.carpeta.clone()) else { return };
        let si: Vec<String> = d.si.iter().cloned().collect();
        if let Err(e) = plugins::decidir(&carpeta, &d.plugin, &si, cargar) {
            return self.error(format!("No se ha podido guardar la decisión: {e}"), cx);
        }
        self.datos.plugins = plugins::mirar(&carpeta);
        if !self.decidir_siguiente(d.encender, cx) {
            if d.encender {
                self.encender_elegido(cx);
            } else if self.estado().vivo() {
                self.decir("Se nota al reiniciar el servidor", AMBAR, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn pagina_plugins(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let vivo = self.estado().vivo();
        let parte = self.tienda.parte;
        let partes = [
            (Parte::Instalados, format!("Instalados ({})", self.datos.plugins.len())),
            (Parte::Tienda, "Tienda".to_string()),
            (Parte::Paper, "Los de Paper (.jar)".to_string()),
        ];
        let cual = opciones("plugins-cual", partes.iter().map(|(p, n)| (n.as_str(), *p == parte)), |i, b| {
            let p = partes[i].0;
            b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                yo.tienda.parte = p;
                if p == Parte::Tienda {
                    yo.abrir_tienda(cx);
                }
                cx.notify();
            }))
        });
        let carpeta = con_icono("carpeta", "Abrir la carpeta", "plugin-carpeta", Tono::Secundario, Tam::Chico);
        let barra = div().flex().items_center().justify_between().gap(px(12.)).child(cual).child(
            div()
                .flex()
                .gap(px(10.))
                .child(
                    con_icono("mas", "Añadir desde un archivo", "plugin-anadir", Tono::Secundario, Tam::Chico)
                        .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.elegir_plugin(cx))),
                )
                .child(carpeta.on_click(cx.listener(|yo, _: &ClickEvent, _, cx| {
                    if let Some(s) = yo.servidor() {
                        let carpeta = match yo.tienda.parte {
                            Parte::Paper => puente::carpeta(&s.carpeta),
                            _ => plugins::carpeta(&s.carpeta),
                        };
                        let _ = std::fs::create_dir_all(&carpeta);
                        cx.open_with_system(&carpeta);
                    }
                }))),
        );
        let pagina = div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(barra)
            .children(self.barra_de_tarea())
            .children(vivo.then(|| aviso("info", AMBAR, "Los cambios de aquí se notan al reiniciar el servidor.")));
        pagina.child(match parte {
            Parte::Instalados => self.instalados(cx),
            Parte::Tienda => self.dibujar_tienda(window, cx),
            Parte::Paper => self.dibujar_puente(cx),
        })
    }

    /// Los `.jar` de Paper y Spigot, con el puente que los hace funcionar.
    fn dibujar_puente(&mut self, cx: &mut Context<Self>) -> Div {
        let e = self.datos.puente.clone();
        let cabeza = bloque(
            "Plugins de Paper, Spigot y Bukkit",
            "Este motor no es de Java: para usar un .jar hace falta un puente que abre \
             un Paper de verdad por dentro y le cuenta lo que pasa en tu servidor.",
        );
        let poner = |dice: &'static str, tono| {
            con_icono("descargar", dice, "puente-poner", tono, Tam::Chico)
                .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.poner_puente(cx)))
        };
        if !e.puesto {
            let cosas = [
                (
                    "check",
                    VERDE,
                    "LuckPerms y EssentialsX cargan y responden. Muchos otros también, sobre todo los que no tocan \
                 el motor por dentro.",
                ),
                (
                    "info",
                    AMBAR,
                    "Gasta: el servidor pasa de unos 40 MB a más de 1 GB, y los .jar tardan unos 20 segundos en \
                 estar listos después de encender.",
                ),
                (
                    "info",
                    AMBAR,
                    "Es experimental: hay cosas de Paper que aún no hace. WorldGuard, los que cambian el mundo por \
                 dentro o los de NMS pueden fallar. Haz una copia antes.",
                ),
                (
                    "info",
                    SUAVE,
                    "Si hay uno igual en la Tienda, usa ese: va encerrado, no necesita Java y no gasta casi nada.",
                ),
            ];
            return cabeza
                .child(div().flex().flex_col().gap(px(11.)).py(px(6.)).children(cosas.into_iter().map(
                    |(dibujo, color, dice)| {
                        div().flex().gap(px(11.)).child(icono(dibujo, 16., c(color)).mt(px(2.))).child(
                            texto(14., FontWeight::NORMAL, c(SUAVE))
                                .flex_1()
                                .min_w_0()
                                .line_height(px(20.))
                                .child(dice),
                        )
                    },
                )))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(14.))
                        .pt(px(14.))
                        .child(poner("Poner el puente", Tono::Principal))
                        .child(texto(13., FontWeight::NORMAL, c(TENUE)).child(if e.java {
                            "Baja unos 20 MB, y Paper (unos 60) la primera vez que enciendas."
                        } else {
                            "Baja unos 80 MB con su Java, y Paper (unos 60) la primera vez que enciendas."
                        })),
                );
        }
        let memoria = opciones("puente-memoria", MEMORIAS.iter().map(|(n, d)| (*d, *n == e.memoria)), |i, b| {
            b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                let Some(carpeta) = yo.servidor().map(|s| s.carpeta.clone()) else { return };
                if let Err(e) = puente::poner_memoria(&carpeta, MEMORIAS[i].0) {
                    yo.error(format!("No se ha podido cambiar: {e}"), cx);
                }
                yo.refrescar(cx);
            }))
        });
        let mut b = cabeza
            .child(fila(
                "Memoria para Java",
                "La de los .jar, nada más: el motor coge la suya aparte. Con 1 GB van bien unos cuantos.",
                memoria,
            ))
            .child(fila(
                "El puente",
                if e.java {
                    "Puesto. Tras actualizar el motor, bájalo otra vez: los dos van a la par."
                } else {
                    "Le falta su Java: bájalo otra vez."
                },
                div()
                    .flex()
                    .gap(px(10.))
                    .child(poner("Bajarlo otra vez", if e.java { Tono::Secundario } else { Tono::Principal }))
                    .child(con_icono("papelera", "Quitarlo", "puente-quitar", Tono::Secundario, Tam::Chico).on_click(
                        cx.listener(|yo, _: &ClickEvent, _, cx| {
                            let Some(carpeta) = yo.servidor().map(|s| s.carpeta.clone()) else { return };
                            if let Err(e) = puente::quitar(&carpeta) {
                                let e =
                                    if yo.estado().vivo() { "apaga antes el servidor".into() } else { e.to_string() };
                                yo.error(format!("No se ha podido quitar: {e}"), cx);
                            }
                            yo.refrescar(cx);
                        }),
                    )),
            ))
            .child(fila(
                "Dónde encontrarlos",
                "Que sean para la versión 26.3 de Paper, que es la que abre el puente.",
                div()
                    .flex()
                    .gap(px(10.))
                    .child(
                        con_icono("externo", "Hangar", "puente-hangar", Tono::Secundario, Tam::Chico)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.open_url("https://hangar.papermc.io"))),
                    )
                    .child(
                        con_icono("externo", "Modrinth", "puente-modrinth", Tono::Secundario, Tam::Chico).on_click(
                            cx.listener(|_, _: &ClickEvent, _, cx| cx.open_url("https://modrinth.com/plugins")),
                        ),
                    ),
            ));
        if self.datos.jars.is_empty() {
            b = b.child(vacio(
                "pieza",
                "Ningún .jar todavía",
                "Añádelos con «Añadir desde un archivo». Sus carpetas de configuración salen en Archivos al encender.",
            ));
        }
        for (i, p) in self.datos.jars.clone().into_iter().enumerate() {
            let (cambia, quita) = (p.clone(), p.clone());
            b = b.child(fila_de(
                p.nombre.clone(),
                format!("{} · Programa de Java: puede leer y cambiar lo que quiera en tu PC", tamano(p.bytes)),
                TENUE,
                false,
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        interruptor(("jar", i), p.activo)
                            .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.cambiar_plugin(&cambia, cx))),
                    )
                    .child(solo_icono("papelera", ("jar-quitar", i), "Quitar").on_click(cx.listener(
                        move |yo, _: &ClickEvent, _, cx| {
                            yo.pregunta = Some(Pregunta::QuitarPlugin(quita.clone()));
                            cx.notify();
                        },
                    ))),
            ));
        }
        b
    }

    fn poner_puente(&mut self, cx: &mut Context<Self>) {
        let Some(carpeta) = self.servidor().map(|s| s.carpeta.clone()) else { return };
        if self.estado().vivo() {
            return self.error("Apaga antes el servidor: con él encendido el puente no se puede cambiar.", cx);
        }
        self.hacer(
            "Bajando el puente de Paper",
            cx,
            move |lleva| {
                puente::poner(&carpeta, |hecho, total| {
                    lleva(hecho, total);
                    true
                })
            },
            |yo, (), cx| yo.decir("Puente puesto: ya puedes añadir tus .jar", VERDE, cx),
        );
    }

    fn instalados(&mut self, cx: &mut Context<Self>) -> Div {
        let lista = self.datos.plugins.clone();
        let mut b = bloque(
            "Plugins de este servidor",
            "Los propios (.wasm) corren encerrados, en la lengua que sea: Rust, Java, C#, Python… Para los .jar de \
             Paper o Spigot, mira su pestaña.",
        );
        if self.conociendo {
            b = b.child(aviso("reloj", AMBAR, "Preguntándole al motor qué es cada plugin…").mb(px(12.)));
        }
        if lista.is_empty() {
            b = b.child(vacio(
                "pieza",
                "Sin plugins",
                "El servidor funciona igual sin ellos. En la Tienda hay permisos, protección, economía, chat…",
            ));
        }
        for (i, (p, ficha, situacion)) in lista.into_iter().enumerate() {
            let nombre = ficha.as_ref().map_or_else(|| p.nombre.clone(), |f| format!("{} {}", f.nombre, f.version));
            let (detalle, color) = match (&situacion, &ficha) {
                (Situacion::Nativo, _) => (
                    "Programa del sistema: puede hacer cualquier cosa en tu PC. Solo si te fías de quien lo hizo."
                        .into(),
                    AMBAR,
                ),
                (Situacion::NoVale(e), _) => (format!("No carga: {}", en_claro(e)), ROJO),
                (Situacion::SinMirar, _) => (p.nombre.clone(), SUAVE),
                (Situacion::Rechazado, _) => ("Decidiste no cargarlo".into(), TENUE),
                (Situacion::FaltaDecidir(_), _) => ("No carga hasta que decidas qué se le permite".into(), AMBAR),
                (Situacion::Listo, Some(f)) if !f.descripcion.is_empty() => (f.descripcion.clone(), SUAVE),
                (Situacion::Listo, _) => (p.nombre.clone(), SUAVE),
            };
            let (cambia, quita, olvida) = (p.clone(), p.clone(), p.clone());
            let pide = ficha.filter(|f| f.permisos.iter().any(|x| x != "network.loopback"));
            let falta = matches!(situacion, Situacion::FaltaDecidir(_));
            b = b.child(fila_de(
                nombre,
                detalle,
                color,
                false,
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .children(pide.map(|f| {
                        let p = p.clone();
                        con_icono(
                            "escudo",
                            if falta { "Decidir" } else { "Permisos" },
                            ("plugin-permisos", i),
                            if falta { Tono::Principal } else { Tono::Secundario },
                            Tam::Chico,
                        )
                        .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                            yo.preguntar_permisos(p.clone(), f.clone(), false, cx);
                        }))
                    }))
                    .children(matches!(situacion, Situacion::NoVale(_)).then(|| {
                        solo_icono("girar", ("plugin-otra", i), "Volver a mirarlo").on_click(cx.listener(
                            move |yo, _: &ClickEvent, _, cx| {
                                if let Some(s) = yo.servidor() {
                                    let _ = plugins::olvidar(&s.carpeta, &olvida);
                                }
                                yo.refrescar(cx);
                            },
                        ))
                    }))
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
        b
    }

    /// Trae la lista la primera vez, y otra vez si falló.
    fn abrir_tienda(&mut self, cx: &mut Context<Self>) {
        if matches!(self.tienda.lista, Some(Ok(_))) {
            return;
        }
        self.tienda.lista = None;
        self.tienda.caben = TANDA;
        let trae = cx.background_spawn(async { tienda::traer() });
        cx.spawn(async move |yo, cx| {
            let lista = trae.await;
            let _ = yo.update(cx, |yo, cx| {
                yo.tienda.lista = Some(lista);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn campo_tienda(&mut self, texto: &str, que: DeCampo, cx: &mut Context<Self>) {
        if que == DeCampo::Cambia {
            self.tienda.buscar = texto.trim().to_lowercase();
            self.tienda.caben = TANDA;
            cx.notify();
        }
    }

    fn dibujar_tienda(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let buscar = self.campo("tienda:buscar", |_| String::new(), "Buscar un plugin o su autor", window, cx);
        let b = bloque(
            "Tienda de plugins",
            "Los que hace la comunidad para este motor. Los gratuitos se instalan desde aquí, sin cuenta.",
        );
        let lista = match &self.tienda.lista {
            None => return b.child(aviso("reloj", AMBAR, "Leyendo la tienda…").mb(px(8.))),
            Some(Err(e)) => {
                return b.child(aviso("sin-red", ROJO, format!("No se ha podido leer: {e}."))).child(
                    div().flex().pt(px(14.)).child(
                        con_icono("recargar", "Probar otra vez", "tienda-otra", Tono::Secundario, Tam::Chico)
                            .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.abrir_tienda(cx))),
                    ),
                );
            }
            Some(Ok(lista)) => lista,
        };
        let t = &self.tienda;
        let filtros =
            opciones("tienda-filtro", FILTROS.iter().enumerate().map(|(i, n)| (*n, i == t.filtro)), |i, b| {
                b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                    yo.tienda.filtro = i;
                    yo.tienda.caben = TANDA;
                    cx.notify();
                }))
            });
        let mut clases: Vec<&str> = lista.iter().map(|p| p.category.as_str()).filter(|x| !x.is_empty()).collect();
        clases.sort_unstable();
        clases.dedup();
        let nombres = std::iter::once(("Todo", t.clase.is_none()))
            .chain(clases.iter().map(|x| (clase_en_claro(x), t.clase.as_deref() == Some(*x))));
        let cuales: Vec<String> = clases.iter().map(ToString::to_string).collect();
        let por_clase = opciones("tienda-clase", nombres, |i, b| {
            let clase = i.checked_sub(1).map(|i| cuales[i].clone());
            b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                yo.tienda.clase.clone_from(&clase);
                yo.tienda.caben = TANDA;
                cx.notify();
            }))
        });
        let pasa = |p: &&DeTienda| {
            let filtro = match t.filtro {
                0 => p.gratis() && p.vale() != Vale::No,
                1 => p.gratis(),
                _ => true,
            };
            filtro
                && t.clase.as_ref().is_none_or(|x| p.category == *x)
                && (p.name.to_lowercase().contains(&t.buscar) || p.dev_name.to_lowercase().contains(&t.buscar))
        };
        let pasan: Vec<DeTienda> = lista.iter().filter(pasa).cloned().collect();
        let (total, caben) = (pasan.len(), t.caben);
        let origenes = self.servidor().map(|s| tienda::origenes(&s.carpeta)).unwrap_or_default();
        let hay = |archivo: &str| self.datos.plugins.iter().any(|(p, ..)| p.nombre == archivo);
        let puestos: Vec<(u64, String)> =
            origenes.iter().filter(|(a, _)| hay(a)).map(|(_, o)| (o.id, o.version.clone())).collect();
        let mut b = b
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(12.))
                    .pb(px(12.))
                    .child(filtros)
                    .child(caja(&buscar, None, false, window, cx)),
            )
            .child(div().flex().pb(px(10.)).child(por_clase));
        if total == 0 {
            b = b.child(vacio("buscar", "Nada con eso", "Prueba con otra palabra o mira en «Todos»."));
        }
        for (i, p) in pasan.into_iter().take(caben).enumerate() {
            let puesta = puestos.iter().find(|(id, _)| *id == p.id).map(|(_, v)| v.clone());
            let mut detalle =
                format!("de {} · {} · {} descargas", p.dev_name, clase_en_claro(&p.category), p.downloads);
            let color = match p.vale() {
                Vale::Si => SUAVE,
                Vale::QuienSabe => {
                    detalle.push_str(" · Su autor no dice para qué versión es: puede que no cargue");
                    SUAVE
                }
                Vale::No => {
                    detalle.push_str(" · Hecho para una versión anterior del motor: no carga");
                    TENUE
                }
            };
            let pagina = p.pagina();
            let ver = solo_icono("externo", ("tienda-ver", i), "Ver su página")
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.open_url(&pagina)));
            let nombre = format!("{} {}", p.name, p.version);
            let accion = if puesta.as_ref() == Some(&p.version) {
                boton(("tienda-puesto", i), Tono::Estado, Tam::Chico).child("Instalado")
            } else if !p.gratis() {
                boton(("tienda-pago", i), Tono::Secundario, Tam::Chico).child("De pago: ver").on_click({
                    let pagina = p.pagina();
                    cx.listener(move |_, _: &ClickEvent, _, cx| cx.open_url(&pagina))
                })
            } else if p.vale() == Vale::No {
                apagado(boton(("tienda-no", i), Tono::Secundario, Tam::Chico).child("No vale"))
            } else {
                let dice = if puesta.is_some() { "Actualizar" } else { "Instalar" };
                con_icono("descargar", dice, ("tienda-instalar", i), Tono::Secundario, Tam::Chico)
                    .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.instalar_plugin(p.clone(), cx)))
            };
            b = b.child(fila_de(
                nombre,
                detalle,
                color,
                false,
                div().flex().items_center().gap(px(8.)).child(ver).child(accion),
            ));
        }
        if total > caben {
            b = b.child(
                div().flex().justify_center().pt(px(14.)).child(
                    boton("tienda-mas", Tono::Secundario, Tam::Chico)
                        .child(format!("Ver más ({} de {total})", caben))
                        .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| {
                            yo.tienda.caben += TANDA;
                            cx.notify();
                        })),
                ),
            );
        }
        b
    }

    fn instalar_plugin(&mut self, p: DeTienda, cx: &mut Context<Self>) {
        let Some(carpeta) = self.servidor().map(|s| s.carpeta.clone()) else { return };
        let nombre = p.name.clone();
        self.hacer(
            format!("Bajando {nombre}"),
            cx,
            move |_| tienda::instalar(&carpeta, &p).map_err(|e| format!("No se ha instalado {}: {e}", p.name)),
            // Al releer el disco se le pregunta al motor qué pide, y de ahí sale la pregunta.
            move |yo, _, cx| yo.decir(format!("{nombre} instalado"), VERDE, cx),
        );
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
                if archivos.iter().any(|a| a.extension().is_some_and(|f| f.eq_ignore_ascii_case("jar"))) {
                    yo.tienda.parte = Parte::Paper;
                    if !yo.datos.puente.puesto {
                        yo.decir("Un .jar necesita el puente: está aquí mismo", AMBAR, cx);
                    }
                }
                yo.refrescar(cx);
            });
        })
        .detach();
    }
}

/// Lo que dice el motor cuando un plugin no carga, para quien no lee inglés.
fn en_claro(error: &str) -> String {
    match error.rsplit_once("unsupported version of the API: ") {
        Some((_, v)) => format!("está hecho para una versión anterior del motor (plugins {v}). Busca una más nueva."),
        None => error.to_string(),
    }
}
