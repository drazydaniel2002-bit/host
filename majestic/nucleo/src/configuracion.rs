//! La configuración del juego (`core.toml`): todas las opciones del motor, con su nombre y su explicación en
//! español ([`crate::configuracion::catalogo`]), y cómo se cambian sin tocar lo demás del archivo.
mod catalogo;

pub use catalogo::{GESTIONADAS, MAPAS, Mapa, Opcion, SECCIONES, Seccion, Tipo, opcion};

use crate::rutas;
use std::{
    fs, io,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::LazyLock,
};
use toml_edit::{Array, DocumentMut, Item, Table, value};

pub const ARCHIVO: &str = "core.toml";
/// Como se llamaba antes. Los motores publicados hasta entonces solo conocen este nombre.
const ANTIGUO: &str = "pumpkin.toml";
/// Lo que escribe el motor en una carpeta vacía (`majestic-motor --init-settings`); el CI comprueba que sigue igual.
const DEFECTO: &str = include_str!("../datos/core.defecto.toml");

static DEFECTOS: LazyLock<DocumentMut> = LazyLock::new(|| DEFECTO.parse().unwrap_or_default());

/// Lo que cambia Majestic Host en un servidor nuevo respecto al motor.
const DE_MAJESTIC: [(&str, Valor); 4] = [
    // Nada sale a servicios que no son de quien lo aloja.
    ("telemetry.enabled", Valor::Si(false)),
    // Las versiones nuevas del motor las da Majestic Host.
    ("update_checker.enabled", Valor::Si(false)),
    ("server_links.bug_report", Valor::Texto(String::new())),
    ("logging.banner", Valor::Si(false)),
];

#[derive(Clone, Debug, PartialEq)]
pub enum Valor {
    Si(bool),
    Entero(i64),
    Decimal(f64),
    Texto(String),
    Lista(Vec<String>),
}

impl Valor {
    /// Como se escribe en un campo de texto.
    pub fn texto(&self) -> String {
        match self {
            Self::Si(v) => if *v { "sí" } else { "no" }.into(),
            Self::Entero(v) => v.to_string(),
            Self::Decimal(v) => v.to_string(),
            Self::Texto(v) => v.clone(),
            Self::Lista(v) => v.join(", "),
        }
    }

    fn de(item: &Item) -> Option<Self> {
        if let Some(v) = item.as_bool() {
            return Some(Self::Si(v));
        }
        if let Some(v) = item.as_integer() {
            return Some(Self::Entero(v));
        }
        if let Some(v) = item.as_float() {
            return Some(Self::Decimal(v));
        }
        if let Some(v) = item.as_str() {
            return Some(Self::Texto(v.into()));
        }
        // Una lista de tablas (los paquetes de Bedrock) no cabe aquí: se cambia en el archivo.
        item.as_array()?.iter().map(|v| v.as_str().map(str::to_string)).collect::<Option<Vec<_>>>().map(Self::Lista)
    }

    fn item(&self) -> Item {
        match self {
            Self::Si(v) => value(*v),
            Self::Entero(v) => value(*v),
            Self::Decimal(v) => value(*v),
            Self::Texto(v) => value(v.as_str()),
            Self::Lista(v) => value(v.iter().map(String::as_str).collect::<Array>()),
        }
    }
}

fn buscar<'a, 'b>(documento: &'a DocumentMut, camino: impl IntoIterator<Item = &'b str>) -> Option<&'a Item> {
    let mut item = documento.as_item();
    for parte in camino {
        item = item.as_table_like()?.get(parte)?;
    }
    Some(item)
}

/// `networking.java.motd`, a trozos.
fn trozos(clave: &str) -> Vec<&str> {
    clave.split('.').collect()
}

/// Dónde está `campo` de lo que se llama `nombre`: el nombre puede llevar puntos y espacios.
fn en_mapa<'a>(mapa: &Mapa, nombre: &'a str, campo: &'a str) -> Vec<&'a str> {
    let mut camino: Vec<&str> = mapa.clave.split('.').collect();
    camino.push(nombre);
    if !campo.is_empty() {
        camino.push(campo);
    }
    camino
}

/// Deja el archivo con el nombre que entiende el motor que se va a encender.
pub fn preparar(carpeta: &Path, motor_antiguo: bool) -> io::Result<()> {
    let (de, a) = if motor_antiguo { (ARCHIVO, ANTIGUO) } else { (ANTIGUO, ARCHIVO) };
    let (de, a) = (carpeta.join(de), carpeta.join(a));
    if de.is_file() && !a.exists() { fs::rename(de, a) } else { Ok(()) }
}

