//! Archivos: la carpeta del servidor, con un editor para lo que es texto.
use crate::{
    campo::Suceso as DeCampo,
    estilo::*,
    hoja::{Hoja, Sintaxis, Suceso},
    panel::{Pagina, Panel, Pregunta},
    piezas::*,
};
use gpui::{
    ClickEvent, Context, Div, Entity, ExternalPaths, FontWeight, PathPromptOptions, Subscription, Window, div,
    prelude::*, px,
};
use majestic_host_nucleo::archivos::{self, Entrada};
use std::path::PathBuf;

/// Un archivo abierto en el editor.
pub struct Abierto {
    pub ruta: String,
    hoja: Entity<Hoja>,
    crlf: bool,
    /// Cuándo se cambió por última vez al leerlo.
    leido: u128,
    pub cambiado: bool,
    /// Lo que no se entiende de lo escrito.
    mal: Option<String>,
    _escucha: Subscription,
}

/// A qué se le está poniendo nombre.
#[derive(Clone, PartialEq)]
enum Nombra {
    Carpeta,
    Archivo,
    /// Cambiar el de este.
    Este(String),
}

#[derive(Default)]
pub struct Archivos {
    /// La carpeta que se mira, desde la del servidor; vacía, esa misma.
    carpeta: String,
    lista: Vec<Entrada>,
    pub abierto: Option<Abierto>,
    nombra: Option<Nombra>,
}

/// Qué es cada cosa de la carpeta del servidor, para quien no lo sabe.
fn que_es(ruta: &str) -> &'static str {
    match ruta {
        "core.toml" => "La configuración del juego. También está en Configuración",
        "majestic.toml" => "Los ajustes de Majestic Host",
        "plugins" => "Los plugins y sus datos",
        "logs" => "Lo que ha ido diciendo la consola",
        "crash-reports" => "Un informe por cada vez que se cayó el motor",
        "data" => "Administradores, lista blanca y vetados",
        "nethernet-key.der" => "La identidad del servidor para Bedrock: no la borres ni la compartas",
        "majestic-plugins.json" | "majestic-tienda.json" => "Lo que sabe Majestic Host de tus plugins",
        _ => "",
    }
}

impl Panel {
    pub(crate) fn leer_carpeta(&mut self, cx: &mut Context<Self>) {
        let Some(servidor) = self.servidor().map(|s| s.carpeta.clone()) else { return };
        // Si ya no está (la han borrado), se vuelve a la de fuera.
        loop {
            match archivos::listar(&servidor, &self.archivos.carpeta) {
                Ok(lista) => {
                    self.archivos.lista = lista;
                    break;
                }
                Err(_) if !self.archivos.carpeta.is_empty() => {
                    self.archivos.carpeta = archivos::padre(&self.archivos.carpeta).to_string();
                }
                Err(e) => {
                    self.archivos.lista.clear();
                    self.error(format!("No se puede leer la carpeta: {e}"), cx);
                    break;
                }
            }
        }
        cx.notify();
    }

    fn entrar_en(&mut self, carpeta: String, cx: &mut Context<Self>) {
        self.archivos.carpeta = carpeta;
        self.archivos.nombra = None;
        self.scroll.set_offset(gpui::Point::default());
        self.leer_carpeta(cx);
    }

