//! El guardián de un servidor: un proceso pequeño, sin ventana, que tiene encendido el motor.
//!
//! Vive aparte del panel a propósito: el servidor sigue aunque se cierre Majestic Host (o Majestic Launcher), y si el
//! motor se cae, lo vuelve a encender. Todo pasa por un solo hilo que recibe [`Suceso`]s; los demás solo leen o
//! esperan. El motor habla por su salida estándar y recibe los comandos por la entrada.
use crate::{
    ajustes::{Accion, Ajustes},
    configuracion::{self, Configuracion},
    copias,
    equipo::{self, Equipo},
    motor,
    protocolo::{self, Aviso, DelMotor, Direccion, Estado, EstadoCopia, Jugador, Linea, Medida, Orden, Origen, Router},
    puente, red, rutas, sistema,
    tareas::{self, Reloj},
};
use std::{
    collections::VecDeque,
    fs, io,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Las líneas de consola que se guardan para quien se conecte luego.
const CONSOLA: usize = 3000;
/// Diez minutos de medidas.
const MEDIDAS: usize = 600;
/// Lo que puede esperar un cliente que no lee antes de soltarlo.
const COLA: usize = 8192;
/// Sin servidor encendido ni nadie conectado, el guardián se cierra solo.
const SIN_NADA_QUE_HACER: Duration = Duration::from_secs(20);
/// Una copia espera esto a que el motor termine de guardar.
const ESPERA_GUARDADO: Duration = Duration::from_secs(120);
/// Lo que tarda en volver a encenderse tras una caída; se dobla con cada una de la última hora.
const REINTENTO: u32 = 3;
const LINEA_MOTOR: u64 = 16 * 1024;
const LANGUIDO: Duration = Duration::from_secs(5);

enum Suceso {
    Entra(Cliente),
    Orden(u64, Orden),
    Sale(u64),
    /// Del motor número tal: los de uno ya cerrado no cuentan.
    Linea(u64, String),
    SeCerro(u64),
    Copia(EstadoCopia),
    Router(u64, Router),
}

struct Cliente {
    id: u64,
    cola: SyncSender<Arc<str>>,
    conexion: TcpStream,
    lineas: usize,
}

struct Motor {
    n: u64,
    proceso: Child,
    entrada: ChildStdin,
    abierto: Instant,
    /// La última vez que dijo cómo iba.
    latido: Option<Instant>,
}

/// Lo que se hace cuando el motor termine de apagarse.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Luego {
    Nada,
    Encender,
}

/// Una copia pedida que espera a que el motor guarde.
struct CopiaPendiente {
    automatica: bool,
    nota: String,
    desde: Instant,
}

struct Guardian {
    id: String,
    carpeta: PathBuf,
    ajustes: Ajustes,
    equipo: Equipo,
    tx: Sender<Suceso>,
    clientes: Vec<Cliente>,
    estado: Estado,
    motor: Option<Motor>,
    motores: u64,
    /// Cuándo hay que forzarlo si no se apaga solo.
    limite_apagado: Option<Instant>,
    luego: Luego,
    reintento: Option<Instant>,
    caidas: VecDeque<Instant>,
    /// El último error que dijo el motor: si se cae, es la mejor explicación.
    ultimo_error: String,
    consola: VecDeque<Linea>,
    lineas: u64,
    medidas: VecDeque<Medida>,
    jugadores: Vec<Jugador>,
    /// Ha entrado alguien desde la última copia.
    hubo_gente: bool,
    copia_pendiente: Option<CopiaPendiente>,
    copiando: bool,
    copia_hasta: Instant,
    reloj: Reloj,
    reinicio_en: Option<Instant>,
    router: Router,
    router_vivo: Arc<AtomicBool>,
    router_hilo: Option<thread::JoinHandle<()>>,
    procesos: sysinfo::System,
    despierto: Option<sistema::Despierto>,
    saliendo: bool,
}

fn segundos() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Lleva un servidor hasta que se le diga `Salir` o no quede nada que hacer. Si ya hay un guardián con él, vuelve
/// enseguida sin error.
pub fn llevar(id: &str) -> io::Result<()> {
    let carpeta = rutas::servidor(id);
    let ajustes = Ajustes::leer(&carpeta)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no hay ningún servidor «{id}»")))?;
    // El sistema suelta el candado aunque el guardián muera de golpe: nunca se queda puesto.
    let candado = fs::File::create(carpeta.join("guardian.lock"))?;
    // Quien mira si hay guardián lo coge un instante: solo es de otro guardián si sigue cogido.
    let limite = Instant::now() + Duration::from_secs(1);
    while candado.try_lock().is_err() {
        if Instant::now() > limite {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(20));
    }
    let escucha = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let direccion = Direccion {
        version: protocolo::VERSION,
        puerto: escucha.local_addr()?.port(),
        clave: clave()?,
        pid: std::process::id(),
    };
    escribir_direccion(&carpeta, &direccion)?;

    let (tx, rx) = channel();
    atender(escucha, direccion.clave, tx.clone());
    let equipo = Equipo::leer(&carpeta);
    let mut guardian = Guardian {
        id: id.to_string(),
        ajustes,
        equipo,
        tx,
        clientes: Vec::new(),
        estado: Estado::Apagado,
        motor: None,
        motores: 0,
        limite_apagado: None,
        luego: Luego::Nada,
        reintento: None,
        caidas: VecDeque::new(),
        ultimo_error: String::new(),
        consola: VecDeque::new(),
        lineas: 0,
        medidas: VecDeque::new(),
        jugadores: Vec::new(),
        hubo_gente: false,
        copia_pendiente: None,
        copiando: false,
        copia_hasta: Instant::now(),
        reloj: Reloj::default(),
        reinicio_en: None,
        router: Router::Sin,
        router_vivo: Arc::default(),
        router_hilo: None,
        procesos: sysinfo::System::new(),
        despierto: None,
        saliendo: false,
        carpeta: carpeta.clone(),
    };
    guardian.vivir(&rx);
    let _ = fs::remove_file(carpeta.join(protocolo::ARCHIVO));
    drop(candado);
    Ok(())
}

