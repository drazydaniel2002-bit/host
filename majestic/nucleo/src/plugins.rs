//! Los plugins de un servidor: los archivos de su carpeta `plugins/`. Uno desactivado se queda ahí con otro final.
//!
//! El motor no pregunta nada con el guardián delante: un plugin que pide permisos y no los tiene decididos no carga.
//! Por eso se deciden aquí, antes de encender: [`describir`] le pide al motor que diga qué es cada plugin (sin abrir un
//! servidor) y [`decidir`] deja la respuesta donde el motor la busca.
use crate::{protocolo::MARCA_MOTOR, puente, rutas, sistema};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs, io,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc::channel,
    },
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

const APAGADO: &str = "desactivado";
/// Las fichas ya sabidas, para no volver a preguntar por un archivo que no ha cambiado.
const FICHAS: &str = "majestic-plugins.json";
/// Donde el motor guarda y busca los permisos decididos de cada plugin.
const DECISIONES: &str = "permission_cache/loaded";
/// Compilar un plugin grande por primera vez en un PC flojo tarda; más que esto es que no contesta.
const ESPERA: Duration = Duration::from_secs(180);
/// No abre más red: la limita a este PC. Se concede siempre.
const SOLO_ESTE_PC: &str = "network.loopback";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    pub ruta: PathBuf,
    pub nombre: String,
    pub bytes: u64,
    pub activo: bool,
    /// Un programa del sistema: tiene el mismo poder que cualquier programa del PC. Los `.wasm` corren encerrados y
    /// piden permiso para cada cosa.
    pub nativo: bool,
}

/// Lo que dice de sí mismo un plugin.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ficha {
    pub nombre: String,
    pub version: String,
    pub autores: Vec<String>,
    pub descripcion: String,
    /// Los plugins que tienen que estar para que cargue.
    pub necesita: Vec<String>,
    pub permisos: Vec<String>,
    /// Firmado por la tienda.
    pub firmado: bool,
}

/// Lo que falta para que un plugin cargue al encender.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Situacion {
    /// Carga.
    Listo,
    /// Pide permisos que nadie ha decidido todavía: no carga hasta entonces.
    FaltaDecidir(Vec<String>),
    /// Se decidió que no.
    Rechazado,
    /// El motor no lo entiende.
    NoVale(String),
    /// Es un programa del sistema: carga sin jaula ni permisos.
    Nativo,
    /// Aún no se le ha preguntado al motor.
    SinMirar,
}

/// Lo que se sabe de un archivo.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Sabido {
    bytes: u64,
    cambiado: u64,
    sha256: String,
    ficha: Option<Ficha>,
    error: String,
}

type Sabidos = BTreeMap<String, Sabido>;

/// Los permisos decididos de un plugin, como los guarda el motor (`crates/pumpkin-core/src/plugin/cache.rs`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Decision {
    granted: Vec<String>,
    denied: Vec<String>,
    load: bool,
    loopback_restricted: bool,
}

pub fn carpeta(servidor: &Path) -> PathBuf {
    servidor.join("plugins")
}

/// Si el motor lo cargaría en este sistema, y si es nativo.
fn clase(ruta: &Path) -> Option<bool> {
    let final_ = ruta.extension()?.to_str()?.to_ascii_lowercase();
    match final_.as_str() {
        "wasm" => Some(false),
        f if f == std::env::consts::DLL_EXTENSION => Some(true),
        _ => None,
    }
}

pub fn listar(servidor: &Path) -> Vec<Plugin> {
    // El puente no es un plugin de los que se quitan y se ponen aquí: tiene su propio sitio.
    listar_en(&carpeta(servidor), |ruta| clase(ruta).filter(|_| !puente::es_el_puente(ruta)))
}

/// Los de una carpeta. `vale` dice si un archivo es un plugin y si es nativo.
pub(crate) fn listar_en(carpeta: &Path, vale: impl Fn(&Path) -> Option<bool>) -> Vec<Plugin> {
    let mut lista: Vec<Plugin> = fs::read_dir(carpeta)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let ruta = e.path();
            let activo = ruta.extension().is_none_or(|f| f != APAGADO);
            let de_verdad = if activo { ruta.clone() } else { ruta.with_extension("") };
            let nativo = vale(&de_verdad)?;
            let bytes = e.metadata().ok().filter(fs::Metadata::is_file)?.len();
            let nombre = de_verdad.file_name()?.to_string_lossy().into_owned();
            Some(Plugin { ruta, nombre, bytes, activo, nativo })
        })
        .collect();
    lista.sort_by_key(|p| p.nombre.to_lowercase());
    lista
}