    fn abrir_archivo(&mut self, ruta: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(servidor) = self.servidor().map(|s| s.carpeta.clone()) else { return };
        match archivos::leer(&servidor, &ruta) {
            Ok(t) => {
                let hoja = cx.new(|cx| Hoja::nueva(t.contenido, Sintaxis::de(&ruta), cx));
                let _escucha = cx.subscribe_in(&hoja, window, |yo, hoja, que: &Suceso, window, cx| match que {
                    Suceso::Cambia => {
                        if let Some(a) = &mut yo.archivos.abierto {
                            a.cambiado = true;
                            a.mal = archivos::revisar(&a.ruta, hoja.read(cx).texto()).err();
                        }
                        cx.notify();
                    }
                    Suceso::Guarda => yo.guardar_archivo(false, cx),
                    Suceso::Busca => {
                        let buscar = yo.campo("arch:buscar", |_| String::new(), "Buscar", window, cx);
                        window.focus(&gpui::Focusable::focus_handle(buscar.read(cx), cx), cx);
                    }
                });
                window.focus(&gpui::Focusable::focus_handle(hoja.read(cx), cx), cx);
                self.campos.remove("arch:buscar");
                self.archivos.abierto =
                    Some(Abierto { ruta, hoja, crlf: t.crlf, leido: t.cambiado, cambiado: false, mal: None, _escucha });
                cx.notify();
            }
            Err(e) => self.error(format!("No se abre {ruta}: {e}"), cx),
        }
    }

    /// Guarda el archivo abierto. Con `encima`, aunque otro programa lo haya cambiado.
    pub(crate) fn guardar_archivo(&mut self, encima: bool, cx: &mut Context<Self>) {
        let Some(servidor) = self.servidor().map(|s| s.carpeta.clone()) else { return };
        let Some(a) = &self.archivos.abierto else { return };
        if let Some(mal) = &a.mal {
            let texto = format!("No se guarda porque el servidor no lo entendería: {mal}");
            return self.error(texto, cx);
        }
        let (ruta, crlf, leido) = (a.ruta.clone(), a.crlf, (!encima).then_some(a.leido));
        let texto = a.hoja.read(cx).texto().to_string();
        match archivos::escribir(&servidor, &ruta, &texto, crlf, leido) {
            Ok(cuando) => {
                if let Some(a) = &mut self.archivos.abierto {
                    a.leido = cuando;
                    a.cambiado = false;
                }
                if ruta == majestic_host_nucleo::configuracion::ARCHIVO {
                    self.leer_config();
                }
                let vivo = self.estado().vivo();
                self.decir(if vivo { "Guardado: se nota al reiniciar el servidor" } else { "Guardado" }, VERDE, cx);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                self.pregunta = Some(Pregunta::PisarArchivo);
                cx.notify();
            }
            Err(e) => self.error(format!("No se ha podido guardar: {e}"), cx),
        }
    }

    /// Si se puede dejar este servidor: con un archivo sin guardar, avisa y lleva a él.
    pub(crate) fn sin_nada_a_medias(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(a) = self.archivos.abierto.as_ref().filter(|a| a.cambiado) else { return true };
        let texto = format!("Tienes {} sin guardar", a.ruta);
        self.decir(texto, AMBAR, cx);
        self.pagina = Pagina::Archivos;
        cx.notify();
        false
    }

    /// Vuelve a la lista. Con cambios sin guardar, pregunta.
    pub(crate) fn cerrar_archivo(&mut self, cx: &mut Context<Self>) {
        if self.archivos.abierto.as_ref().is_some_and(|a| a.cambiado) {
            self.pregunta = Some(Pregunta::DejarArchivo);
        } else {
            self.archivos.abierto = None;
            self.leer_carpeta(cx);
        }
        cx.notify();
    }

    fn poner_nombre(&mut self, nombre: &str, cx: &mut Context<Self>) {
        let nombre = nombre.trim();
        let Some(que) = self.archivos.nombra.clone() else { return };
        if nombre.is_empty() || que == Nombra::Este(nombre.to_string()) {
            self.archivos.nombra = None;
            return cx.notify();
        }
        let Some(servidor) = self.servidor().map(|s| s.carpeta.clone()) else { return };
        let ruta = archivos::unir(&self.archivos.carpeta, nombre);
        let hecho = match &que {
            Nombra::Carpeta => archivos::crear(&servidor, &ruta, true),
            Nombra::Archivo => archivos::crear(&servidor, &ruta, false),
            Nombra::Este(antes) => archivos::mover(&servidor, &archivos::unir(&self.archivos.carpeta, antes), &ruta),
        };
        match hecho {
            Ok(()) => {
                self.archivos.nombra = None;
                self.leer_carpeta(cx);
            }
            Err(e) => self.error(format!("No se ha podido: {e}"), cx),
        }
    }