fn clave() -> io::Result<String> {
    let mut azar = [0u8; 32];
    getrandom::fill(&mut azar).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(azar.iter().map(|b| format!("{b:02x}")).collect())
}

fn escribir_direccion(carpeta: &Path, direccion: &Direccion) -> io::Result<()> {
    let ruta = carpeta.join(protocolo::ARCHIVO);
    // Con sus permisos desde que nace: la clave no se ve ni un momento.
    let _ = fs::remove_file(&ruta);
    let mut opciones = fs::OpenOptions::new();
    opciones.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opciones.mode(0o600);
    }
    let mut archivo = opciones.open(ruta)?;
    archivo.write_all(&serde_json::to_vec(direccion)?)
}

/// Acepta clientes: cada uno, con la clave buena, en sus dos hilos.
fn atender(escucha: TcpListener, clave: String, tx: Sender<Suceso>) {
    let clave: Arc<str> = clave.into();
    thread::spawn(move || {
        for (n, conexion) in escucha.incoming().enumerate() {
            let Ok(conexion) = conexion else { continue };
            let (tx, clave) = (tx.clone(), clave.clone());
            thread::spawn(move || {
                let id = n as u64;
                if cliente(id, conexion, &clave, &tx).is_some() {
                    let _ = tx.send(Suceso::Sale(id));
                }
            });
        }
    });
}

fn iguales(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

/// Lee lo que manda un cliente hasta que se va. `None` si no llegó a entrar.
fn cliente(id: u64, conexion: TcpStream, clave: &str, tx: &Sender<Suceso>) -> Option<()> {
    conexion.set_nodelay(true).ok()?;
    conexion.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut entrada = BufReader::new(conexion.try_clone().ok()?);
    let mut linea = String::new();
    let leer = |entrada: &mut BufReader<TcpStream>, linea: &mut String| {
        linea.clear();
        let n = entrada.take(protocolo::LINEA_MAXIMA).read_line(linea).ok()?;
        (n > 0 && linea.ends_with('\n')).then_some(())
    };
    leer(&mut entrada, &mut linea)?;
    let Ok(Orden::Entrar { clave: suya, lineas }) = serde_json::from_str(&linea) else {
        return None;
    };
    if !iguales(&suya, clave) {
        return None;
    }
    // Ya puede callar cuanto quiera. En Windows cada copia de la conexión guarda su propia espera, así que se quita en
    // la que lee: quitarla en otra dejaba fuera al panel cada cinco segundos.
    entrada.get_ref().set_read_timeout(None).ok()?;
    let (cola, salida) = sync_channel::<Arc<str>>(COLA);
    let mut escritor = conexion.try_clone().ok()?;
    escritor.set_write_timeout(Some(Duration::from_secs(10))).ok()?;
    thread::spawn(move || {
        while let Ok(texto) = salida.recv() {
            // Lo que haya ya en la cola sale de una vez.
            let mut junto = texto.to_string();
            while junto.len() < 64 * 1024
                && let Ok(otro) = salida.try_recv()
            {
                junto.push_str(&otro);
            }
            if escritor.write_all(junto.as_bytes()).is_err() {
                break;
            }
        }
        let _ = escritor.shutdown(std::net::Shutdown::Both);
    });
    tx.send(Suceso::Entra(Cliente { id, cola, conexion, lineas })).ok()?;
    while leer(&mut entrada, &mut linea).is_some() {
        if let Ok(orden) = serde_json::from_str(&linea) {
            tx.send(Suceso::Orden(id, orden)).ok()?;
        }
    }
    Some(())
}

/// Lee una salida del motor línea a línea, sin fiarse de su tamaño ni de que sea texto.
fn seguir(n: u64, salida: impl Read + Send + 'static, tx: Sender<Suceso>, avisar_fin: bool) {
    thread::spawn(move || {
        let mut salida = BufReader::with_capacity(32 * 1024, salida);
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            match (&mut salida).take(LINEA_MOTOR).read_until(b'\n', &mut bytes) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let texto = String::from_utf8_lossy(&bytes);
            let mut texto = texto.trim_end_matches(['\n', '\r']).to_string();
            if bytes.last() != Some(&b'\n') && bytes.len() as u64 == LINEA_MOTOR {
                texto.push('…');
                // El resto de una línea que no hay quien lea.
                while bytes.last() != Some(&b'\n') {
                    bytes.clear();
                    match (&mut salida).take(LINEA_MOTOR).read_until(b'\n', &mut bytes) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                }
            }
            if tx.send(Suceso::Linea(n, texto)).is_err() {
                return;
            }
        }
        if avisar_fin {
            let _ = tx.send(Suceso::SeCerro(n));
        }
    });
}

