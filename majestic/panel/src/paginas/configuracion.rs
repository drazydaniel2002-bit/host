//! Configuración: todas las opciones del motor, por temas. Salen del catálogo del núcleo, que las tiene todas.
use crate::{campo::Suceso, estilo::*, panel::Panel, piezas::*};
use gpui::{AnyElement, ClickEvent, Context, Div, ElementId, FontWeight, Window, div, prelude::*, px};
use majestic_host_nucleo::configuracion::{self, Configuracion, MAPAS, Mapa, Opcion, SECCIONES, Tipo, Valor};

pub fn es_secreto(clave: &str) -> bool {
    configuracion::opcion(clave).is_some_and(|o| o.tipo == Tipo::Secreto)
}

/// De quién es una opción: del archivo, o de una cosa de un mapa (un comando, un plugin, un enlace).
#[derive(Clone, PartialEq)]
enum Sitio {
    Suelta,
    En { mapa: usize, nombre: String },
}

impl Sitio {
    fn clave(&self, o: &Opcion) -> String {
        match self {
            Self::Suelta => format!("cfg:{}", o.clave),
            Self::En { mapa, nombre } => format!("mapa:{mapa}|{}|{nombre}", o.clave),
        }
    }

    fn leer(&self, c: &Configuracion, o: &Opcion) -> Option<Valor> {
        match self {
            Self::Suelta => c.valor(o.clave),
            Self::En { mapa, nombre } => c.valor_en(&MAPAS[*mapa], nombre, o.clave),
        }
    }

    fn poner(&self, c: &mut Configuracion, o: &Opcion, valor: Option<Valor>) -> Result<(), String> {
        match (self, valor) {
            (Self::Suelta, Some(v)) => c.poner(o.clave, v),
            (Self::Suelta, None) => {
                c.quitar(o.clave);
                Ok(())
            }
            (Self::En { mapa, nombre }, v) => {
                c.poner_en(&MAPAS[*mapa], nombre, o.clave, v.unwrap_or_else(|| Valor::Texto(String::new())))
            }
        }
    }
}

/// Lo que pasa los límites de una opción se para en ellos.
fn sumar(o: &Opcion, valor: &Valor, delta: i64) -> Option<Valor> {
    match (o.tipo, valor) {
        (Tipo::Entero { min, max, .. }, Valor::Entero(v)) => {
            Some(Valor::Entero(v.saturating_add(delta).clamp(min, max)))
        }
        _ => None,
    }
}