    pub(crate) fn campo_archivos(&mut self, cual: &str, texto: &str, que: DeCampo, cx: &mut Context<Self>) {
        match (cual, que) {
            ("nombre", DeCampo::Entra) => self.poner_nombre(texto, cx),
            ("nombre", DeCampo::Escapa) => {
                self.archivos.nombra = None;
                cx.notify();
            }
            ("buscar", DeCampo::Entra) => self.buscar_en_archivo(texto, cx),
            _ => {}
        }
    }

    fn buscar_en_archivo(&mut self, texto: &str, cx: &mut Context<Self>) {
        let Some(a) = &self.archivos.abierto else { return };
        if !texto.is_empty() && !a.hoja.update(cx, |h, cx| h.buscar(texto, cx)) {
            self.decir(format!("«{texto}» no está en este archivo"), AMBAR, cx);
        }
    }

    fn traer_archivos(&mut self, de: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(servidor) = self.servidor().map(|s| s.carpeta.clone()) else { return };
        let carpeta = self.archivos.carpeta.clone();
        self.hacer(
            "Copiando a la carpeta del servidor",
            cx,
            move |_| archivos::traer(&servidor, &carpeta, &de).map_err(|e| format!("No se ha podido copiar: {e}")),
            |yo, (), cx| yo.leer_carpeta(cx),
        );
    }