/// El texto sin los colores ANSI.
pub fn sin_colores(texto: &str) -> String {
    let mut limpio = String::with_capacity(texto.len());
    let mut letras = texto.chars();
    while let Some(c) = letras.next() {
        if c != '\u{1b}' {
            limpio.push(c);
            continue;
        }
        if letras.next() == Some('[') {
            for c in letras.by_ref() {
                if ('\u{40}'..='\u{7e}').contains(&c) {
                    break;
                }
            }
        }
    }
    limpio
}

impl Guardian {
    fn vivir(&mut self, rx: &Receiver<Suceso>) {
        let mut ocioso = Instant::now();
        let mut segundo = Instant::now() + Duration::from_secs(1);
        loop {
            match rx.recv_timeout(segundo.saturating_duration_since(Instant::now())) {
                Ok(suceso) => self.suceso(suceso),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if Instant::now() >= segundo {
                segundo = Instant::now() + Duration::from_secs(1);
                self.cada_segundo();
            }
            let trabajo = self.motor.is_some() || self.reintento.is_some() || self.copiando;
            if self.saliendo && !trabajo {
                break;
            }
            if trabajo || !self.clientes.is_empty() {
                ocioso = Instant::now();
            } else if ocioso.elapsed() > SIN_NADA_QUE_HACER {
                break;
            }
        }
        self.cerrar_router();
        // Que lo último que se dijo llegue antes de cerrar, y que el puerto no se quede abierto en el router.
        self.clientes.clear();
        thread::sleep(Duration::from_millis(100));
        if let Some(hilo) = self.router_hilo.take() {
            let _ = hilo.join();
        }
    }

    fn suceso(&mut self, suceso: Suceso) {
        match suceso {
            Suceso::Entra(cliente) => self.entra(cliente),
            Suceso::Sale(id) => self.clientes.retain(|c| c.id != id),
            Suceso::Orden(id, orden) => {
                if self.clientes.iter().any(|c| c.id == id) {
                    if let Orden::Completar { n, texto } = orden {
                        self.completar(id, n, &texto);
                    } else {
                        self.orden(orden);
                    }
                }
            }
            Suceso::Linea(n, texto) => {
                if self.es_este(n) {
                    self.linea_del_motor(texto);
                }
            }
            Suceso::SeCerro(n) => {
                if self.es_este(n) {
                    self.motor_cerrado();
                }
            }
            Suceso::Copia(copia) => self.copia(copia),
            Suceso::Router(n, router) => {
                if self.es_este(n) {
                    if let Router::Fallo { texto } = &router {
                        self.host(format!("Router: {texto}"));
                    }
                    self.router = router.clone();
                    self.difundir(&Aviso::Router { router });
                }
            }
        }
    }

    fn es_este(&self, n: u64) -> bool {
        self.motor.as_ref().is_some_and(|m| m.n == n)
    }

    // ── Clientes ────────────────────────────────────────────────────────────────────────────────────────────────

    fn entra(&mut self, cliente: Cliente) {
        let mut todo = String::new();
        let mut poner = |aviso: &Aviso| {
            if let Ok(t) = serde_json::to_string(aviso) {
                todo.push_str(&t);
                todo.push('\n');
            }
        };
        poner(&Aviso::Dentro { version: protocolo::VERSION });
        poner(&Aviso::Estado { estado: self.estado.clone() });
        poner(&Aviso::Router { router: self.router.clone() });
        poner(&Aviso::Jugadores { jugadores: self.jugadores.clone() });
        for medida in &self.medidas {
            poner(&Aviso::Medida { medida: *medida });
        }
        for linea in self.consola.iter().skip(self.consola.len().saturating_sub(cliente.lineas)) {
            poner(&Aviso::Linea { linea: linea.clone() });
        }
        if cliente.cola.try_send(todo.into()).is_ok() {
            self.clientes.push(cliente);
        }
    }

    fn difundir(&mut self, aviso: &Aviso) {
        if self.clientes.is_empty() {
            return;
        }
        let Ok(mut texto) = serde_json::to_string(aviso) else { return };
        texto.push('\n');
        let texto: Arc<str> = texto.into();
        // Quien no lee no frena a los demás: se le suelta y que vuelva a conectar.
        self.clientes.retain(|c| {
            let bien = c.cola.try_send(texto.clone()).is_ok();
            if !bien {
                let _ = c.conexion.shutdown(std::net::Shutdown::Both);
            }
            bien
        });
    }

    /// Se lo pregunta al motor, que es quien sabe los comandos que hay, los de los plugins incluidos.
    fn completar(&mut self, cliente: u64, n: u32, texto: &str) {
        if self.estado.encendido() && !texto.contains(char::is_control) {
            self.escribir(&format!("{} {cliente}-{n} {texto}", protocolo::COMPLETAR));
        }
    }

    fn completado(&mut self, de: &str, desde: usize, opciones: Vec<String>) {
        let Some((cliente, n)) = de.split_once('-') else { return };
        let (Ok(cliente), Ok(n)) = (cliente.parse::<u64>(), n.parse()) else { return };
        let Ok(texto) = serde_json::to_string(&Aviso::Completar { n, desde, opciones }) else { return };
        if let Some(c) = self.clientes.iter().find(|c| c.id == cliente) {
            // Si su cola está llena ya no le hace falta: habrá escrito más.
            let _ = c.cola.try_send(format!("{texto}\n").into());
        }
    }

    fn poner_estado(&mut self, estado: Estado) {
        if self.estado != estado {
            self.estado = estado.clone();
            self.difundir(&Aviso::Estado { estado });
        }
    }

    fn linea(&mut self, origen: Origen, texto: String) {
        self.lineas += 1;
        let linea = Linea { n: self.lineas, origen, texto };
        if self.consola.len() == CONSOLA {
            self.consola.pop_front();
        }
        self.consola.push_back(linea.clone());
        self.difundir(&Aviso::Linea { linea });
    }

    /// Algo que dice Majestic Host en la consola.
    fn host(&mut self, texto: impl Into<String>) {
        self.linea(Origen::Host, texto.into());
    }

    fn error(&mut self, texto: impl Into<String>) {
        let texto = texto.into();
        self.host(texto.clone());
        self.difundir(&Aviso::Error { texto });
    }

    // ── Órdenes ─────────────────────────────────────────────────────────────────────────────────────────────────

    fn orden(&mut self, orden: Orden) {
        match orden {
            Orden::Entrar { .. } | Orden::Completar { .. } => {}
            Orden::Encender => {
                self.caidas.clear();
                self.encender();
            }
            Orden::Apagar => {
                self.reintento = None;
                self.apagar(Luego::Nada);
                if self.motor.is_none() {
                    self.poner_estado(Estado::Apagado);
                }
            }
            Orden::Reiniciar => {
                self.caidas.clear();
                if self.motor.is_some() {
                    self.apagar(Luego::Encender);
                } else {
                    self.encender();
                }
            }
            Orden::Forzar => {
                self.reintento = None;
                self.luego = Luego::Nada;
                if let Some(motor) = &mut self.motor {
                    let _ = motor.proceso.kill();
                    self.poner_estado(Estado::Apagando);
                    self.host("Se ha forzado el cierre: lo que no se había guardado se ha perdido.");
                }
            }
            Orden::Comando { texto } => self.comando(&texto),
            Orden::Copiar { nota } => self.pedir_copia(false, nota),
            Orden::Releer => match Ajustes::leer(&self.carpeta) {
                Ok(Some(ajustes)) => {
                    let router = ajustes.red.abrir_router != self.ajustes.red.abrir_router;
                    self.ajustes = ajustes;
                    self.reloj.poner(&self.ajustes.tareas, tareas::ahora());
                    self.copia_hasta = Instant::now() + self.cada_copia();
                    if router && self.estado.encendido() {
                        self.poner_router();
                    }
                }
                Ok(None) => {}
                Err(e) => self.error(format!("Los ajustes no se entienden y siguen los de antes: {e}")),
            },
            Orden::Salir => {
                self.saliendo = true;
                self.reintento = None;
                self.apagar(Luego::Nada);
            }
        }
    }

    fn comando(&mut self, texto: &str) {
        // Una línea es un comando: lo de detrás de un salto sería otro que nadie ha visto.
        let texto = texto.lines().next().unwrap_or_default();
        let texto = texto.trim_matches(|c: char| c.is_whitespace() || c.is_control()).trim_start_matches('/');
        if texto.is_empty() {
            return;
        }
        if !self.estado.vivo() {
            self.error("El servidor está apagado.");
            return;
        }
        self.linea(Origen::Comando, texto.to_string());
        if texto == "stop" {
            self.apagar(Luego::Nada);
        } else {
            self.escribir(texto);
        }
    }

    fn escribir(&mut self, texto: &str) {
        if let Some(motor) = &mut self.motor {
            let bien = motor.entrada.write_all(format!("{texto}\n").as_bytes()).and_then(|()| motor.entrada.flush());
            if bien.is_err() {
                self.host("El motor ya no acepta comandos.");
            }
        }
    }

    // ── El motor ────────────────────────────────────────────────────────────────────────────────────────────────

    fn encender(&mut self) {
        if self.motor.is_some() {
            if self.estado == Estado::Apagando {
                self.luego = Luego::Encender;
            }
            return;
        }
        self.reintento = None;
        if self.copiando {
            self.error("Se está haciendo una copia: enciéndelo cuando termine.");
            return;
        }
        if let Err(motivo) = self.abrir_motor() {
            self.host(motivo.clone());
            self.poner_estado(Estado::Caido { motivo, reintento_s: 0 });
        }
    }

    fn abrir_motor(&mut self) -> Result<(), String> {
        if let Ok(Some(ajustes)) = Ajustes::leer(&self.carpeta) {
            self.ajustes = ajustes;
        }
        let rendimiento = self.ajustes.rendimiento.clone();
        let reparto = equipo::reparto(&rendimiento, &self.equipo);
        let motor = motor::localizar(reparto.avx2).ok_or("El motor no está en este PC: hay que bajarlo primero.")?;
        configuracion::preparar(&self.carpeta, motor.antiguo).map_err(|e| e.to_string())?;
        let mut configuracion = Configuracion::leer(&self.carpeta).map_err(|e| e.to_string())?;
        configuracion.comprobar()?;
        for (direccion, donde, udp) in
            [(configuracion.direccion_java(), "Java", false), (configuracion.direccion_bedrock(), "Bedrock", true)]
        {
            if let Some(direccion) = direccion
                && !(red::puerto_libre(direccion) && (!udp || red::puerto_udp_libre(direccion)))
            {
                return Err(format!(
                    "El puerto {} ya lo usa otro programa (¿otro servidor encendido?). Cámbialo en Conexión → {donde}.",
                    direccion.port()
                ));
            }
        }
        let arranque = self.ajustes.arranque.clone();
        let mut orden = Command::new(&motor.ruta);
        orden.args(&arranque.argumentos).envs(&arranque.variables);
        if arranque.actualizar_mundo {
            orden.arg("--force-upgrade");
        }
        orden
            .current_dir(&self.carpeta)
            .env("MAJESTIC_GUARDIAN", "1")
            .env("MAJESTIC_HILOS", reparto.hilos.to_string())
            .env("MAJESTIC_HILOS_TERRENO", reparto.hilos_terreno.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        puente::preparar(&self.carpeta, &mut orden);
        sistema::preparar_motor(&mut orden, &rendimiento.fijar_a);
        let mut proceso = orden.spawn().map_err(|e| format!("El motor no abre: {e}"))?;
        let (Some(entrada), Some(salida), Some(errores)) =
            (proceso.stdin.take(), proceso.stdout.take(), proceso.stderr.take())
        else {
            let _ = proceso.kill();
            return Err("El motor abrió sin consola.".into());
        };
        self.motores += 1;
        let n = self.motores;
        seguir(n, salida, self.tx.clone(), true);
        seguir(n, errores, self.tx.clone(), false);
        self.host(format!(
            "Encendiendo {} con {} de {} hilos ({} para terreno nuevo){}",
            self.ajustes.nombre,
            reparto.hilos,
            self.equipo.hilos,
            reparto.hilos_terreno,
            if reparto.avx2 { ", motor AVX2" } else { "" },
        ));
        if let Err(e) = sistema::ajustar_motor(&proceso, reparto.prioridad, &rendimiento.fijar_a) {
            self.host(format!("{e}: sigue con la normal."));
        }
        self.motor = Some(Motor { n, proceso, entrada, abierto: Instant::now(), latido: None });
        if arranque.actualizar_mundo {
            // Solo una vez: con el mundo al día no haría nada más que tardar.
            self.host("Se pone al día el mundo entero antes de abrir: puede tardar unos minutos.");
            self.ajustes.arranque.actualizar_mundo = false;
            if let Err(e) = self.ajustes.guardar(&self.carpeta) {
                self.host(format!("No se han podido guardar los ajustes: {e}"));
            }
        }
        self.limite_apagado = None;
        self.luego = Luego::Nada;
        self.ultimo_error.clear();
        self.medidas.clear();
        self.jugadores.clear();
        self.despierto = rendimiento.sin_suspender.then(sistema::Despierto::nuevo);
        self.poner_estado(Estado::Arrancando);
        Ok(())
    }

    fn apagar(&mut self, luego: Luego) {
        self.reinicio_en = None;
        if self.motor.is_none() {
            return;
        }
        self.luego = luego;
        if self.estado != Estado::Apagando {
            self.escribir("stop");
            let espera = Duration::from_secs(self.ajustes.reinicio.espera_apagado_s.into());
            self.limite_apagado = Some(Instant::now() + espera);
            self.poner_estado(Estado::Apagando);
        }
    }

    fn linea_del_motor(&mut self, texto: String) {
        if texto.starts_with(protocolo::MARCA_MOTOR) {
            match protocolo::del_motor(&texto) {
                Some(DelMotor::Medida(medida)) => self.medida(medida),
                Some(DelMotor::Jugadores { lista }) => {
                    self.hubo_gente |= !lista.is_empty();
                    self.jugadores.clone_from(&lista);
                    self.difundir(&Aviso::Jugadores { jugadores: lista });
                }
                Some(DelMotor::Guardado { bien }) => {
                    if !bien {
                        self.host("El motor no pudo guardar todo el mundo: mira los avisos de arriba.");
                    }
                    self.empezar_copia();
                }
                Some(DelMotor::Completar { n, desde, opciones }) => self.completado(&n, desde, opciones),
                None => {}
            }
            return;
        }
        let limpia = sin_colores(&texto);
        if limpia.contains("ERROR") || limpia.contains("panicked") {
            self.ultimo_error = limpia
                .split_once("ERROR")
                .map_or(limpia.as_str(), |(_, m)| m)
                .trim_start_matches([']', ':', ' '])
                .chars()
                .take(300)
                .collect();
        }
        if !puente::es_ruido(&limpia) {
            self.linea(Origen::Motor, texto);
        }
    }

    fn medida(&mut self, mut medida: Medida) {
        let Some(motor) = &mut self.motor else { return };
        motor.latido = Some(Instant::now());
        let pid = sysinfo::Pid::from_u32(motor.proceso.id());
        self.procesos.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&[pid]),
            true,
            sysinfo::ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );
        if let Some(proceso) = self.procesos.process(pid) {
            medida.memoria = proceso.memory();
            medida.cpu = proceso.cpu_usage() / f32::from(self.equipo.hilos.max(1));
        }
        medida.cuando = segundos();
        if self.medidas.len() == MEDIDAS {
            self.medidas.pop_front();
        }
        self.medidas.push_back(medida);
        self.difundir(&Aviso::Medida { medida });
        if self.estado == Estado::Arrancando {
            self.poner_estado(Estado::Encendido { desde: segundos() });
            self.reloj = Reloj::default();
            self.reloj.poner(&self.ajustes.tareas, tareas::ahora());
            self.copia_hasta = Instant::now() + self.cada_copia();
            self.poner_router();
            for comando in self.ajustes.arranque.comandos.clone() {
                self.comando(&comando);
            }
        }
    }