/// Lo enciende o lo apaga; se nota al reiniciar el servidor.
pub fn activar(plugin: &Plugin, si: bool) -> io::Result<()> {
    if plugin.activo == si {
        return Ok(());
    }
    let nombre = if si { plugin.nombre.clone() } else { format!("{}.{APAGADO}", plugin.nombre) };
    let destino = plugin.ruta.with_file_name(nombre);
    if destino.exists() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, "ya hay otro con ese nombre"));
    }
    fs::rename(&plugin.ruta, destino)
}

/// Copia un archivo a una carpeta de plugins, entero o nada.
pub(crate) fn copiar_a(destino: &Path, archivo: &Path) -> io::Result<()> {
    let nombre = archivo
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "ese archivo no tiene nombre"))?;
    fs::create_dir_all(destino)?;
    let mut parcial = nombre.to_os_string();
    parcial.push(".parcial");
    let parcial = destino.join(parcial);
    fs::copy(archivo, &parcial).and_then(|_| fs::rename(&parcial, destino.join(nombre))).inspect_err(|_| {
        let _ = fs::remove_file(&parcial);
    })
}

/// Copia un plugin a la carpeta del servidor. Si ya estaba, lo cambia por este. Un `.jar` va a la del puente.
pub fn anadir(servidor: &Path, archivo: &Path) -> io::Result<()> {
    if puente::es_jar(archivo) {
        return puente::anadir(servidor, archivo);
    }
    let malo = |t: String| io::Error::new(io::ErrorKind::InvalidInput, t);
    if clase(archivo).is_none() {
        return Err(malo(format!("un plugin termina en .wasm, .jar o .{}", std::env::consts::DLL_EXTENSION)));
    }
    copiar_a(&carpeta(servidor), archivo)
}

fn sabidos(servidor: &Path) -> Sabidos {
    fs::read(servidor.join(FICHAS)).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default()
}

fn cambiado(ruta: &Path) -> u64 {
    fs::metadata(ruta)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Lo sabido de un plugin, si su archivo sigue siendo el mismo.
fn sabido<'a>(sabidos: &'a Sabidos, plugin: &Plugin) -> Option<&'a Sabido> {
    sabidos.get(&plugin.nombre).filter(|s| s.bytes == plugin.bytes && s.cambiado == cambiado(&plugin.ruta))
}

fn decision(servidor: &Path, sha256: &str) -> Option<Decision> {
    let ruta = carpeta(servidor).join(DECISIONES).join(format!("{sha256}.json"));
    serde_json::from_slice(&fs::read(ruta).ok()?).ok()
}

/// Los plugins con su ficha y lo que les falta. No abre el motor: lo que no se sepa sale [`Situacion::SinMirar`].
pub fn mirar(servidor: &Path) -> Vec<(Plugin, Option<Ficha>, Situacion)> {
    let sabidos = sabidos(servidor);
    listar(servidor)
        .into_iter()
        .map(|plugin| {
            if plugin.nativo {
                return (plugin, None, Situacion::Nativo);
            }
            let Some(s) = sabido(&sabidos, &plugin) else { return (plugin, None, Situacion::SinMirar) };
            let Some(ficha) = s.ficha.clone() else {
                return (plugin, None, Situacion::NoVale(s.error.clone()));
            };
            let situacion = situacion(&ficha, decision(servidor, &s.sha256).as_ref());
            (plugin, Some(ficha), situacion)
        })
        .collect()
}

/// Como `check_permissions_cached` en el motor.
fn situacion(ficha: &Ficha, decision: Option<&Decision>) -> Situacion {
    let en_casa = ficha.permisos.iter().any(|p| p == SOLO_ESTE_PC);
    let decidido = |p: &String| {
        decision.is_some_and(|d| {
            let ampliado = d.loopback_restricted && !en_casa && p.starts_with("network.");
            d.denied.contains(p) || (d.granted.contains(p) && !ampliado)
        })
    };
    let faltan: Vec<String> = ficha.permisos.iter().filter(|p| *p != SOLO_ESTE_PC && !decidido(p)).cloned().collect();
    if ficha.permisos.iter().all(|p| p == SOLO_ESTE_PC) {
        Situacion::Listo
    } else if !faltan.is_empty() {
        Situacion::FaltaDecidir(faltan)
    } else if decision.is_none_or(|d| d.load) {
        Situacion::Listo
    } else {
        Situacion::Rechazado
    }
}