impl Panel {
    pub(crate) fn pagina_configuracion(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if let Some(Err(e)) = self.editor.as_ref().map(|e| e.config.as_ref().map(|_| ())) {
            return div().p(px(32.)).child(aviso("info", ROJO, e.clone()));
        }
        let Some(editor) = &self.editor else { return div() };
        let (seccion, avanzadas) = (editor.seccion.min(SECCIONES.len() - 1), editor.avanzadas);
        let buscar = self.campo("cfg:?", |_| String::new(), "Buscar una opción", window, cx);
        let busca = self.escrito("cfg:?", cx).trim().to_lowercase();
        let mut indice = div()
            .id("secciones")
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(2.))
            .w(px(196.))
            .h_full()
            .overflow_y_scroll()
            .pb(px(20.));
        for (i, s) in SECCIONES.iter().enumerate() {
            let on = i == seccion && busca.is_empty();
            indice = indice.child(
                div()
                    .id(("seccion", i))
                    .px(px(12.))
                    .py(px(9.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(ca(0xffffff, 0.08)))
                    .when(!on, |d| d.hover(|s| s.bg(ca(0xffffff, 0.04))))
                    .child(
                        texto(
                            14.5,
                            if on { FontWeight::SEMIBOLD } else { FontWeight::NORMAL },
                            c(if on { TINTA } else { SUAVE }),
                        )
                        .child(s.nombre),
                    )
                    .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                        if let Some(e) = &mut yo.editor {
                            e.seccion = i;
                        }
                        yo.escribir("cfg:?", "", cx);
                        yo.scroll.set_offset(gpui::Point::default());
                        cx.notify();
                    })),
            );
        }
        let mut cuerpo = div().flex().flex_col().gap(px(18.)).w_full().max_w(px(900.)).pb(px(30.));
        if busca.is_empty() {
            let s = &SECCIONES[seccion];
            let (de_siempre, otras): (Vec<_>, Vec<_>) = s.opciones.iter().partition(|o| !o.avanzada);
            let mut b = bloque(s.nombre, s.ayuda);
            for o in de_siempre {
                b = b.child(self.opcion(&Sitio::Suelta, o, window, cx));
            }
            cuerpo = cuerpo.child(b);
            for (i, mapa) in MAPAS.iter().enumerate().filter(|(_, m)| m.seccion == s.id) {
                cuerpo = cuerpo.child(self.mapa(i, mapa, window, cx));
            }
            if !otras.is_empty() {
                let mut b = bloque(
                    "Avanzado",
                    "Lo de siempre está bien para casi todos: cámbialo solo si sabes lo que buscas.",
                )
                .child(
                    div().flex().pb(px(6.)).child(
                        boton("avanzadas", Tono::Secundario, Tam::Chico)
                            .child(if avanzadas { "Esconder" } else { "Enseñar" })
                            .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| {
                                if let Some(e) = &mut yo.editor {
                                    e.avanzadas = !e.avanzadas;
                                }
                                cx.notify();
                            })),
                    ),
                );
                if avanzadas {
                    for o in otras {
                        b = b.child(self.opcion(&Sitio::Suelta, o, window, cx));
                    }
                }
                cuerpo = cuerpo.child(b);
            }
        } else {
            let mut hay = false;
            for s in SECCIONES {
                let pasan: Vec<&Opcion> = s
                    .opciones
                    .iter()
                    .filter(|o| [o.nombre, o.ayuda, o.clave].iter().any(|t| t.to_lowercase().contains(&busca)))
                    .collect();
                if pasan.is_empty() {
                    continue;
                }
                hay = true;
                let mut b = bloque(s.nombre, "");
                for o in pasan {
                    b = b.child(self.opcion(&Sitio::Suelta, o, window, cx));
                }
                cuerpo = cuerpo.child(b);
            }
            if !hay {
                cuerpo = cuerpo.child(vacio("buscar", "No hay ninguna opción así", "Prueba con otra palabra."));
            }
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(24.))
                    .px(px(32.))
                    .pt(px(20.))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .flex_col()
                            .gap(px(12.))
                            .h_full()
                            .child(caja(&buscar, Some(196.), false, window, cx))
                            .child(indice.flex_1().min_h_0()),
                    )
                    .child(
                        div()
                            .id("opciones")
                            .track_scroll(&self.scroll)
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_y_scroll()
                            .child(cuerpo),
                    ),
            )
            .children(self.barra_guardar(cx))
    }

    fn barra_guardar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let editor = self.editor.as_ref()?;
        let encendido = self.estado().encendido();
        let barra = |dice: String| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(12.))
                .px(px(32.))
                .py(px(14.))
                .bg(ca(PANEL, 0.95))
                .border_t_1()
                .border_color(ca(0xffffff, 0.1))
                .child(texto(14.5, FontWeight::MEDIUM, c(TINTA)).flex_1().child(dice))
        };
        if editor.cambios.is_empty() {
            return (editor.falta_reiniciar && encendido).then(|| {
                barra("Guardado. El servidor sigue con lo de antes hasta que se reinicie.".into()).child(
                    con_icono("recargar", "Reiniciar ahora", "cfg-reiniciar", Tono::Principal, Tam::Normal)
                        .on_click(cx.listener(|yo, _: &ClickEvent, _, cx| yo.reiniciar(cx))),
                )
            });
        }
        let n = editor.cambios.len();
        let dice = match (editor.errores.len(), n) {
            (0, 1) => "1 cambio sin guardar".to_string(),
            (0, _) => format!("{n} cambios sin guardar"),
            (1, _) => "Hay algo que no vale: está en rojo".to_string(),
            (m, _) => format!("Hay {m} cosas que no valen: están en rojo"),
        };
        let mal = !editor.errores.is_empty();
        let guardar = |b: gpui::Stateful<Div>| if mal { apagado(b) } else { b };
        let mut b =
            barra(dice).child(boton("cfg-descartar", Tono::Secundario, Tam::Normal).child("Descartar").on_click(
                cx.listener(|yo, _: &ClickEvent, _, cx| {
                    yo.leer_config();
                    cx.notify();
                }),
            ));
        if encendido {
            b = b.child(guardar(boton("cfg-guardar", Tono::Secundario, Tam::Normal).child("Guardar").on_click(
                cx.listener(|yo, _: &ClickEvent, _, cx| {
                    yo.guardar_config(cx);
                }),
            )));
        }
        Some(
            b.child(guardar(
                boton("cfg-guardar-ya", Tono::Principal, Tam::Normal)
                    .child(if encendido { "Guardar y reiniciar" } else { "Guardar" })
                    .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                        if encendido {
                            yo.reiniciar(cx);
                        } else {
                            yo.guardar_config(cx);
                        }
                    })),
            )),
        )
    }

    /// Una opción con lo que haga falta para tocarla.
    fn opcion(&mut self, sitio: &Sitio, o: &'static Opcion, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let clave = sitio.clave(o);
        let valor = self.config().and_then(|c| sitio.leer(c, o));
        let error = self.editor.as_ref().and_then(|e| e.errores.get(&clave).cloned());
        let cambiada = self.editor.as_ref().is_some_and(|e| e.cambios.contains(&clave));
        let control = self.control(sitio, o, valor.as_ref(), error.is_some(), window, cx);
        let de_fabrica = matches!(sitio, Sitio::Suelta) && valor == Configuracion::defecto(o.clave);
        let volver = (!de_fabrica && matches!(sitio, Sitio::Suelta) && !o.opcional).then(|| {
            let s = sitio.clone();
            solo_icono("girar", ElementId::Name(format!("volver-{clave}").into()), "Volver a lo de fábrica")
                .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.poner_opcion(&s, o, None, true, cx)))
        });
        let (ayuda, color) = match error {
            Some(e) => (e, ROJO_TEXTO),
            None => (o.ayuda.to_string(), SUAVE),
        };
        let derecha = div().flex().items_center().gap(px(6.)).children(volver).child(control);
        fila_de(o.nombre, ayuda, color, cambiada, derecha)
    }

    fn control(
        &mut self,
        sitio: &Sitio,
        o: &'static Opcion,
        valor: Option<&Valor>,
        mal: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let clave = sitio.clave(o);
        let id = |que: &str| ElementId::Name(format!("{clave}-{que}").into());
        match o.tipo {
            Tipo::SiNo if !o.opcional => {
                let on = matches!(valor, Some(Valor::Si(true)));
                let s = sitio.clone();
                interruptor(id("si"), on)
                    .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                        yo.poner_opcion(&s, o, Some(Valor::Si(!on)), false, cx);
                    }))
                    .into_any_element()
            }
            Tipo::SiNo | Tipo::Eleccion(_) | Tipo::Numero(_) => {
                let mut lista: Vec<(&'static str, Option<Valor>)> = Vec::new();
                if o.opcional {
                    lista.push(("Lo de siempre", None));
                }
                match o.tipo {
                    Tipo::SiNo => {
                        lista.extend([("Sí", Some(Valor::Si(true))), ("No", Some(Valor::Si(false)))]);
                    }
                    Tipo::Eleccion(e) => lista.extend(e.iter().map(|(v, n)| (*n, Some(Valor::Texto((*v).into()))))),
                    Tipo::Numero(e) => lista.extend(e.iter().map(|(v, n)| (*n, Some(Valor::Entero(*v))))),
                    _ => {}
                }
                let igual = |v: &Option<Valor>| match (v, valor) {
                    // El motor no distingue mayúsculas en estos nombres.
                    (Some(Valor::Texto(a)), Some(Valor::Texto(b))) => a.eq_ignore_ascii_case(b),
                    (a, b) => a.as_ref() == b,
                };
                let nombres: Vec<(&str, bool)> = lista.iter().map(|(n, v)| (*n, igual(v))).collect();
                opciones(&clave, nombres, |i, b| {
                    let (s, v) = (sitio.clone(), lista[i].1.clone());
                    b.on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| {
                        yo.poner_opcion(&s, o, v.clone(), false, cx);
                    }))
                })
                .justify_end()
                .into_any_element()
            }
            Tipo::Entero { .. } | Tipo::Decimal { .. } => {
                let campo = self.campo_de(sitio, o, valor, window, cx);
                let mut d = div().flex().items_center().gap(px(4.));
                let entero = valor.filter(|v| matches!(v, Valor::Entero(_))).cloned();
                let pasos = matches!(o.tipo, Tipo::Entero { min, max, .. } if max - min <= 100_000);
                let paso = |dibujo: &'static str, delta: i64, dice: &'static str, cx: &mut Context<Self>| {
                    let (s, v) = (sitio.clone(), entero.clone());
                    solo_icono(dibujo, id(dibujo), dice).on_click(cx.listener(move |yo, e: &ClickEvent, _, cx| {
                        let delta = if e.modifiers().shift { delta * 10 } else { delta };
                        if let Some(nuevo) = v.as_ref().and_then(|v| sumar(o, v, delta)) {
                            yo.poner_opcion(&s, o, Some(nuevo), true, cx);
                        }
                    }))
                };
                if pasos {
                    d = d.child(paso("menos", -1, "Menos (con Mayús, de 10 en 10)", cx));
                }
                d = d.child(caja(&campo, Some(if pasos { 84. } else { 150. }), mal, window, cx));
                if pasos {
                    d = d.child(paso("mas", 1, "Más (con Mayús, de 10 en 10)", cx));
                }
                let (Tipo::Entero { unidad, .. } | Tipo::Decimal { unidad, .. }) = o.tipo else { unreachable!() };
                d.when(!unidad.is_empty(), |d| {
                    d.child(texto(13.5, FontWeight::NORMAL, c(SUAVE)).pl(px(4.)).child(unidad))
                })
                .into_any_element()
            }
            _ => {
                let campo = self.campo_de(sitio, o, valor, window, cx);
                let ancho = match o.tipo {
                    Tipo::Direccion | Tipo::Ip | Tipo::Carpeta => 210.,
                    _ => 350.,
                };
                caja(&campo, Some(ancho), mal, window, cx).into_any_element()
            }
        }
    }

    fn campo_de(
        &mut self,
        sitio: &Sitio,
        o: &'static Opcion,
        valor: Option<&Valor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Entity<crate::campo::Campo> {
        let escrito = valor.map(|v| o.escrito(v)).unwrap_or_default();
        let pista = match o.tipo {
            Tipo::Lista => "Separados por comas",
            Tipo::Direccion => "0.0.0.0:25565",
            _ if o.opcional => "Sin poner",
            _ => "",
        };
        self.campo(&sitio.clave(o), |_| escrito, pista, window, cx)
    }

    /// Pone un valor en el borrador (`None`: lo de fábrica o nada). `reescribir`: el campo de texto enseña el nuevo.
    fn poner_opcion(
        &mut self,
        sitio: &Sitio,
        o: &'static Opcion,
        valor: Option<Valor>,
        reescribir: bool,
        cx: &mut Context<Self>,
    ) {
        let clave = sitio.clave(o);
        let Some(editor) = &mut self.editor else { return };
        let Ok(config) = &mut editor.config else { return };
        editor.cambios.insert(clave.clone());
        match sitio.poner(config, o, valor) {
            Ok(()) => {
                editor.errores.remove(&clave);
            }
            Err(e) => {
                editor.errores.insert(clave.clone(), e);
            }
        }
        if reescribir {
            let escrito = sitio.leer(config, o).map(|v| o.escrito(&v)).unwrap_or_default();
            self.escribir(&clave, &escrito, cx);
        }
        cx.notify();
    }

    /// Lo escrito en un campo de una opción.
    fn escrita(&mut self, sitio: &Sitio, o: &'static Opcion, texto: &str, cx: &mut Context<Self>) {
        let valor = if o.opcional && texto.trim().is_empty() { Ok(None) } else { o.leer(texto).map(Some) };
        match valor {
            Ok(v) => self.poner_opcion(sitio, o, v, false, cx),
            Err(e) => {
                if let Some(editor) = &mut self.editor {
                    let clave = sitio.clave(o);
                    editor.cambios.insert(clave.clone());
                    editor.errores.insert(clave, e);
                }
            }
        }
    }

    pub(crate) fn campo_config(&mut self, clave: &str, texto: &str, que: Suceso, cx: &mut Context<Self>) {
        if que == Suceso::Cambia
            && let Some(o) = configuracion::opcion(clave)
        {
            self.escrita(&Sitio::Suelta, o, texto, cx);
        }
    }

    // ── Comandos, plugins y enlaces uno a uno ───────────────────────────────────────────────────────────────────────

    fn mapa(&mut self, i: usize, mapa: &'static Mapa, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let nombres = self.config().map(|c| c.nombres(mapa)).unwrap_or_default();
        let nuevo = self.campo(&format!("mapa:{i}|+"), |_| String::new(), mapa.nuevo, window, cx);
        let mut b = bloque(mapa.nombre, mapa.ayuda).child(
            div().flex().gap(px(10.)).pb(px(12.)).child(caja(&nuevo, None, false, window, cx)).child(
                con_icono("mas", "Añadir", ("mapa-anadir", i), Tono::Secundario, Tam::Chico)
                    .on_click(cx.listener(move |yo, _: &ClickEvent, _, cx| yo.anadir_a_mapa(i, cx))),
            ),
        );
        for (k, nombre) in nombres.into_iter().enumerate() {
            let sitio = Sitio::En { mapa: i, nombre: nombre.clone() };
            let quitar = nombre.clone();
            let papelera = solo_icono("papelera", ("mapa-quitar", i * 1000 + k), "Quitar").on_click(cx.listener(
                move |yo, _: &ClickEvent, _, cx| {
                    if let Some(editor) = &mut yo.editor
                        && let Ok(config) = &mut editor.config
                    {
                        config.quitar_de(mapa, &quitar);
                        let suyas = format!("|{quitar}");
                        editor.errores.retain(|c, _| !(c.starts_with(&format!("mapa:{i}|")) && c.ends_with(&suyas)));
                        editor.cambios.insert(format!("mapa:{i}|-{suyas}"));
                        yo.campos.retain(|c, _| !(c.starts_with(&format!("mapa:{i}|")) && c.ends_with(&suyas)));
                    }
                    cx.notify();
                },
            ));
            let mut p = plano().flex().flex_col().mt(px(10.)).px(px(16.)).py(px(8.)).child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(texto(15., FontWeight::SEMIBOLD, c(TINTA)).child(nombre))
                    .child(papelera),
            );
            for o in mapa.campos {
                p = p.child(self.opcion(&sitio, o, window, cx));
            }
            b = b.child(p);
        }
        b
    }

    fn anadir_a_mapa(&mut self, i: usize, cx: &mut Context<Self>) {
        let clave = format!("mapa:{i}|+");
        let nombre = self.escrito(&clave, cx).trim().trim_start_matches('/').to_string();
        let mapa = &MAPAS[i];
        let Some(editor) = &mut self.editor else { return };
        let Ok(config) = &mut editor.config else { return };
        if nombre.is_empty() || config.nombres(mapa).contains(&nombre) {
            return;
        }
        let Some(primera) = mapa.campos.first() else { return };
        // Con algo puesto, para que exista: lo primero de cada mapa es «Activado» o la dirección del enlace.
        let valor = if primera.tipo == Tipo::SiNo { Valor::Si(true) } else { Valor::Texto("https://".into()) };
        match config.poner_en(mapa, &nombre, primera.clave, valor) {
            Ok(()) => {
                editor.cambios.insert(format!("mapa:{i}|+|{nombre}"));
                self.escribir(&clave, "", cx);
            }
            Err(e) => self.error(e, cx),
        }
        cx.notify();
    }

    pub(crate) fn campo_mapa(&mut self, resto: &str, texto: &str, que: Suceso, cx: &mut Context<Self>) {
        let mut trozos = resto.splitn(3, '|');
        let (Some(i), Some(campo)) = (trozos.next().and_then(|i| i.parse::<usize>().ok()), trozos.next()) else {
            return;
        };
        match (campo, trozos.next()) {
            ("+", _) if que == Suceso::Entra => self.anadir_a_mapa(i, cx),
            (_, Some(nombre)) if que == Suceso::Cambia => {
                if let Some(o) = MAPAS.get(i).and_then(|m| m.campos.iter().find(|o| o.clave == campo)) {
                    self.escrita(&Sitio::En { mapa: i, nombre: nombre.into() }, o, texto, cx);
                }
            }
            _ => {}
        }
    }
}