    fn motor_cerrado(&mut self) {
        let Some(mut motor) = self.motor.take() else { return };
        let codigo = motor.proceso.wait().ok();
        let queria = self.estado == Estado::Apagando;
        let bien = codigo.is_some_and(|c| c.success());
        self.cerrar_router();
        self.despierto = None;
        self.limite_apagado = None;
        self.jugadores.clear();
        self.difundir(&Aviso::Jugadores { jugadores: Vec::new() });
        // La copia que esperaba el guardado se hace ahora, con el mundo ya quieto.
        self.empezar_copia();

        if queria || bien {
            self.host("Servidor apagado.");
            self.poner_estado(Estado::Apagado);
            if self.luego == Luego::Encender && !self.saliendo {
                self.luego = Luego::Nada;
                if self.copiando {
                    self.reintento = Some(Instant::now() + Duration::from_secs(1));
                } else {
                    self.encender();
                }
            } else if self.ajustes.copias.al_apagar && !self.copiando && self.toca_copia() {
                self.pedir_copia(true, String::new());
            }
            return;
        }
        let motivo = if self.ultimo_error.is_empty() {
            codigo
                .map_or_else(|| "El motor se cerró de golpe.".into(), |c| format!("El motor se cerró de golpe ({c})."))
        } else {
            std::mem::take(&mut self.ultimo_error)
        };
        let arrancando = self.estado == Estado::Arrancando;
        let hora = Duration::from_secs(3600);
        self.caidas.retain(|c| c.elapsed() < hora);
        self.caidas.push_back(Instant::now());
        let caidas = self.caidas.len() as u32;
        // Si no llega ni a arrancar, repetirlo no lo arregla: puerto ocupado, configuración, disco lleno.
        let otra = self.ajustes.reinicio.si_se_cae
            && !arrancando
            && !self.saliendo
            && caidas <= self.ajustes.reinicio.maximo_por_hora;
        let reintento_s = if otra { (REINTENTO << (caidas - 1).min(5)).min(120) } else { 0 };
        self.host(format!("El servidor se ha caído: {motivo}"));
        if otra {
            self.host(format!("Vuelve a encenderse en {reintento_s} s."));
            self.reintento = Some(Instant::now() + Duration::from_secs(reintento_s.into()));
        }
        self.poner_estado(Estado::Caido { motivo, reintento_s });
    }

