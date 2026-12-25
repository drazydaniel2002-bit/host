//! El panel entero: qué servidores hay, cuál se mira y qué página, y todo lo que hacen los botones. Lo que dibuja cada
//! página está en `paginas/`.
use crate::{
    campo::{Campo, Suceso as DeCampo},
    estilo::*,
    paginas::{
        self,
        archivos::Archivos,
        consola::Consola,
        plugins::{Conocido, Decidir, Tienda},
    },
    piezas::tapar,
    ventana,
    vivo::{Que, Suceso, Vivo},
};
use gpui::{
    AnyElement, ClipboardItem, Context, Entity, ScrollHandle, SharedString, Subscription, Task, Window, div,
    prelude::*, px,
};
use majestic_host_nucleo::{
    ajustes::Ajustes,
    cliente,
    configuracion::Configuracion,
    copias::{self, Copia},
    equipo::Equipo,
    jugadores::{self, Apuntado, Lista},
    motor,
    mundos::{self, Mundo},
    plugins::{self, Plugin},
    protocolo::{Aviso, Estado, Orden},
    puente, red, rutas,
    servidores::{self, Servidor},
};
use std::{
    cell::Cell,
    collections::{BTreeSet, HashMap},
    net::Ipv4Addr,
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

/// Cómo se abre el panel.
#[derive(Clone, Debug)]
pub struct Opciones {
    /// Va dentro de otra ventana (Majestic Launcher): sin marca ni botones de ventana.
    pub dentro: bool,
    /// El programa que entiende `guardian <id>`: el que se queda llevando cada servidor cuando se cierra la ventana.
    pub programa: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pagina {
    Resumen,
    Consola,
    Archivos,
    Configuracion,
    Plugins,
    Jugadores,
    Mundo,
    Rendimiento,
    Red,
    Arranque,
    Automatico,
}

impl Pagina {
    pub const TODAS: [(Self, &'static str); 11] = [
        (Self::Resumen, "Resumen"),
        (Self::Consola, "Consola"),
        (Self::Archivos, "Archivos"),
        (Self::Configuracion, "Configuración"),
        (Self::Plugins, "Plugins"),
        (Self::Jugadores, "Jugadores"),
        (Self::Mundo, "Mundos"),
        (Self::Rendimiento, "Rendimiento"),
        (Self::Red, "Conexión"),
        (Self::Arranque, "Arranque"),
        (Self::Automatico, "Automático"),
    ];
}

/// El motor de este PC.
#[derive(Clone, Debug, PartialEq)]
pub enum Motor {
    Falta,
    Bajando {
        hecho: u64,
        total: u64,
    },
    /// La versión, si se sabe.
    Listo(String),
}

/// Lo que se pregunta encima de todo lo demás.
pub enum Pregunta {
    Nuevo(paginas::nuevo::Nuevo),
    Borrar {
        copias: bool,
    },
    Restaurar(Copia),
    BorrarCopia(Copia),
    Forzar,
    QuitarPlugin(Plugin),
    /// Qué se le deja hacer a un plugin.
    Permisos(Decidir),
    BorrarArchivo {
        ruta: String,
        carpeta: bool,
    },
    /// Otro programa ha cambiado el archivo que se está editando.
    PisarArchivo,
    /// Salir del editor con cambios sin guardar.
    DejarArchivo,
    /// Pasar el mundo a otro formato.
    Formato(&'static str),
    /// En qué se diferencia este motor de los demás.
    Motor,
}

/// Lo que está en el disco del servidor elegido. Se lee en otro hilo.
#[derive(Default)]
pub struct Datos {
    pub copias: Vec<Copia>,
    pub mundos: Vec<Mundo>,
    pub plugins: Vec<Conocido>,
    /// El puente de Paper y sus `.jar`.
    pub puente: puente::Estado,
    pub jars: Vec<Plugin>,
    pub administradores: Vec<Apuntado>,
    pub blanca: Vec<Apuntado>,
    pub vetados: Vec<Apuntado>,
}

/// La configuración del juego mientras se cambia: nada llega al archivo hasta «Guardar».
pub struct Editor {
    pub config: Result<Configuracion, String>,
    pub cambios: BTreeSet<String>,
    /// Lo que está escrito y no vale, por opción.
    pub errores: HashMap<String, String>,
    pub seccion: usize,
    pub avanzadas: bool,
    /// Se ha guardado con el servidor encendido: hasta que se reinicie sigue con lo de antes.
    pub falta_reiniciar: bool,
}

struct Nota {
    n: u64,
    color: u32,
    texto: SharedString,
}

pub struct Panel {
    pub(crate) opciones: Opciones,
    pub(crate) equipo: Equipo,
    pub(crate) ip: Option<Ipv4Addr>,
    pub(crate) servidores: Vec<Servidor>,
    pub(crate) vivos: HashMap<String, Vivo>,
    pub(crate) elegido: Option<String>,
    pub(crate) pagina: Pagina,
    pub(crate) pregunta: Option<Pregunta>,
    pub(crate) motor: Motor,
    /// Hay uno más nuevo publicado.
    pub(crate) motor_nuevo: Option<motor::Ficha>,
    /// Lo que esperaba a que se bajara el motor.
    tras_motor: Option<String>,
    pub(crate) datos: Datos,
    pub(crate) editor: Option<Editor>,
    pub(crate) consola: Consola,
    pub(crate) archivos: Archivos,
    pub(crate) tienda: Tienda,
    /// Se le está preguntando al motor por los plugins que no conoce.
    pub(crate) conociendo: bool,
    pub(crate) campos: HashMap<String, (Entity<Campo>, Subscription)>,
    /// Dónde está el ratón en cada gráfica.
    pub(crate) ratones: HashMap<&'static str, Rc<Cell<Option<f32>>>>,
    pub(crate) scroll: ScrollHandle,
    pub(crate) lista_de: Lista,
    pub(crate) tarea_nueva: paginas::automatico::TareaNueva,
    /// Algo largo en marcha (importar un mundo, restaurar): qué, y cuánto lleva.
    pub(crate) tarea: Option<(SharedString, f32)>,
    /// Lo último que se copió, para decir «Copiado».
    pub(crate) copiado: Option<SharedString>,
    sucesos: async_channel::Sender<Suceso>,
    notas: Vec<Nota>,
    nota: u64,
    _escuchas: Vec<Task<()>>,
}

impl Panel {
    pub fn nuevo(opciones: Opciones, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let (tx, rx) = async_channel::unbounded::<Suceso>();
        let llegan = cx.spawn(async move |yo, cx| {
            while let Ok(primero) = rx.recv().await {
                // Al conectar llegan miles de líneas: se apuntan todas y se dibuja una vez.
                let mut tanda = vec![primero];
                while let (Ok(otro), true) = (rx.try_recv(), tanda.len() < 4096) {
                    tanda.push(otro);
                }
                if yo.update(cx, |yo, cx| yo.apuntar(tanda, cx)).is_err() {
                    break;
                }
            }
        });
        let mira = cx.spawn(async move |yo, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let visto = cx
                    .background_spawn(async {
                        let lista = servidores::listar();
                        let vivos: Vec<String> =
                            lista.iter().filter(|s| cliente::hay_guardian(&s.id)).map(|s| s.id.clone()).collect();
                        (lista, vivos)
                    })
                    .await;
                if yo.update(cx, |yo, cx| yo.poner_servidores(visto.0, &visto.1, cx)).is_err() {
                    break;
                }
            }
        });
        let equipo = Equipo::sin_disco();
        let lista = servidores::listar();
        let motor = match motor::localizar(equipo.avx2) {
            Some(m) => Motor::Listo(m.version),
            None => Motor::Falta,
        };
        let mut yo = Self {
            opciones,
            ip: red::ip_local(),
            equipo,
            servidores: Vec::new(),
            vivos: HashMap::new(),
            elegido: None,
            pagina: Pagina::Resumen,
            pregunta: None,
            motor,
            motor_nuevo: None,
            tras_motor: None,
            datos: Datos::default(),
            editor: None,
            consola: Consola::nueva(),
            archivos: Archivos::default(),
            tienda: Tienda::default(),
            conociendo: false,
            campos: HashMap::new(),
            ratones: HashMap::new(),
            scroll: ScrollHandle::new(),
            lista_de: Lista::Administradores,
            tarea_nueva: paginas::automatico::TareaNueva::default(),
            tarea: None,
            copiado: None,
            sucesos: tx,
            notas: Vec::new(),
            nota: 0,
            _escuchas: vec![llegan, mira],
        };
        let vivos: Vec<String> = lista.iter().filter(|s| cliente::hay_guardian(&s.id)).map(|s| s.id.clone()).collect();
        let solos: Vec<String> = lista
            .iter()
            .filter(|s| !vivos.contains(&s.id) && s.ajustes.as_ref().is_ok_and(|a| a.encender_al_abrir))
            .map(|s| s.id.clone())
            .collect();
        yo.poner_servidores(lista, &vivos, cx);
        for id in solos {
            yo.encender(&id, cx);
        }
        yo.mirar_motor(cx);
        yo.mirar_disco(cx);
        yo
    }

    /// Si el disco es de estado sólido y cuánto le queda: preguntarlo tarda, así que llega después.
    fn mirar_disco(&self, cx: &mut Context<Self>) {
        let mira = cx.background_spawn(async { Equipo::leer(&rutas::servidores()) });
        cx.spawn(async move |yo, cx| {
            let e = mira.await;
            let _ = yo.update(cx, |yo, cx| {
                (yo.equipo.disco_libre, yo.equipo.disco_solido) = (e.disco_libre, e.disco_solido);
                cx.notify();
            });
        })
        .detach();
    }

    // ── Los servidores ──────────────────────────────────────────────────────────────────────────────────────────────

    fn poner_servidores(&mut self, lista: Vec<Servidor>, con_guardian: &[String], cx: &mut Context<Self>) {
        let igual = lista.len() == self.servidores.len()
            && lista.iter().zip(&self.servidores).all(|(a, b)| a.id == b.id && a.ajustes == b.ajustes);
        if !igual {
            self.vivos.retain(|id, _| lista.iter().any(|s| s.id == *id));
            self.servidores = lista;
            cx.notify();
        }
        for id in con_guardian {
            let vivo = self.vivos.entry(id.clone()).or_default();
            if !vivo.conectado() {
                vivo.conectar(id, None, None, self.sucesos.clone());
                cx.notify();
            }
        }
        if self.elegido.as_ref().is_none_or(|id| !self.servidores.iter().any(|s| s.id == *id)) {
            self.elegir(self.servidores.first().map(|s| s.id.clone()), cx);
        }
    }

    pub fn elegir(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.elegido == id && id.is_some() {
            return;
        }
        self.elegido = id;
        self.datos = Datos::default();
        self.campos.retain(|clave, _| clave.starts_with("nuevo:"));
        self.consola.otra();
        self.archivos = Archivos::default();
        self.copiado = None;
        self.leer_config();
        self.refrescar(cx);
        cx.notify();
    }

    pub fn servidor(&self) -> Option<&Servidor> {
        let id = self.elegido.as_ref()?;
        self.servidores.iter().find(|s| s.id == *id)
    }

    /// Lo vivo del elegido; sin guardián, todo apagado.
    pub fn vivo(&self) -> Option<&Vivo> {
        self.vivos.get(self.elegido.as_ref()?)
    }

    pub fn estado(&self) -> Estado {
        self.vivo().map(|v| v.estado.clone()).unwrap_or_default()
    }

    pub fn ajustes(&self) -> Option<&Ajustes> {
        self.servidor()?.ajustes.as_ref().ok()
    }

    /// Cambia algo de `majestic.toml` y se lo dice al guardián.
    pub fn ajustar(&mut self, cambio: impl FnOnce(&mut Ajustes), cx: &mut Context<Self>) {
        let Some(id) = self.elegido.clone() else { return };
        let Some(servidor) = self.servidores.iter_mut().find(|s| s.id == id) else { return };
        let Ok(ajustes) = &mut servidor.ajustes else { return };
        let mut nuevos = ajustes.clone();
        cambio(&mut nuevos);
        if nuevos == *ajustes {
            return;
        }
        match nuevos.guardar(&servidor.carpeta) {
            Ok(()) => {
                // Lo que queda es lo del archivo, ya dentro de sus límites.
                if let Ok(Some(leidos)) = Ajustes::leer(&servidor.carpeta) {
                    nuevos = leidos;
                }
                *ajustes = nuevos;
                if let Some(vivo) = self.vivos.get(&id) {
                    vivo.mandar(Orden::Releer);
                }
            }
            Err(e) => self.error(format!("No se han podido guardar los ajustes: {e}"), cx),
        }
        cx.notify();
    }

    /// Vuelve a leer lo que hay en el disco del elegido.
    pub fn refrescar(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.elegido.clone() else { return };
        let carpeta = rutas::servidor(&id);
        let leer = cx.background_spawn(async move {
            let lista = |l| jugadores::leer(&carpeta, l).unwrap_or_default();
            Datos {
                copias: copias::listar(&copias::carpeta(&id)),
                mundos: mundos::listar(&carpeta),
                plugins: plugins::mirar(&carpeta),
                puente: puente::estado(&carpeta),
                jars: puente::listar(&carpeta),
                administradores: lista(Lista::Administradores),
                blanca: lista(Lista::Blanca),
                vetados: lista(Lista::Vetados),
            }
        });
        let de = self.elegido.clone();
        cx.spawn(async move |yo, cx| {
            let datos = leer.await;
            let _ = yo.update(cx, |yo, cx| {
                if yo.elegido == de {
                    yo.datos = datos;
                    if yo.pagina == Pagina::Archivos && yo.archivos.abierto.is_none() {
                        yo.leer_carpeta(cx);
                    }
                    yo.conocer_plugins(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // ── La configuración ────────────────────────────────────────────────────────────────────────────────────────────

    pub fn leer_config(&mut self) {
        let antes = self.editor.take();
        self.campos.retain(|clave, _| !clave.starts_with("cfg:") && !clave.starts_with("mapa:"));
        self.editor = self.servidor().map(|s| Editor {
            config: Configuracion::leer(&s.carpeta).map_err(|e| e.to_string()),
            cambios: BTreeSet::new(),
            errores: HashMap::new(),
            seccion: antes.as_ref().map_or(0, |e| e.seccion),
            avanzadas: antes.is_some_and(|e| e.avanzadas),
            falta_reiniciar: false,
        });
    }

    pub fn config(&self) -> Option<&Configuracion> {
        self.editor.as_ref()?.config.as_ref().ok()
    }

    /// Guarda los cambios. Devuelve si ha ido bien.
    pub fn guardar_config(&mut self, cx: &mut Context<Self>) -> bool {
        let encendido = self.estado().vivo();
        let Some(editor) = &mut self.editor else { return true };
        if editor.cambios.is_empty() {
            return true;
        }
        let Ok(config) = &mut editor.config else { return false };
        let hecho = if let Some(mal) = editor.errores.values().next() {
            Err(format!("Hay algo que no vale: {mal}"))
        } else {
            config.comprobar().and_then(|()| config.guardar().map_err(|e| format!("No se ha podido guardar: {e}")))
        };
        match hecho {
            Ok(()) => {
                editor.cambios.clear();
                editor.falta_reiniciar |= encendido;
                cx.notify();
                true
            }
            Err(e) => {
                self.error(e, cx);
                false
            }
        }
    }

    // ── Encender y apagar ───────────────────────────────────────────────────────────────────────────────────────────

    pub fn encender(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.elegido.as_deref() == Some(id) && !self.guardar_config(cx) {
            return;
        }
        match self.motor {
            Motor::Listo(_) => {}
            _ => {
                self.tras_motor = Some(id.to_string());
                return self.bajar_motor(cx);
            }
        }
        // Un plugin sin decidir no carga: mejor preguntarlo ahora que descubrirlo dentro del juego.
        if self.elegido.as_deref() == Some(id) && self.decidir_siguiente(true, cx) {
            return;
        }
        self.mandar_abriendo(id, Orden::Encender);
        if let Some(vivo) = self.vivos.get_mut(id) {
            vivo.estado = Estado::Arrancando;
        }
        if let Some(editor) = self.editor.as_mut().filter(|_| self.elegido.as_deref() == Some(id)) {
            editor.falta_reiniciar = false;
        }
        cx.notify();
    }

    pub fn encender_elegido(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.elegido.clone() {
            self.encender(&id, cx);
        }
    }

    pub fn reiniciar(&mut self, cx: &mut Context<Self>) {
        if self.guardar_config(cx) && self.mandar(Orden::Reiniciar) {
            if let Some(editor) = &mut self.editor {
                editor.falta_reiniciar = false;
            }
            cx.notify();
        }
    }

    /// Manda una orden al guardián del elegido, si lo hay.
    pub fn mandar(&self, orden: Orden) -> bool {
        self.vivo().is_some_and(|v| v.mandar(orden))
    }

    /// Manda una orden abriendo antes el guardián si hace falta.
    pub fn mandar_abriendo(&mut self, id: &str, orden: Orden) {
        let vivo = self.vivos.entry(id.to_string()).or_default();
        if !vivo.mandar(orden.clone()) {
            vivo.conectar(id, Some(self.opciones.programa.clone()), Some(orden), self.sucesos.clone());
        }
    }

    pub fn comando(&mut self, texto: impl Into<String>, cx: &mut Context<Self>) {
        if !self.estado().encendido() || !self.mandar(Orden::Comando { texto: texto.into() }) {
            self.error("Enciende el servidor para mandarle comandos.", cx);
        }
    }

    fn apuntar(&mut self, tanda: Vec<Suceso>, cx: &mut Context<Self>) {
        let mut refrescar = false;
        for Suceso { id, vez, que } in tanda {
            let Some(vivo) = self.vivos.get_mut(&id) else { continue };
            let antes = vivo.estado.vivo();
            if !vivo.apuntar(vez, &que) {
                continue;
            }
            let es_este = self.elegido.as_ref() == Some(&id);
            refrescar |= es_este && antes != vivo.estado.vivo();
            let nombre = || self.servidores.iter().find(|s| s.id == id).map_or(id.clone(), |s| s.nombre().to_string());
            use majestic_host_nucleo::protocolo::EstadoCopia;
            match &que {
                Que::Corte => vivo.conectar(&id, None, None, self.sucesos.clone()),
                Que::Fin(Some(e)) => {
                    let texto = format!("{}: {e}", nombre());
                    self.error(texto, cx);
                }
                Que::Aviso(Aviso::Error { texto }) => {
                    let texto = format!("{}: {texto}", nombre());
                    self.error(texto, cx);
                }
                Que::Aviso(Aviso::Estado { estado: Estado::Caido { motivo, .. } }) => {
                    let texto = format!("{} se ha caído: {motivo}", nombre());
                    self.error(texto, cx);
                }
                Que::Aviso(Aviso::Copia { copia }) => match copia {
                    EstadoCopia::Hecha { bytes, .. } => {
                        let texto = format!("Copia de {} hecha: {}", nombre(), crate::piezas::tamano(*bytes));
                        refrescar |= es_este;
                        self.decir(texto, VERDE, cx);
                    }
                    EstadoCopia::Fallo { texto } => {
                        let texto = format!("No se ha podido copiar {}: {texto}", nombre());
                        self.error(texto, cx);
                    }
                    EstadoCopia::Haciendo { .. } => {}
                },
                Que::Aviso(Aviso::Completar { n, desde, opciones }) if es_este => {
                    self.consola.propuestas(*n, *desde, opciones);
                }
                _ => {}
            }
        }
        if refrescar {
            self.refrescar(cx);
        }
        cx.notify();
    }

    // ── El motor ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// Mira si hay un motor más nuevo. Sin conexión no pasa nada: se usa el que hay.
    fn mirar_motor(&mut self, cx: &mut Context<Self>) {
        let mira = cx.background_spawn(async { (motor::publicada().ok(), motor::version_instalada()) });
        cx.spawn(async move |yo, cx| {
            let (publicada, instalada) = mira.await;
            let _ = yo.update(cx, |yo, cx| {
                // Si se usa uno puesto a mano, no se propone cambiarlo.
                if let (Some(p), Some(i)) = (publicada, instalada)
                    && p.version != i.version
                    && yo.motor == Motor::Listo(i.version)
                {
                    yo.motor_nuevo = Some(p);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn bajar_motor(&mut self, cx: &mut Context<Self>) {
        if matches!(self.motor, Motor::Bajando { .. }) {
            return;
        }
        let antes = std::mem::replace(&mut self.motor, Motor::Bajando { hecho: 0, total: 0 });
        cx.notify();
        let avx2 = self.equipo.avx2;
        let (tx, rx) = async_channel::unbounded();
        let baja = cx.background_spawn(async move {
            let ficha = motor::publicada()?;
            let mut dicho = 0;
            motor::instalar(&ficha, avx2, |hecho, total| {
                if hecho - dicho > 1 << 20 || hecho == total {
                    dicho = hecho;
                    let _ = tx.try_send((hecho, total));
                }
                true
            })
        });
        cx.spawn(async move |yo, cx| {
            while let Ok((hecho, total)) = rx.recv().await {
                let puesto = yo.update(cx, |yo, cx| {
                    yo.motor = Motor::Bajando { hecho, total };
                    cx.notify();
                });
                if puesto.is_err() {
                    return;
                }
            }
            let resultado = baja.await;
            let _ = yo.update(cx, |yo, cx| {
                match resultado {
                    Ok(m) => {
                        yo.motor = Motor::Listo(m.version);
                        yo.motor_nuevo = None;
                        yo.conocer_plugins(cx);
                        if let Some(id) = yo.tras_motor.take() {
                            yo.encender(&id, cx);
                        }
                    }
                    Err(e) => {
                        yo.motor = antes;
                        yo.tras_motor = None;
                        yo.error(e, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ── Cosas largas ────────────────────────────────────────────────────────────────────────────────────────────────

    /// Hace algo en otro hilo enseñando cuánto lleva. Al acabar dice `bien` o el error, y vuelve a leer el disco.
    pub fn hacer<T: Send + 'static>(
        &mut self,
        que: impl Into<SharedString>,
        cx: &mut Context<Self>,
        trabajo: impl FnOnce(&dyn Fn(u64, u64)) -> Result<T, String> + Send + 'static,
        bien: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        if self.tarea.is_some() {
            return self.error("Espera a que acabe lo que está haciendo.", cx);
        }
        self.tarea = Some((que.into(), 0.));
        cx.notify();
        let (tx, rx) = async_channel::unbounded();
        let hace = cx.background_spawn(async move {
            let ultimo = Cell::new(0.);
            trabajo(&|hecho, total| {
                let parte = hecho as f32 / total.max(1) as f32;
                if parte - ultimo.get() > 0.01 {
                    ultimo.set(parte);
                    let _ = tx.try_send(parte);
                }
            })
        });
        cx.spawn(async move |yo, cx| {
            while let Ok(parte) = rx.recv().await {
                let _ = yo.update(cx, |yo, cx| {
                    if let Some((_, p)) = &mut yo.tarea {
                        *p = parte;
                    }
                    cx.notify();
                });
            }
            let resultado = hace.await;
            let _ = yo.update(cx, |yo, cx| {
                yo.tarea = None;
                match resultado {
                    Ok(t) => bien(yo, t, cx),
                    Err(e) => yo.error(e, cx),
                }
                yo.refrescar(cx);
                cx.notify();
            });
        })
        .detach();
    }

    // ── Avisos y portapapeles ───────────────────────────────────────────────────────────────────────────────────────

    pub fn decir(&mut self, texto: impl Into<SharedString>, color: u32, cx: &mut Context<Self>) {
        self.nota += 1;
        let n = self.nota;
        self.notas.push(Nota { n, color, texto: texto.into() });
        if self.notas.len() > 4 {
            self.notas.remove(0);
        }
        cx.notify();
        let cuanto = Duration::from_secs(if color == ROJO { 9 } else { 5 });
        cx.spawn(async move |yo, cx| {
            cx.background_executor().timer(cuanto).await;
            let _ = yo.update(cx, |yo, cx| {
                yo.notas.retain(|x| x.n != n);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn error(&mut self, texto: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.decir(texto, ROJO, cx);
    }

    pub fn copiar(&mut self, texto: impl Into<SharedString>, cx: &mut Context<Self>) {
        let texto = texto.into();
        cx.write_to_clipboard(ClipboardItem::new_string(texto.to_string()));
        self.copiado = Some(texto.clone());
        cx.notify();
        cx.spawn(async move |yo, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = yo.update(cx, |yo, cx| {
                if yo.copiado.as_ref() == Some(&texto) {
                    yo.copiado = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // ── Los campos de texto ─────────────────────────────────────────────────────────────────────────────────────────

    /// El campo con esa clave; la primera vez se hace con `texto`. Lo que pase en él llega a [`Self::de_campo`].
    pub fn campo(
        &mut self,
        clave: &str,
        texto: impl FnOnce(&Self) -> String,
        pista: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Campo> {
        if let Some((campo, _)) = self.campos.get(clave) {
            return campo.clone();
        }
        let texto = texto(self);
        let secreto = clave.starts_with("cfg:") && paginas::configuracion::es_secreto(&clave[4..]);
        let campo = cx.new(|cx| {
            let campo = Campo::nuevo(&texto, pista.to_string(), window, cx);
            if secreto {
                campo.secreto()
            } else if clave == "consola:mandar" {
                campo.que_completa()
            } else {
                campo
            }
        });
        let de = clave.to_string();
        let escucha = cx.subscribe_in(&campo, window, move |yo, campo, que: &DeCampo, window, cx| {
            let texto = campo.read(cx).texto().to_string();
            yo.de_campo(&de, &texto, *que, window, cx);
        });
        self.campos.insert(clave.into(), (campo.clone(), escucha));
        campo
    }

    pub fn escrito(&self, clave: &str, cx: &gpui::App) -> String {
        self.campos.get(clave).map(|(c, _)| c.read(cx).texto().to_string()).unwrap_or_default()
    }

    pub fn escribir(&mut self, clave: &str, texto: &str, cx: &mut Context<Self>) {
        if let Some((campo, _)) = self.campos.get(clave) {
            campo.update(cx, |campo, cx| campo.poner(texto, cx));
        }
    }

    fn de_campo(&mut self, clave: &str, texto: &str, que: DeCampo, window: &mut Window, cx: &mut Context<Self>) {
        let (de, resto) = clave.split_once(':').unwrap_or((clave, ""));
        match de {
            "consola" => self.campo_consola(resto, texto, que, cx),
            "cfg" => self.campo_config(resto, texto, que, cx),
            "mapa" => self.campo_mapa(resto, texto, que, cx),
            "nuevo" => self.campo_nuevo(resto, que, cx),
            "arch" => self.campo_archivos(resto, texto, que, cx),
            "tienda" => self.campo_tienda(texto, que, cx),
            "arr" => self.campo_arranque(resto, texto, que, cx),
            "jug" => self.campo_jugadores(texto, que, cx),
            // Los de `majestic.toml` se guardan al salir de ellos o con Intro.
            "aj" if matches!(que, DeCampo::Entra | DeCampo::Sale) => self.campo_ajuste(resto, texto, cx),
            _ => {}
        }
        if que == DeCampo::Escapa {
            window.blur(cx);
        }
        // Lo que cambia es del campo, salvo si aquí se dibuja algo con lo escrito.
        cx.notify();
    }

    pub fn ir(&mut self, pagina: Pagina, cx: &mut Context<Self>) {
        if self.pagina != pagina {
            self.pagina = pagina;
            self.scroll.set_offset(gpui::Point::default());
            self.refrescar(cx);
            cx.notify();
        }
    }

    pub(crate) fn raton(&mut self, de: &'static str) -> Rc<Cell<Option<f32>>> {
        self.ratones.entry(de).or_default().clone()
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        tapar(self.pregunta.is_some());
        let lateral = self.lateral(cx);
        let contenido: AnyElement = if self.servidor().is_none() {
            self.bienvenida(cx).into_any_element()
        } else {
            let cabecera = self.cabecera(cx);
            let sin_decidir = self.aviso_sin_decidir(cx);
            let pagina = self.dibujar_pagina(window, cx);
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(cabecera)
                .children(sin_decidir)
                .child(pagina)
                .into_any_element()
        };
        tapar(false);
        let pregunta = self.dibujar_pregunta(window, cx);
        div()
            .relative()
            .flex()
            .size_full()
            .bg(c(FONDO))
            .font_family(LETRA)
            .text_color(c(TINTA))
            .child(lateral)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .children((!self.opciones.dentro).then(|| {
                        div()
                            .flex()
                            .flex_none()
                            .w_full()
                            .h(px(ventana::ALTO))
                            .child(ventana::arrastre(div().id("arrastre").flex_1().h_full()))
                            .child(ventana::controles())
                    }))
                    .child(contenido),
            )
            .children(pregunta)
            .child(self.avisos_flotantes(cx))
    }
}

impl Panel {
    fn avisos_flotantes(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div().absolute().right(px(20.)).bottom(px(20.)).flex().flex_col().gap(px(10.)).children(self.notas.iter().map(
            |n| {
                let k = n.n;
                div()
                    .id(("nota", k as usize))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .w(px(400.))
                    .px(px(16.))
                    .py(px(13.))
                    .rounded(px(4.))
                    .bg(c(0x1b132b))
                    .border_1()
                    .border_color(ca(n.color, 0.5))
                    .shadow(vec![sombra(0., 8., 24., ca(0x000000, 0.5))])
                    .occlude()
                    .cursor_pointer()
                    .child(icono(if n.color == ROJO { "info" } else { "check" }, 17., c(n.color)))
                    .child(
                        texto(13.5, gpui::FontWeight::MEDIUM, c(TINTA))
                            .flex_1()
                            .min_w_0()
                            .line_height(px(19.))
                            .child(n.texto.clone()),
                    )
                    .on_click(cx.listener(move |yo, _, _, cx| {
                        yo.notas.retain(|x| x.n != k);
                        cx.notify();
                    }))
            },
        ))
    }
}