/// Lo que se le concedió a un plugin ya decidido.
pub fn concedidos(servidor: &Path, plugin: &Plugin) -> Vec<String> {
    let sabidos = sabidos(servidor);
    sabido(&sabidos, plugin).and_then(|s| decision(servidor, &s.sha256)).map(|d| d.granted).unwrap_or_default()
}

/// Guarda lo que decide el dueño: `concedidos` son los permisos que da; los demás que pide se niegan. Con `cargar` a
/// `false`, el plugin no entra. Vale para ese archivo exacto: si cambia, se vuelve a preguntar.
pub fn decidir(servidor: &Path, plugin: &Plugin, concedidos: &[String], cargar: bool) -> io::Result<()> {
    let sabidos = sabidos(servidor);
    let sin_ficha = || io::Error::other("todavía no se sabe qué pide ese plugin");
    let s = sabido(&sabidos, plugin).ok_or_else(sin_ficha)?;
    let ficha = s.ficha.as_ref().ok_or_else(sin_ficha)?;
    let (granted, denied) =
        ficha.permisos.iter().filter(|p| *p != SOLO_ESTE_PC).cloned().partition(|p| cargar && concedidos.contains(p));
    let decision = Decision {
        granted,
        denied,
        load: cargar,
        loopback_restricted: ficha.permisos.iter().any(|p| p == SOLO_ESTE_PC),
    };
    let ruta = carpeta(servidor).join(DECISIONES).join(format!("{}.json", s.sha256));
    rutas::escribir(&ruta, &serde_json::to_vec_pretty(&decision)?)
}

/// Lo que contesta el motor, una línea por plugin.
#[derive(Deserialize)]
struct Dicho {
    archivo: String,
    bien: bool,
    #[serde(default)]
    error: String,
    #[serde(flatten)]
    ficha: Ficha,
}

/// Le pregunta al motor por los plugins que aún no conoce. No enciende nada: el motor los abre encerrados y sin
/// permisos, dice qué son y se cierra; de paso quedan compilados para el próximo arranque.
pub fn describir(servidor: &Path, motor: &Path) -> io::Result<()> {
    let mut sabidos = sabidos(servidor);
    let lista: Vec<Plugin> = listar(servidor).into_iter().filter(|p| !p.nativo).collect();
    let antes = sabidos.len();
    sabidos.retain(|nombre, _| lista.iter().any(|p| p.nombre == *nombre));
    let nuevos: Vec<&Plugin> = lista.iter().filter(|p| sabido(&sabidos, p).is_none()).collect();
    if nuevos.is_empty() {
        return if sabidos.len() == antes { Ok(()) } else { guardar_sabidos(servidor, &sabidos) };
    }
    let mut mirados = Vec::new();
    for plugin in &nuevos {
        let hecho = Sabido {
            bytes: plugin.bytes,
            cambiado: cambiado(&plugin.ruta),
            sha256: sha256(&plugin.ruta)?,
            error: "El motor no ha contestado por él.".into(),
            ficha: None,
        };
        mirados.push(hecho);
    }
    let rutas: Vec<&Path> = nuevos.iter().map(|p| p.ruta.as_path()).collect();
    for dicho in preguntar_al_motor(motor, &rutas)? {
        let Some(i) = rutas.iter().position(|r| r.to_string_lossy() == dicho.archivo) else { continue };
        if dicho.bien {
            mirados[i].ficha = Some(dicho.ficha);
            mirados[i].error.clear();
        } else {
            mirados[i].error = dicho.error;
        }
    }
    sabidos.extend(nuevos.iter().map(|p| p.nombre.clone()).zip(mirados));
    guardar_sabidos(servidor, &sabidos)
}

/// Para volver a preguntar por uno que no se entendió.
pub fn olvidar(servidor: &Path, plugin: &Plugin) -> io::Result<()> {
    let mut sabidos = sabidos(servidor);
    match sabidos.remove(&plugin.nombre) {
        Some(_) => guardar_sabidos(servidor, &sabidos),
        None => Ok(()),
    }
}

fn guardar_sabidos(servidor: &Path, sabidos: &Sabidos) -> io::Result<()> {
    rutas::escribir(&servidor.join(FICHAS), &serde_json::to_vec_pretty(sabidos)?)
}