    // ── Cada segundo ────────────────────────────────────────────────────────────────────────────────────────────

    fn cada_segundo(&mut self) {
        let ahora = Instant::now();
        // Por si la salida se queda abierta aunque el motor haya terminado.
        if let Some(motor) = &mut self.motor
            && matches!(motor.proceso.try_wait(), Ok(Some(_)))
        {
            self.motor_cerrado();
        }
        if self.limite_apagado.is_some_and(|l| ahora >= l)
            && let Some(motor) = &mut self.motor
        {
            let _ = motor.proceso.kill();
            self.limite_apagado = None;
            self.host("No se apagó a tiempo y se ha forzado el cierre.");
        }
        if self.reintento.is_some_and(|r| ahora >= r) && !self.copiando {
            self.reintento = None;
            self.encender();
        }
        if self.copia_pendiente.as_ref().is_some_and(|c| c.desde.elapsed() > ESPERA_GUARDADO) {
            self.host("El motor tarda mucho en guardar: la copia se hace con lo que hay en el disco.");
            self.empezar_copia();
        }
        self.vigilar();
        if !self.estado.encendido() {
            return;
        }
        if self.reinicio_en.is_some_and(|r| ahora >= r) {
            self.apagar(Luego::Encender);
            return;
        }
        if self.ajustes.copias.activas && ahora >= self.copia_hasta {
            self.copia_hasta = ahora + self.cada_copia();
            if self.toca_copia() {
                self.pedir_copia(true, String::new());
            }
        }
        for tarea in self.reloj.tocan(tareas::ahora()) {
            match tarea.accion {
                Accion::Reiniciar { aviso_s } => {
                    if aviso_s > 0 {
                        self.escribir(&format!("say El servidor se reinicia en {aviso_s} segundos."));
                    }
                    self.reinicio_en = Some(ahora + Duration::from_secs(aviso_s.into()));
                }
                Accion::Comando(texto) => self.comando(&texto),
                Accion::Anuncio(texto) => {
                    let texto = texto.lines().next().unwrap_or_default().to_string();
                    self.escribir(&format!("say {texto}"));
                }
                Accion::Copia => self.pedir_copia(true, String::new()),
            }
        }
    }