/// Dónde está: con el nombre de ahora o, si solo hay ese, con el de antes.
fn archivo(carpeta: &Path) -> PathBuf {
    let (nuevo, antiguo) = (carpeta.join(ARCHIVO), carpeta.join(ANTIGUO));
    if !nuevo.exists() && antiguo.is_file() { antiguo } else { nuevo }
}

pub struct Configuracion {
    ruta: PathBuf,
    documento: DocumentMut,
}

impl Configuracion {
    /// Una vacía con lo de Majestic: lo que no se diga lo pone el motor.
    pub fn nueva(carpeta: &Path) -> Self {
        let mut nueva = Self { ruta: archivo(carpeta), documento: DocumentMut::new() };
        for (clave, valor) in DE_MAJESTIC {
            nueva.escribir(&trozos(clave), &valor);
        }
        nueva
    }

    pub fn leer(carpeta: &Path) -> io::Result<Self> {
        let ruta = archivo(carpeta);
        let texto = match fs::read_to_string(&ruta) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::nueva(carpeta)),
            Err(e) => return Err(e),
        };
        let documento = texto.parse().map_err(|e: toml_edit::TomlError| {
            io::Error::new(io::ErrorKind::InvalidData, format!("{ARCHIVO} no se entiende: {}", e.to_string().trim()))
        })?;
        Ok(Self { ruta, documento })
    }

    pub fn guardar(&self) -> io::Result<()> {
        rutas::escribir(&self.ruta, self.documento.to_string().as_bytes())
    }

    /// Lo que vale ahora: lo del archivo o, si no está, lo del motor. `None`: opcional sin poner.
    pub fn valor(&self, clave: &str) -> Option<Valor> {
        buscar(&self.documento, clave.split('.')).and_then(Valor::de).or_else(|| Self::defecto(clave))
    }

    /// Lo que trae el motor.
    pub fn defecto(clave: &str) -> Option<Valor> {
        buscar(&DEFECTOS, clave.split('.')).and_then(Valor::de)
    }

    /// Cambia una opción si el valor vale para ella; si no, dice por qué y no toca nada.
    pub fn poner(&mut self, clave: &str, valor: Valor) -> Result<(), String> {
        let opcion = catalogo::opcion(clave).ok_or_else(|| format!("no hay ninguna opción «{clave}»"))?;
        let valor = opcion.revisar(valor)?;
        self.escribir_o_quitar(opcion, &trozos(clave), &valor);
        Ok(())
    }

    /// Lo mismo, desde lo escrito en un campo de texto.
    pub fn poner_texto(&mut self, clave: &str, texto: &str) -> Result<(), String> {
        let opcion = catalogo::opcion(clave).ok_or_else(|| format!("no hay ninguna opción «{clave}»"))?;
        if opcion.opcional && texto.trim().is_empty() {
            self.quitar(clave);
            return Ok(());
        }
        let valor = opcion.leer(texto)?;
        self.poner(clave, valor)
    }

    /// Vuelve a lo que trae el motor.
    pub fn quitar(&mut self, clave: &str) {
        self.quitar_en(&trozos(clave));
    }

    /// Los nombres que hay en un mapa (los comandos cambiados, los enlaces…).
    pub fn nombres(&self, mapa: &Mapa) -> Vec<String> {
        buscar(&self.documento, mapa.clave.split('.'))
            .and_then(Item::as_table_like)
            .map(|t| t.iter().map(|(nombre, _)| nombre.to_string()).collect())
            .unwrap_or_default()
    }

    pub fn valor_en(&self, mapa: &Mapa, nombre: &str, campo: &str) -> Option<Valor> {
        buscar(&self.documento, en_mapa(mapa, nombre, campo)).and_then(Valor::de)
    }

    pub fn poner_en(&mut self, mapa: &Mapa, nombre: &str, campo: &str, valor: Valor) -> Result<(), String> {
        let nombre = nombre.trim();
        if nombre.is_empty() || nombre.chars().any(char::is_control) {
            return Err("falta el nombre".into());
        }
        let opcion = mapa.campos.iter().find(|o| o.clave == campo).ok_or("no hay esa opción")?;
        let valor = opcion.revisar(valor)?;
        self.escribir_o_quitar(opcion, &en_mapa(mapa, nombre, campo), &valor);
        Ok(())
    }

    pub fn quitar_de(&mut self, mapa: &Mapa, nombre: &str) {
        self.quitar_en(&en_mapa(mapa, nombre, ""));
    }

    fn escribir_o_quitar(&mut self, opcion: &Opcion, camino: &[&str], valor: &Valor) {
        if opcion.opcional && matches!(valor, Valor::Texto(t) if t.is_empty()) {
            self.quitar_en(camino);
        } else {
            self.escribir(camino, valor);
        }
    }

    fn quitar_en(&mut self, camino: &[&str]) {
        let Some((ultima, padres)) = camino.split_last() else { return };
        let mut item = self.documento.as_item_mut();
        for parte in padres {
            match item.as_table_like_mut().and_then(|t| t.get_mut(parte)) {
                Some(dentro) => item = dentro,
                None => return,
            }
        }
        if let Some(tabla) = item.as_table_like_mut() {
            tabla.remove(ultima);
        }
    }

    fn escribir(&mut self, camino: &[&str], valor: &Valor) {
        let Some((ultima, padres)) = camino.split_last() else { return };
        let mut tabla: &mut dyn toml_edit::TableLike = self.documento.as_table_mut();
        for parte in padres {
            let dentro = tabla.entry(parte).or_insert_with(|| {
                let mut nueva = Table::new();
                // `[networking]` sin nada propio no se escribe; `[networking.java]`, sí.
                nueva.set_implicit(true);
                Item::Table(nueva)
            });
            if !dentro.is_table_like() {
                *dentro = Item::Table(Table::new());
            }
            match dentro.as_table_like_mut() {
                Some(t) => tabla = t,
                None => return,
            }
        }
        let mut nuevo = valor.item();
        // Se cambia el valor y se deja el comentario que hubiera al lado.
        if let (Some(viejo), Some(v)) = (tabla.get(ultima).and_then(Item::as_value), nuevo.as_value_mut()) {
            *v.decor_mut() = viejo.decor().clone();
        }
        tabla.insert(ultima, nuevo);
    }

    fn si(&self, clave: &str) -> bool {
        self.valor(clave) == Some(Valor::Si(true))
    }

    fn direccion(&self, activada: &str, clave: &str) -> Option<SocketAddr> {
        if !self.si(activada) {
            return None;
        }
        match self.valor(clave)? {
            Valor::Texto(t) => t.parse().ok(),
            _ => None,
        }
    }

    /// Dónde escucha Java, si está activado.
    pub fn direccion_java(&self) -> Option<SocketAddr> {
        self.direccion("networking.java.enabled", "networking.java.address")
    }

    pub fn direccion_bedrock(&self) -> Option<SocketAddr> {
        if !self.si("networking.bedrock.nethernet.enabled") {
            return None;
        }
        self.direccion("networking.bedrock.enabled", "networking.bedrock.nethernet.address")
    }

    /// Dónde preguntar al servidor desde este mismo PC.
    pub fn direccion_local(&self) -> Option<SocketAddr> {
        let mut d = self.direccion_java()?;
        if d.ip().is_unspecified() {
            d.set_ip(IpAddr::V4(Ipv4Addr::LOCALHOST));
        }
        Some(d)
    }

    /// El nombre de la carpeta del mundo.
    pub fn mundo(&self) -> String {
        self.valor("default_level_name").map_or_else(|| "world".into(), |v| v.texto())
    }

    /// Lo que haría que el motor se cerrase al abrir, dicho antes y en claro. Lo que el guardián necesita para manejar
    /// el motor se arregla sin preguntar, y se guarda.
    pub fn comprobar(&mut self) -> Result<(), String> {
        let mut arreglado = false;
        for clave in ["commands.use_console", "logging.enabled"] {
            if !self.si(clave) {
                self.escribir(&trozos(clave), &Valor::Si(true));
                arreglado = true;
            }
        }
        if self.si("commands.use_tty") {
            self.escribir(&["commands", "use_tty"], &Valor::Si(false));
            arreglado = true;
        }
        if arreglado {
            self.guardar().map_err(|e| format!("no se puede escribir {ARCHIVO}: {e}"))?;
        }
        for seccion in SECCIONES {
            for opcion in seccion.opciones {
                if let Some(item) = buscar(&self.documento, opcion.clave.split('.'))
                    && let Some(valor) = Valor::de(item)
                {
                    opcion.revisar(valor).map_err(|e| format!("{} ({}): {e}", opcion.nombre, opcion.clave))?;
                }
            }
        }
        let cuentas = self.si("networking.java.online_mode");
        if cuentas && !self.si("networking.java.encryption") {
            return Err("«Solo cuentas de Minecraft» necesita el cifrado activado (Java → Cifrado).".into());
        }
        if self.si("allow_chat_reports") && !cuentas {
            return Err("«Chat firmado» necesita «Solo cuentas de Minecraft».".into());
        }
        if self.direccion_java().is_none() && self.direccion_bedrock().is_none() {
            return Err("Java y Bedrock están apagados: nadie podría entrar.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn claves(item: &Item, prefijo: &str, salida: &mut BTreeSet<String>) {
        match item.as_table_like() {
            Some(tabla) if !tabla.is_empty() => {
                for (nombre, dentro) in tabla.iter() {
                    let clave = if prefijo.is_empty() { nombre.into() } else { format!("{prefijo}.{nombre}") };
                    claves(dentro, &clave, salida);
                }
            }
            _ => {
                salida.insert(prefijo.to_string());
            }
        }
    }

    /// Ninguna opción del motor se queda sin salir en el panel, y ninguna del panel sobra.
    #[test]
    fn estan_todas_las_opciones_del_motor() {
        assert!(DEFECTOS.len() > 10, "el archivo del motor no se entiende");
        let mut motor = BTreeSet::new();
        claves(DEFECTOS.as_item(), "", &mut motor);
        let catalogo: BTreeSet<String> =
            SECCIONES.iter().flat_map(|s| s.opciones).map(|o| o.clave.to_string()).collect();
        let gestionadas: BTreeSet<String> = GESTIONADAS
            .iter()
            .map(|(c, _)| (*c).to_string())
            .chain(MAPAS.iter().map(|m| m.clave.to_string()))
            .collect();
        let faltan: Vec<_> = motor.iter().filter(|c| !catalogo.contains(*c) && !gestionadas.contains(*c)).collect();
        assert!(faltan.is_empty(), "sin explicar en catalogo.rs: {faltan:?}");
        for opcion in SECCIONES.iter().flat_map(|s| s.opciones) {
            assert!(
                opcion.opcional || motor.contains(opcion.clave),
                "{} no existe en el motor (o es opcional y no lo dice)",
                opcion.clave
            );
        }
        let total: usize = SECCIONES.iter().map(|s| s.opciones.len()).sum();
        assert_eq!(total, catalogo.len(), "hay una clave repetida");
    }

    /// Lo que trae el motor vale según el catálogo: los tipos y los límites son los de verdad.
    #[test]
    fn los_valores_del_motor_valen() {
        for opcion in SECCIONES.iter().flat_map(|s| s.opciones) {
            if let Some(valor) = Configuracion::defecto(opcion.clave) {
                opcion.revisar(valor.clone()).unwrap_or_else(|e| panic!("{}: {e}", opcion.clave));
                assert_eq!(opcion.leer(&opcion.escrito(&valor)).unwrap(), valor, "{}", opcion.clave);
                assert!(!opcion.mostrar(&valor).is_empty() || opcion.escrito(&valor).is_empty());
            }
        }
        let dir = tempfile::tempdir().unwrap();
        Configuracion::nueva(dir.path()).comprobar().unwrap();
    }

    #[test]
    fn cambiar_una_opcion_deja_lo_demas_como_estaba() {
        let dir = tempfile::tempdir().unwrap();
        let antes =
            "# mi servidor\ntps = 20.0 # no tocar\n\n[networking.java]\nmotd = \"hola\" # saludo\nalgo_nuevo = 3\n";
        fs::write(dir.path().join(ARCHIVO), antes).unwrap();
        let mut c = Configuracion::leer(dir.path()).unwrap();
        c.poner_texto("networking.java.motd", "¡Bienvenidos! \"ya\"").unwrap();
        c.poner("networking.java.max_players", Valor::Entero(30)).unwrap();
        c.poner("chat.anti_spam.enabled", Valor::Si(false)).unwrap();
        c.guardar().unwrap();
        let texto = fs::read_to_string(dir.path().join(ARCHIVO)).unwrap();
        assert!(texto.starts_with("# mi servidor\ntps = 20.0 # no tocar\n"));
        assert!(texto.contains("# saludo") && texto.contains("algo_nuevo = 3"));
        assert!(!texto.contains("[networking]\n") && !texto.contains("[chat]\n"));
        let c = Configuracion::leer(dir.path()).unwrap();
        assert_eq!(c.valor("networking.java.motd"), Some(Valor::Texto("¡Bienvenidos! \"ya\"".into())));
        assert_eq!(c.valor("networking.java.max_players"), Some(Valor::Entero(30)));
        assert_eq!(c.valor("chat.anti_spam.enabled"), Some(Valor::Si(false)));
        assert_eq!(c.valor("tps"), Some(Valor::Decimal(20.0)));
    }

    #[test]
    fn lo_que_no_vale_no_se_guarda() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = Configuracion::nueva(dir.path());
        for (clave, malo) in [
            ("networking.java.view_distance", "1"),
            ("networking.java.view_distance", "65"),
            ("networking.java.view_distance", "diez"),
            ("networking.java.address", "25565"),
            ("default_gamemode", "volar"),
            ("tps", "0"),
            ("default_level_name", "../otro"),
            ("no.existe", "1"),
        ] {
            assert!(c.poner_texto(clave, malo).is_err(), "{clave} = {malo}");
        }
        assert_eq!(c.valor("networking.java.view_distance"), Configuracion::defecto("networking.java.view_distance"));
    }

    #[test]
    fn se_avisa_de_lo_que_cerraria_el_motor() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = Configuracion::nueva(dir.path());
        c.poner("networking.java.encryption", Valor::Si(false)).unwrap();
        assert!(c.comprobar().is_err());
        c.poner("networking.java.online_mode", Valor::Si(false)).unwrap();
        c.comprobar().unwrap();
        c.poner("allow_chat_reports", Valor::Si(true)).unwrap();
        assert!(c.comprobar().is_err());
        fs::write(dir.path().join(ARCHIVO), "[networking.java]\nview_distance = 1\n").unwrap();
        assert!(Configuracion::leer(dir.path()).unwrap().comprobar().is_err());
    }

    #[test]
    fn una_opcional_vacia_se_quita() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = Configuracion::nueva(dir.path());
        c.poner_texto("plugins.max_memory_mb", "256").unwrap();
        assert_eq!(c.valor("plugins.max_memory_mb"), Some(Valor::Entero(256)));
        c.poner_texto("plugins.max_memory_mb", " ").unwrap();
        assert_eq!(c.valor("plugins.max_memory_mb"), None);
    }

    #[test]
    fn los_mapas_admiten_nombres_con_puntos_y_espacios() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = Configuracion::nueva(dir.path());
        let mapa = |clave: &str| MAPAS.iter().find(|m| m.clave == clave).unwrap();
        let (comandos, enlaces) = (mapa("commands.overrides"), mapa("server_links.custom"));
        c.poner_en(enlaces, "Nuestro Discord v2.0", "", Valor::Texto("https://x.y".into())).unwrap();
        c.poner_en(comandos, "tp", "enabled", Valor::Si(false)).unwrap();
        c.poner_en(comandos, "tp", "permission_level", Valor::Entero(3)).unwrap();
        assert!(c.poner_en(comandos, "tp", "permission_level", Valor::Entero(9)).is_err());
        assert!(c.poner_en(comandos, " ", "enabled", Valor::Si(true)).is_err());
        c.guardar().unwrap();
        let mut c = Configuracion::leer(dir.path()).unwrap();
        assert_eq!(c.nombres(enlaces), ["Nuestro Discord v2.0"]);
        assert_eq!(c.valor_en(comandos, "tp", "permission_level"), Some(Valor::Entero(3)));
        c.poner_en(comandos, "tp", "permission_level", Valor::Texto(String::new())).unwrap();
        assert_eq!(c.valor_en(comandos, "tp", "permission_level"), None);
        c.quitar_de(comandos, "tp");
        assert!(c.nombres(comandos).is_empty());
        for mapa in MAPAS {
            assert!(SECCIONES.iter().any(|s| s.id == mapa.seccion), "{}", mapa.seccion);
        }
    }

    /// Sin consola ni registro el guardián no podría apagar el servidor.
    #[test]
    fn la_consola_no_se_puede_apagar() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(ARCHIVO), "[commands]\nuse_console = false\n[logging]\nenabled = false\n").unwrap();
        Configuracion::leer(dir.path()).unwrap().comprobar().unwrap();
        let c = Configuracion::leer(dir.path()).unwrap();
        assert!(c.si("commands.use_console") && c.si("logging.enabled") && !c.si("commands.use_tty"));
    }
}