    fn elegir_archivos(&mut self, cx: &mut Context<Self>) {
        let elige = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Traer".into()),
        });
        cx.spawn(async move |yo, cx| {
            let Ok(Ok(Some(de))) = elige.await else { return };
            let _ = yo.update(cx, |yo, cx| yo.traer_archivos(de, cx));
        })
        .detach();
    }

    pub(crate) fn pagina_archivos(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let marco = div().flex().flex_col().flex_1().min_h_0().gap(px(14.)).px(px(32.)).py(px(20.));
        if self.archivos.abierto.is_some() {
            return self.dibujar_editor(marco, window, cx);
        }
        let mut migas = div().flex().flex_1().min_w_0().flex_wrap().items_center().gap(px(4.));
        let partes: Vec<&str> = self.archivos.carpeta.split('/').filter(|p| !p.is_empty()).collect();
        for i in 0..=partes.len() {
            let nombre = if i == 0 { "Carpeta del servidor".to_string() } else { partes[i - 1].to_string() };
            let a = partes[..i].join("/");
            let ultima = i == partes.len();
            migas = migas.children((i > 0).then(|| texto(14., FontWeight::NORMAL, c(TENUE)).child("/"))).child(
                texto(14., FontWeight::SEMIBOLD, c(if ultima { TINTA } else { SUAVE }))
                    .id(("miga", i))
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(3.))
                    .when(!ultima, |d| d.cursor_pointer().hover(|s| s.bg(ca(0xffffff, 0.07))))
                    .child(nombre)
                    .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.entrar_en(a.clone(), cx))),
            );
        }
        let nombrar = |que: Nombra| {
            cx.listener(move |yo: &mut Self, _: &ClickEvent, _, cx| {
                yo.campos.remove("arch:nombre");
                yo.archivos.nombra = Some(que.clone());
                cx.notify();
            })
        };
        let barra = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .child(migas)
            .child(
                con_icono("mas", "Archivo", "arch-archivo", Tono::Secundario, Tam::Chico)
                    .on_click(nombrar(Nombra::Archivo)),
            )
            .child(
                con_icono("carpeta", "Carpeta", "arch-carpeta", Tono::Secundario, Tam::Chico)
                    .on_click(nombrar(Nombra::Carpeta)),
            )
            .child(
                con_icono("subir", "Traer", "arch-traer", Tono::Secundario, Tam::Chico)
                    .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.elegir_archivos(cx))),
            )
            .child(
                con_icono("externo", "Abrir en el explorador", "arch-fuera", Tono::Secundario, Tam::Chico).on_click(
                    cx.listener(|yo, _: &ClickEvent, _, cx| {
                        if let Some(s) = yo.servidor() {
                            cx.open_with_system(&s.carpeta.join(&yo.archivos.carpeta));
                        }
                    }),
                ),
            );
        let mut filas = div().flex().flex_col();
        match self.archivos.nombra.clone() {
            Some(que @ (Nombra::Carpeta | Nombra::Archivo)) => {
                let dibujo = if que == Nombra::Carpeta { "carpeta" } else { "archivo" };
                filas = filas.child(self.fila_de_nombre(dibujo, "", window, cx));
            }
            Some(Nombra::Este(_)) | None => {}
        }
        if !self.archivos.carpeta.is_empty() {
            let fuera = archivos::padre(&self.archivos.carpeta).to_string();
            filas = filas.child(
                renglon("arch-fuera-de-aqui", "volver", "Volver a la carpeta de antes", "", SUAVE)
                    .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.entrar_en(fuera.clone(), cx))),
            );
        }
        for (i, e) in self.archivos.lista.clone().into_iter().enumerate() {
            if self.archivos.nombra == Some(Nombra::Este(e.nombre.clone())) {
                let dibujo = if e.carpeta { "carpeta" } else { "archivo" };
                filas = filas.child(self.fila_de_nombre(dibujo, &e.nombre, window, cx));
                continue;
            }
            let ruta = archivos::unir(&self.archivos.carpeta, &e.nombre);
            let (abre, borra, renombra) = (ruta.clone(), ruta.clone(), e.nombre.clone());
            let es_carpeta = e.carpeta;
            let detalle = que_es(&ruta);
            filas = filas.child(
                renglon(
                    ("archivo", i),
                    if e.carpeta { "carpeta" } else { "archivo" },
                    &e.nombre,
                    detalle,
                    if e.carpeta { LILA } else { TENUE },
                )
                .child(
                    texto(13., FontWeight::NORMAL, c(SUAVE)).w(px(80.)).flex_none().text_right().child(if e.carpeta {
                        String::new()
                    } else {
                        tamano(e.bytes)
                    }),
                )
                .child(texto(13., FontWeight::NORMAL, c(SUAVE)).w(px(130.)).flex_none().text_right().child(e.fecha()))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .child(solo_icono("lapiz", ("arch-nombre", i), "Cambiar el nombre").on_click(cx.listener(
                            move |yo, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                yo.campos.remove("arch:nombre");
                                yo.archivos.nombra = Some(Nombra::Este(renombra.clone()));
                                cx.notify();
                            },
                        )))
                        .child(solo_icono("papelera", ("arch-borrar", i), "Borrar").on_click(cx.listener(
                            move |yo, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                yo.pregunta =
                                    Some(Pregunta::BorrarArchivo { ruta: borra.clone(), carpeta: es_carpeta });
                                cx.notify();
                            },
                        ))),
                )
                .on_click(cx.listener(move |yo, _: &ClickEvent, window, cx| {
                    if es_carpeta {
                        yo.entrar_en(abre.clone(), cx);
                    } else {
                        yo.abrir_archivo(abre.clone(), window, cx);
                    }
                })),
            );
        }
        if self.archivos.lista.is_empty() {
            filas = filas.child(vacio("carpeta-abierta", "Carpeta vacía", "Suelta aquí lo que quieras traer."));
        }
        marco.children(self.barra_de_tarea()).child(barra).child(
            tarjeta().flex().flex_col().flex_1().min_h_0().child(
                div()
                    .id("archivos")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(8.))
                    .drag_over::<ExternalPaths>(|s, _, _, _| s.bg(ca(VIOLETA, 0.1)))
                    .on_drop(cx.listener(|yo, rutas: &ExternalPaths, _, cx| {
                        yo.traer_archivos(rutas.paths().to_vec(), cx);
                    }))
                    .child(filas),
            ),
        )
    }

    /// La fila en la que se escribe el nombre de algo nuevo o que cambia.
    fn fila_de_nombre(&mut self, dibujo: &str, antes: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let nuevo = !self.campos.contains_key("arch:nombre");
        let campo = self.campo("arch:nombre", |_| antes.to_string(), "Nombre", window, cx);
        if nuevo {
            window.focus(&gpui::Focusable::focus_handle(campo.read(cx), cx), cx);
        }
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(12.))
            .py(px(5.))
            .child(icono(dibujo, 17., c(LILA)))
            .child(caja(&campo, Some(340.), false, window, cx))
            .child(con_icono("check", "Vale", "arch-vale", Tono::Principal, Tam::Chico).on_click(cx.listener(
                |yo, _: &ClickEvent, _, cx| {
                    let nombre = yo.escrito("arch:nombre", cx);
                    yo.poner_nombre(&nombre, cx);
                },
            )))
            .child(boton("arch-nada", Tono::Secundario, Tam::Chico).child("Cancelar").on_click(cx.listener(
                |yo, _: &ClickEvent, _, cx| {
                    yo.archivos.nombra = None;
                    cx.notify();
                },
            )))
    }

    fn dibujar_editor(&mut self, marco: Div, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let buscar = self.campo("arch:buscar", |_| String::new(), "Buscar (Ctrl+F)", window, cx);
        let Some(a) = &self.archivos.abierto else { return marco };
        let (linea, columna) = a.hoja.read(cx).donde();
        let (cambiado, mal) = (a.cambiado, a.mal.clone());
        let guarda = con_icono("check", "Guardar", "arch-guardar", Tono::Principal, Tam::Chico);
        let barra = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .child(
                solo_icono("volver", "arch-cerrar", "Volver a los archivos")
                    .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.cerrar_archivo(cx))),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(9.))
                    .child(texto(15., FontWeight::SEMIBOLD, c(TINTA)).truncate().child(a.ruta.clone()))
                    .children(cambiado.then(|| div().flex_none().size(px(7.)).rounded_full().bg(c(VIOLETA)))),
            )
            .child(caja(&buscar, Some(220.), false, window, cx))
            .child(if cambiado && mal.is_none() {
                guarda.on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.guardar_archivo(false, cx)))
            } else {
                apagado(guarda)
            });
        let pie = match mal {
            Some(mal) => texto(13., FontWeight::MEDIUM, c(ROJO_TEXTO)).child(format!("No se entiende: {mal}")),
            None => texto(13., FontWeight::NORMAL, c(TENUE)).child(format!("Línea {linea}, columna {columna}")),
        };
        marco
            .child(barra)
            .child(
                tarjeta()
                    .bg(ca(0x000000, 0.4))
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(div().size_full().py(px(8.)).child(a.hoja.clone())),
            )
            .child(pie.flex_none())
    }
}

/// Una fila de la lista de archivos.
fn renglon(
    id: impl Into<gpui::ElementId>,
    dibujo: &str,
    nombre: &str,
    detalle: &'static str,
    color: u32,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(12.))
        .h(px(44.))
        .px(px(12.))
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|s| s.bg(ca(0xffffff, 0.05)))
        .child(icono(dibujo, 17., c(color)))
        .child(
            div()
                .flex()
                .items_center()
                .flex_1()
                .min_w_0()
                .gap(px(12.))
                .child(texto(14.5, FontWeight::MEDIUM, c(TINTA)).whitespace_nowrap().child(nombre.to_string()))
                .child(texto(12.5, FontWeight::NORMAL, c(TENUE)).flex_1().min_w_0().truncate().child(detalle)),
        )
}