    /// Un motor encendido dice cómo va cada segundo. Si calla mucho rato, está colgado.
    fn vigilar(&mut self) {
        let limite = self.ajustes.reinicio.si_se_cuelga_s;
        if limite == 0 || !self.estado.encendido() {
            return;
        }
        let Some(motor) = &mut self.motor else { return };
        let callado = motor.latido.map_or(motor.abierto.elapsed(), |l| l.elapsed());
        if callado > Duration::from_secs(limite.into()) {
            self.ultimo_error = format!("Llevaba {} s sin responder.", callado.as_secs());
            let _ = motor.proceso.kill();
        } else if callado > LANGUIDO && callado < LANGUIDO + Duration::from_secs(1) {
            self.host("El motor lleva 5 s sin responder.");
        }
    }

    // ── Copias ──────────────────────────────────────────────────────────────────────────────────────────────────

    fn cada_copia(&self) -> Duration {
        Duration::from_secs(u64::from(self.ajustes.copias.cada_min) * 60)
    }

    fn toca_copia(&self) -> bool {
        self.hubo_gente || !self.ajustes.copias.solo_con_gente
    }

    fn pedir_copia(&mut self, automatica: bool, nota: String) {
        if self.copiando || self.copia_pendiente.is_some() {
            if !automatica {
                self.error("Ya se está haciendo una copia.");
            }
            return;
        }
        self.copia_pendiente = Some(CopiaPendiente { automatica, nota, desde: Instant::now() });
        self.difundir(&Aviso::Copia { copia: EstadoCopia::Haciendo { hecho: 0, total: 0 } });
        if self.estado.encendido() {
            // Primero se guarda todo y se para el guardado: así la copia es de un solo momento.
            self.escribir(protocolo::GUARDAR);
        } else if self.motor.is_none() {
            self.empezar_copia();
        }
        // Arrancando o apagándose: se hace cuando el motor guarde o se cierre.
    }