fn sha256(ruta: &Path) -> io::Result<String> {
    let mut archivo = fs::File::open(ruta)?;
    let mut suma = Sha256::new();
    let mut trozo = vec![0; 256 << 10];
    loop {
        match archivo.read(&mut trozo)? {
            0 => break,
            n => suma.update(&trozo[..n]),
        }
    }
    Ok(suma.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn preguntar_al_motor(motor: &Path, plugins: &[&Path]) -> io::Result<Vec<Dicho>> {
    // Un motor de antes no entiende la pregunta y abriría un servidor: con `--init-settings` solo escribe su
    // configuración y se cierra, y lo hace en una carpeta aparte.
    static VECES: AtomicU32 = AtomicU32::new(0);
    let vez = VECES.fetch_add(1, Ordering::Relaxed);
    let aparte = std::env::temp_dir().join(format!("majestic-host-{}-{vez}", std::process::id()));
    fs::create_dir_all(&aparte)?;
    let mut orden = Command::new(motor);
    orden
        .arg("--majestic-describir")
        .args(plugins)
        .arg("--init-settings")
        .current_dir(&aparte)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    sistema::preparar_motor(&mut orden, &[]);
    let mut proceso = orden.spawn()?;
    let salida = proceso.stdout.take();
    let (tx, rx) = channel();
    thread::spawn(move || {
        for linea in salida.into_iter().flat_map(|s| BufReader::new(s).lines().map_while(Result::ok)) {
            if let Some(json) = linea.strip_prefix(MARCA_MOTOR)
                && let Ok(dicho) = serde_json::from_str(json)
                && tx.send(dicho).is_err()
            {
                return;
            }
        }
    });
    let limite = Instant::now() + ESPERA;
    let mut dichos = Vec::new();
    while let Ok(dicho) = rx.recv_timeout(limite.saturating_duration_since(Instant::now())) {
        dichos.push(dicho);
    }
    let _ = proceso.kill();
    let _ = proceso.wait();
    let _ = fs::remove_dir_all(&aparte);
    if dichos.is_empty() {
        return Err(io::Error::other(
            "este motor no sabe decir qué pide un plugin: actualízalo en Servidores → Motor y vuelve a probar",
        ));
    }
    Ok(dichos)
}

/// Un permiso en cristiano, y si conviene pensárselo.
pub fn permiso(nombre: &str) -> (&'static str, bool) {
    match nombre {
        "fs.read.data" => ("Leer los archivos de su propia carpeta", false),
        "fs.write.data" => ("Guardar y leer archivos en su propia carpeta", false),
        "network.loopback" => ("Usar la red solo dentro de este PC", false),
        "network.dns" => ("Buscar direcciones de internet por su nombre", false),
        "http.outbound" => ("Conectarse a páginas y servicios de internet", true),
        "network.outbound" => ("Conectarse a cualquier sitio, también de tu red de casa", true),
        "network.tcp" | "network.tcp.connect" => ("Conectarse por TCP a cualquier sitio, también de tu red", true),
        "network.tcp.bind" => ("Abrir un puerto TCP en este PC", true),
        "network.udp" | "network.udp.connect" | "network.udp.outgoingdatagram" => {
            ("Mandar y recibir por UDP a cualquier sitio, también de tu red", true)
        }
        "network.udp.bind" => ("Abrir un puerto UDP en este PC", true),
        "sys.info" | "sys.info.cpu" | "sys.info.ram" | "sys.info.os" => {
            ("Saber qué procesador, memoria y sistema tiene este PC", false)
        }
        "sys.env" => ("Leer todas las variables de entorno: puede haber claves tuyas", true),
        n if n.starts_with("sys.env.") => ("Leer una variable de entorno de este PC", true),
        "server.shutdown" => ("Apagar el servidor", true),
        _ => ("Un permiso que esta versión no conoce", true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sabe(servidor: &Path, permisos: &[&str]) -> Plugin {
        let plugin = listar(servidor).remove(0);
        let sabido = Sabido {
            bytes: plugin.bytes,
            cambiado: cambiado(&plugin.ruta),
            sha256: sha256(&plugin.ruta).unwrap(),
            ficha: Some(Ficha {
                nombre: "Hola".into(),
                permisos: permisos.iter().map(ToString::to_string).collect(),
                ..Ficha::default()
            }),
            error: String::new(),
        };
        guardar_sabidos(servidor, &[(plugin.nombre.clone(), sabido)].into()).unwrap();
        plugin
    }

    #[test]
    fn los_permisos_se_deciden_por_archivo() {
        let dir = tempfile::tempdir().unwrap();
        let servidor = dir.path();
        fs::create_dir_all(carpeta(servidor)).unwrap();
        fs::write(carpeta(servidor).join("Hola.wasm"), "uno").unwrap();
        let como = |s: &Path| mirar(s).remove(0).2;
        assert_eq!(como(servidor), Situacion::SinMirar);

        let plugin = sabe(servidor, &["fs.read.data", "http.outbound"]);
        assert_eq!(como(servidor), Situacion::FaltaDecidir(vec!["fs.read.data".into(), "http.outbound".into()]));
        decidir(servidor, &plugin, &["fs.read.data".into(), "server.shutdown".into()], true).unwrap();
        assert_eq!(como(servidor), Situacion::Listo);
        // Solo se concede lo que pide.
        assert_eq!(concedidos(servidor, &plugin), ["fs.read.data"]);
        // El archivo que busca el motor, con sus nombres.
        let suma: String = Sha256::digest(b"uno").iter().map(|b| format!("{b:02x}")).collect();
        let texto = fs::read(carpeta(servidor).join(DECISIONES).join(format!("{suma}.json"))).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&texto).unwrap();
        assert_eq!(json["granted"][0], "fs.read.data");
        assert_eq!((json["denied"][0].as_str(), json["load"].as_bool()), (Some("http.outbound"), Some(true)));

        decidir(servidor, &plugin, &["fs.read.data".into()], false).unwrap();
        assert_eq!(como(servidor), Situacion::Rechazado);
        assert!(concedidos(servidor, &plugin).is_empty());

        // Otro archivo con el mismo nombre no hereda nada.
        fs::write(carpeta(servidor).join("Hola.wasm"), "otro").unwrap();
        assert_eq!(como(servidor), Situacion::SinMirar);
        sabe(servidor, &["network.loopback"]);
        assert_eq!(como(servidor), Situacion::Listo, "limitarse a este PC no es un permiso");
    }

    #[test]
    fn la_red_de_casa_no_vale_para_la_de_fuera() {
        let ficha = |permisos: &[&str]| Ficha {
            permisos: permisos.iter().map(ToString::to_string).collect(),
            ..Ficha::default()
        };
        let d = Decision {
            granted: vec!["network.tcp".into()],
            load: true,
            loopback_restricted: true,
            ..Decision::default()
        };
        assert_eq!(situacion(&ficha(&["network.tcp", SOLO_ESTE_PC]), Some(&d)), Situacion::Listo);
        assert!(matches!(situacion(&ficha(&["network.tcp"]), Some(&d)), Situacion::FaltaDecidir(_)));
    }

    /// El texto exacto que escribe `describir` en `crates/pumpkin/src/majestic.rs`.
    #[test]
    fn se_entiende_la_ficha_del_motor() {
        let json = r#"{"archivo":"a.wasm","autores":["Ana"],"bien":true,"descripcion":"d","firmado":true,"necesita":[],"nombre":"N","permisos":["sys.env"],"t":"plugin","version":"1"}"#;
        let dicho: Dicho = serde_json::from_str(json).unwrap();
        assert!(dicho.bien && dicho.ficha.firmado);
        assert_eq!((dicho.ficha.nombre.as_str(), dicho.ficha.permisos[0].as_str()), ("N", "sys.env"));
        let dicho: Dicho = serde_json::from_str(r#"{"archivo":"a","bien":false,"error":"no","t":"plugin"}"#).unwrap();
        assert!(!dicho.bien && dicho.error == "no");
    }

    #[test]
    fn se_anaden_se_apagan_y_se_encienden() {
        let dir = tempfile::tempdir().unwrap();
        let archivo = dir.path().join("Hola.wasm");
        fs::write(&archivo, "x").unwrap();
        fs::write(dir.path().join("viejo.jar"), "x").unwrap();
        let servidor = dir.path().join("s");
        assert!(listar(&servidor).is_empty());
        anadir(&servidor, &archivo).unwrap();
        anadir(&servidor, &archivo).unwrap();
        assert!(anadir(&servidor, &dir.path().join("viejo.jar")).unwrap_err().to_string().contains(".jar"));
        fs::create_dir(carpeta(&servidor).join("data")).unwrap();
        let lista = listar(&servidor);
        assert_eq!(lista.len(), 1);
        assert!(lista[0].activo && !lista[0].nativo);
        activar(&lista[0], false).unwrap();
        let apagado = listar(&servidor);
        assert_eq!((apagado[0].nombre.as_str(), apagado[0].activo), ("Hola.wasm", false));
        activar(&apagado[0], true).unwrap();
        assert_eq!(listar(&servidor), lista);
    }
}