    fn empezar_copia(&mut self) {
        let Some(pendiente) = self.copia_pendiente.take() else { return };
        self.copiando = true;
        self.hubo_gente = !self.jugadores.is_empty();
        let (tx, carpeta, destino) = (self.tx.clone(), self.carpeta.clone(), copias::carpeta(&self.id));
        let (nivel, guardar) = (self.ajustes.copias.nivel, self.ajustes.copias.guardar as usize);
        thread::spawn(move || {
            sistema::hilo_de_fondo();
            let mut ultima = Instant::now();
            let peticion = copias::Peticion {
                carpeta: &carpeta,
                destino: &destino,
                automatica: pendiente.automatica,
                nota: &pendiente.nota,
                nivel,
            };
            let hecha = copias::hacer(&peticion, |hecho, total| {
                if ultima.elapsed() > Duration::from_millis(250) {
                    ultima = Instant::now();
                    let _ = tx.send(Suceso::Copia(EstadoCopia::Haciendo { hecho, total }));
                }
                true
            });
            let _ = tx.send(Suceso::Copia(match hecha {
                Ok(copia) => {
                    copias::podar(&destino, guardar);
                    EstadoCopia::Hecha {
                        archivo: copia.archivo.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                        bytes: copia.bytes,
                    }
                }
                Err(e) => EstadoCopia::Fallo { texto: e.to_string() },
            }));
        });
    }

    fn copia(&mut self, copia: EstadoCopia) {
        match &copia {
            EstadoCopia::Haciendo { .. } => {}
            EstadoCopia::Hecha { archivo, bytes } => {
                self.copiando = false;
                let mib = *bytes as f64 / f64::from(1 << 20);
                self.host(format!("Copia hecha: {archivo} ({mib:.1} MB)."));
            }
            EstadoCopia::Fallo { texto } => {
                self.copiando = false;
                self.host(format!("La copia ha fallado: {texto}"));
            }
        }
        if !self.copiando && self.estado.encendido() {
            self.escribir(protocolo::SEGUIR);
        }
        self.difundir(&Aviso::Copia { copia });
    }

    // ── Router ──────────────────────────────────────────────────────────────────────────────────────────────────

    fn poner_router(&mut self) {
        self.cerrar_router();
        let Some(n) = self.motor.as_ref().map(|m| m.n) else { return };
        if !self.ajustes.red.abrir_router {
            return;
        }
        let Ok(configuracion) = Configuracion::leer(&self.carpeta) else { return };
        let mut puertos = Vec::new();
        puertos.extend(configuracion.direccion_java().map(|d| (d.port(), false)));
        if let Some(d) = configuracion.direccion_bedrock() {
            // NetherNet usa el mismo puerto en TCP (para presentarse) y en UDP (para jugar).
            puertos.push((d.port(), true));
            puertos.push((d.port(), false));
        }
        puertos.dedup();
        let Some(&(principal, _)) = puertos.first() else { return };
        self.router = Router::Pidiendo;
        self.difundir(&Aviso::Router { router: Router::Pidiendo });
        let vivo = Arc::new(AtomicBool::new(true));
        self.router_vivo = vivo.clone();
        let tx = self.tx.clone();
        let antes = self.router_hilo.take();
        self.router_hilo = Some(thread::spawn(move || {
            // El de antes cierra sus puertos primero: si no, cerraría los que se abren aquí.
            if let Some(antes) = antes {
                let _ = antes.join();
            }
            while vivo.load(Ordering::Acquire) {
                let mut ip = None;
                let mut fallo = None;
                for (puerto, udp) in &puertos {
                    match red::abrir_en_router(*puerto, *udp) {
                        Ok(fuera) => ip = fuera.or(ip),
                        // El principal decide; los demás son un extra.
                        Err(e) if *puerto == principal && !udp => fallo = Some(e),
                        Err(_) => {}
                    }
                }
                let estado = match (fallo, ip) {
                    (Some(texto), _) => Router::Fallo { texto },
                    (None, Some(ip)) if !red::es_publica(ip) => Router::Fallo {
                        texto: format!(
                            "El puerto está abierto, pero tu operadora comparte tu IP con otras casas ({ip}): desde fuera no se puede entrar. Pídele una IP pública."
                        ),
                    },
                    (None, ip) => Router::Abierto { ip: ip.map(|i| i.to_string()), puerto: principal },
                };
                let bien = !matches!(estado, Router::Fallo { .. });
                if tx.send(Suceso::Router(n, estado)).is_err() {
                    break;
                }
                let hasta = Instant::now() + if bien { red::PERMISO / 2 } else { Duration::from_secs(300) };
                while vivo.load(Ordering::Acquire) && Instant::now() < hasta {
                    thread::sleep(Duration::from_millis(250));
                }
            }
            for (puerto, udp) in puertos {
                red::cerrar_en_router(puerto, udp);
            }
        }));
    }

    fn cerrar_router(&mut self) {
        self.router_vivo.store(false, Ordering::Release);
        if self.router != Router::Sin {
            self.router = Router::Sin;
            self.difundir(&Aviso::Router { router: Router::Sin });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_colores_se_quitan_sin_tocar_el_texto() {
        assert_eq!(sin_colores("\u{1b}[2m10:00\u{1b}[0m \u{1b}[31mERROR\u{1b}[0m: ñ [x]"), "10:00 ERROR: ñ [x]");
        assert_eq!(sin_colores("\u{1b}"), "");
        assert_eq!(sin_colores("a\u{1b}[38;2;1;2;3mb"), "ab");
    }

    #[test]
    fn de_una_linea_enorme_llega_el_principio_y_la_siguiente_entera() {
        let mut salida = vec![b'a'; 3 * LINEA_MOTOR as usize + 5];
        salida.extend_from_slice(b"\nhola\r\nsin fin");
        let (tx, rx) = channel();
        seguir(1, io::Cursor::new(salida), tx, false);
        let lineas: Vec<String> =
            rx.iter().map(|s| if let Suceso::Linea(_, l) = s { l } else { String::new() }).collect();
        assert_eq!((lineas[0].len(), lineas[0].ends_with("a…")), (LINEA_MOTOR as usize + '…'.len_utf8(), true));
        assert_eq!(lineas[1..], ["hola", "sin fin"]);
    }

    /// El panel puede pasarse horas sin mandar nada: solo mira.
    #[test]
    fn a_quien_ha_entrado_y_se_calla_no_se_le_echa() {
        let escucha = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let puerto = escucha.local_addr().unwrap().port();
        let (tx, rx) = channel();
        atender(escucha, "abc".into(), tx);
        let mut panel = TcpStream::connect((Ipv4Addr::LOCALHOST, puerto)).unwrap();
        let entrar = serde_json::to_string(&Orden::Entrar { clave: "abc".into(), lineas: 0 }).unwrap();
        writeln!(panel, "{entrar}").unwrap();
        // Hay que tenerlo cogido: si se suelta, es el guardián quien cierra.
        let Ok(Suceso::Entra(cliente)) = rx.recv_timeout(Duration::from_secs(5)) else { panic!("no entra") };
        assert!(matches!(rx.recv_timeout(Duration::from_secs(7)), Err(RecvTimeoutError::Timeout)), "lo ha echado");
        cliente.cola.send("sigue\n".into()).unwrap();
        let mut linea = String::new();
        BufReader::new(&panel).read_line(&mut linea).unwrap();
        assert_eq!(linea, "sigue\n");
        writeln!(panel, "{}", serde_json::to_string(&Orden::Encender).unwrap()).unwrap();
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Suceso::Orden(0, Orden::Encender))));
        drop(panel);
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Suceso::Sale(0))));
    }

    #[test]
    fn la_clave_se_compara_entera() {
        assert!(iguales("abc", "abc"));
        assert!(!iguales("abc", "abd"));
        assert!(!iguales("abc", "ab"));
        assert_eq!(clave().unwrap().len(), 64);
        assert_ne!(clave().unwrap(), clave().unwrap());
    }
}
