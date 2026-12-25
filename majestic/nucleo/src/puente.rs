//! El puente de Paper: que los plugins `.jar` de Paper, Spigot y Bukkit funcionen en este motor.
//!
//! Es PatchBukkit con dos arreglos (GPL-3.0; créditos y dirección, en `AVISOS.md`): un plugin nativo que
//! abre dentro del motor un Paper de verdad, sin mundo propio, y le pasa lo que ocurre en el servidor. Paper lo baja él
//! mismo de PaperMC la primera vez. Hace falta Java 25, y se nota: el servidor pasa de unos 40 MB a más de 1 GB. Por eso
//! es opcional y va aparte: sin él no hay Java por ninguna parte.
use crate::{
    motor::{self, Archivo, Ficha},
    plugins::{self, Plugin},
    rutas,
};
use serde::Deserialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// De dónde se baja; se puede cambiar para pruebas.
pub const VARIABLE_ORIGEN: &str = "MAJESTIC_HOST_ORIGEN_PUENTE";
const ORIGEN: &str = "https://github.com/drazydaniel2002-bit/host/releases/download/puente";
const FICHA: &str = "puente.json";
/// La versión puesta en cada servidor, junto a sus datos.
const PUESTO: &str = "majestic-puente.json";
/// La versión de Java que pide.
const JAVA: u32 = 25;
const CONFIG: &str = "patchbukkit.config.toml";
/// Lo que se le deja a Java si no se elige otra cosa, en MB.
pub const MEMORIA: u32 = 1024;

/// Cómo está el puente en un servidor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Estado {
    pub puesto: bool,
    pub version: String,
    /// Está el Java que necesita.
    pub java: bool,
    /// Lo que se le deja a Java, en MB.
    pub memoria: u32,
}

/// El nombre de la biblioteca en `plugins/`.
fn biblioteca() -> String {
    format!("{}patchbukkit{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX)
}

/// Cómo se llama publicada: `puente-paper-windows-x64.dll`.
pub fn archivo() -> String {
    let arquitectura = if std::env::consts::ARCH == "aarch64" { "arm64" } else { "x64" };
    format!("puente-paper-{}-{arquitectura}{}", std::env::consts::OS, std::env::consts::DLL_SUFFIX)
}

pub(crate) fn es_el_puente(ruta: &Path) -> bool {
    ruta.file_name().is_some_and(|n| n.eq_ignore_ascii_case(biblioteca()))
}

pub(crate) fn es_jar(ruta: &Path) -> bool {
    ruta.extension().is_some_and(|f| f.eq_ignore_ascii_case("jar"))
}

fn datos(servidor: &Path) -> PathBuf {
    plugins::carpeta(servidor).join("data").join("patchbukkit")
}

/// Donde van los `.jar`.
pub fn carpeta(servidor: &Path) -> PathBuf {
    datos(servidor).join("patchbukkit-plugins")
}

pub fn puesto(servidor: &Path) -> bool {
    plugins::carpeta(servidor).join(biblioteca()).is_file()
}

pub fn estado(servidor: &Path) -> Estado {
    let ficha: Ficha =
        fs::read(datos(servidor).join(PUESTO)).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
    Estado {
        puesto: puesto(servidor),
        version: ficha.version,
        java: java().is_some(),
        memoria: memoria(servidor).unwrap_or(MEMORIA),
    }
}

/// Los `.jar` del servidor.
pub fn listar(servidor: &Path) -> Vec<Plugin> {
    plugins::listar_en(&carpeta(servidor), |ruta| es_jar(ruta).then_some(false))
}

pub fn anadir(servidor: &Path, archivo: &Path) -> io::Result<()> {
    if !fs::read(archivo)?.starts_with(b"PK") {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "ese archivo no es un .jar"));
    }
    plugins::copiar_a(&carpeta(servidor), archivo)
}

/// La carpeta del Java bajado, si está.
pub fn java() -> Option<PathBuf> {
    java_en(&rutas::java())
}

fn java_en(carpeta: &Path) -> Option<PathBuf> {
    let programa = format!("java{}", std::env::consts::EXE_SUFFIX);
    fs::read_dir(carpeta)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("bin").join(&programa).is_file())
        .max_by_key(|p| p.file_name().map(ToOwned::to_owned))
}

/// Lo que hay que decirle al motor para que el puente encuentre su Java. Sin puente, nada.
pub(crate) fn preparar(servidor: &Path, orden: &mut Command) {
    let Some(java) = java().filter(|_| puesto(servidor)) else { return };
    // En Windows las bibliotecas de Java buscan en el PATH las que traen al lado.
    let mut caminos = vec![java.join("bin")];
    caminos.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths));
    if let Ok(path) = std::env::join_paths(caminos) {
        orden.env("PATH", path);
    }
    orden.env("JAVA_HOME", java);
    // El Paper de dentro escribe en el mismo `logs/latest.log` que el motor y se lo cambia de sitio. Lo que dice ya le llega
    // al motor, que lo apunta en el suyo: aquí se le quita el archivo. La ruta va desde la carpeta del servidor.
    if rutas::escribir(&datos(servidor).join(REGISTRO), REGISTRO_SIN_ARCHIVO.as_bytes()).is_ok() {
        orden.env("LOG4J_CONFIGURATION_FILE", format!("plugins/data/patchbukkit/{REGISTRO}"));
    }
}

const REGISTRO: &str = "majestic-log4j2.xml";
/// `TerminalConsole` es el nombre que el puente busca para quitarlo cuando empieza a pasar los mensajes al motor.
const REGISTRO_SIN_ARCHIVO: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Configuration status="WARN">
  <Appenders>
    <Console name="TerminalConsole" target="SYSTEM_OUT">
      <PatternLayout pattern="[%d{HH:mm:ss} %level]: [%logger{1}] %msg%n"/>
    </Console>
  </Appenders>
  <Loggers>
    <Root level="info">
      <AppenderRef ref="TerminalConsole"/>
    </Root>
  </Loggers>
</Configuration>
"#;

/// Lo que el puente cuenta de sus adentros: más de cinco mil líneas cada vez que se enciende, y entre ellas se pierde lo
/// que dicen los plugins. Está todo en `logs/`.
pub(crate) fn es_ruido(linea: &str) -> bool {
    const SUYO: [&str; 4] = [
        "[PatchBukkit] ",
        "[plugin] Registering Bukkit command",
        "[plugin] Successfully registered command",
        "[plugin] Registered Paper/Spigot event",
    ];
    const FALLOS: [&str; 7] = ["Failed", "failed", " error", "ERROR", "SEVERE", "WARN", "Exception"];
    linea.contains("sun.misc.Unsafe")
        || linea.contains("org.joml.MemUtil")
        || (SUYO.iter().any(|s| linea.contains(s)) && !FALLOS.iter().any(|f| linea.contains(f)))
}

/// Pone el puente: baja Java si no está y la biblioteca que va con este motor. Los `.jar` se añaden después.
pub fn poner(servidor: &Path, mut progreso: impl FnMut(u64, u64) -> bool) -> Result<(), String> {
    let origen = std::env::var(VARIABLE_ORIGEN).ok().filter(|o| !o.is_empty()).unwrap_or_else(|| ORIGEN.into());
    let ficha = motor::publicada_en(&format!("{origen}/{FICHA}"))?;
    let nombre = archivo();
    let datos_de = ficha.archivos.get(&nombre).ok_or("Todavía no hay puente para este sistema.")?;
    if java().is_none() {
        bajar_java(&rutas::java(), &mut progreso)?;
    }
    let destino = plugins::carpeta(servidor).join(biblioteca());
    motor::bajar(&format!("{origen}/{nombre}"), &destino, datos_de, &mut progreso)?;
    let hecho = (|| -> io::Result<()> {
        fs::create_dir_all(carpeta(servidor))?;
        rutas::escribir(&datos(servidor).join(PUESTO), &serde_json::to_vec_pretty(&ficha)?)?;
        if memoria(servidor).is_none() {
            poner_memoria(servidor, MEMORIA)?;
        }
        Ok(())
    })();
    hecho.map_err(|e| format!("No se ha podido preparar: {e}"))
}

/// Lo quita. Los `.jar` y lo que han guardado se quedan, por si se vuelve a poner.
pub fn quitar(servidor: &Path) -> io::Result<()> {
    fs::remove_file(plugins::carpeta(servidor).join(biblioteca()))
}

fn config(servidor: &Path) -> toml_edit::DocumentMut {
    fs::read_to_string(datos(servidor).join(CONFIG)).ok().and_then(|t| t.parse().ok()).unwrap_or_default()
}

/// La memoria que tiene puesta Java, en MB.
fn memoria(servidor: &Path) -> Option<u32> {
    let texto = config(servidor).get("jvm")?.get("max-heap")?.as_str()?.to_ascii_lowercase();
    let numero = |t: &str| t.parse::<u32>().ok();
    match texto.strip_suffix('g') {
        Some(g) => numero(g)?.checked_mul(1024),
        None => numero(texto.strip_suffix('m')?),
    }
}

/// Lo que Java puede llegar a usar. Se nota al reiniciar.
pub fn poner_memoria(servidor: &Path, mb: u32) -> io::Result<()> {
    let mut config = config(servidor);
    let jvm = config.entry("jvm").or_insert_with(toml_edit::table);
    jvm["max-heap"] = toml_edit::value(format!("{mb}M"));
    if jvm.get("extra-args").and_then(|a| a.as_array()).is_none_or(toml_edit::Array::is_empty) {
        // Con poca memoria y un solo mundo que mover, el recolector sencillo gasta menos RAM y no abre más hilos.
        // Y los avisos de Java, en una línea en vez de dos.
        jvm["extra-args"] = toml_edit::value(toml_edit::Array::from_iter([
            "-XX:+UseSerialGC",
            "-Djava.util.logging.SimpleFormatter.format=[%1$tT %4$s]: %5$s%6$s%n",
        ]));
    }
    rutas::escribir(&datos(servidor).join(CONFIG), config.to_string().as_bytes())
}

/// Lo que contesta Adoptium (<https://api.adoptium.net>) sobre la última versión.
#[derive(Deserialize)]
struct DeAdoptium {
    release_name: String,
    binary: BinarioDeAdoptium,
}

#[derive(Deserialize)]
struct BinarioDeAdoptium {
    package: PaqueteDeAdoptium,
}

#[derive(Deserialize)]
struct PaqueteDeAdoptium {
    link: String,
    name: String,
    checksum: String,
    size: u64,
}

/// Baja el Java de Eclipse Temurin (el JRE, sin lo de programar) y lo deja en `destino`.
fn bajar_java(destino: &Path, progreso: &mut impl FnMut(u64, u64) -> bool) -> Result<(), String> {
    let arquitectura = if std::env::consts::ARCH == "aarch64" { "aarch64" } else { "x64" };
    let sistema = if cfg!(target_os = "macos") { "mac" } else { std::env::consts::OS };
    let url = format!(
        "https://api.adoptium.net/v3/assets/latest/{JAVA}/hotspot?architecture={arquitectura}&image_type=jre&os={sistema}&vendor=eclipse"
    );
    let lista: Vec<DeAdoptium> = motor::red()
        .get(&url)
        .call()
        .map_err(|e| format!("No se ha podido preguntar por Java {JAVA} a Adoptium: {}", motor::fallo(&e)))?
        .into_json()
        .map_err(|e| format!("La lista de Java no se entiende: {e}"))?;
    let java = lista.into_iter().next().ok_or(format!("Adoptium no tiene Java {JAVA} para este sistema."))?;
    let paquete = java.binary.package;
    // Solo un nombre de archivo, venga lo que venga de fuera.
    let nombre = Path::new(&paquete.name).file_name().ok_or("Java viene sin nombre de archivo.")?;
    let bajado = destino.join(nombre);
    let datos = Archivo { sha256: paquete.checksum, bytes: paquete.size };
    motor::bajar(&paquete.link, &bajado, &datos, progreso)?;
    let hecho = desempaquetar(&bajado, destino);
    let _ = fs::remove_file(&bajado);
    hecho.map_err(|e| format!("Java {} no se ha podido desempaquetar: {e}", java.release_name))?;
    java_en(destino).map(|_| ()).ok_or_else(|| "Java se ha bajado, pero falta su programa.".into())
}

/// Con el `tar` del sistema: el de Windows 10 y 11 entiende también los `.zip`.
fn desempaquetar(archivo: &Path, destino: &Path) -> io::Result<()> {
    // El de Git para Windows, que puede ir antes en el PATH, no los entiende.
    let programa = std::env::var_os("SystemRoot")
        .filter(|_| cfg!(windows))
        .map_or_else(|| "tar".into(), |r| Path::new(&r).join("System32").join("tar.exe"));
    let mut orden = Command::new(programa);
    orden.arg("-xf").arg(archivo).arg("-C").arg(destino).stdin(Stdio::null());
    crate::sistema::preparar_motor(&mut orden, &[]);
    let salida = orden.output()?;
    if salida.status.success() {
        return Ok(());
    }
    Err(io::Error::other(String::from_utf8_lossy(&salida.stderr).trim().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_jar_van_a_su_carpeta_y_el_puente_no_sale_entre_los_plugins() {
        let d = tempfile::tempdir().unwrap();
        let (servidor, jar, falso) = (d.path().join("s"), d.path().join("Lp.jar"), d.path().join("no.jar"));
        fs::write(&jar, b"PK\x03\x04resto").unwrap();
        fs::write(&falso, b"<html>").unwrap();
        plugins::anadir(&servidor, &jar).unwrap();
        assert!(plugins::anadir(&servidor, &falso).is_err());
        let lista = listar(&servidor);
        assert_eq!(lista.iter().map(|p| (p.nombre.as_str(), p.activo)).collect::<Vec<_>>(), [("Lp.jar", true)]);
        plugins::activar(&lista[0], false).unwrap();
        assert_eq!(listar(&servidor)[0].nombre, "Lp.jar");
        assert!(!listar(&servidor)[0].activo);

        assert!(!puesto(&servidor));
        fs::write(plugins::carpeta(&servidor).join(biblioteca()), b"x").unwrap();
        assert!(puesto(&servidor) && plugins::listar(&servidor).is_empty());
        quitar(&servidor).unwrap();
        assert!(!puesto(&servidor) && listar(&servidor).len() == 1);
    }

    #[test]
    fn se_calla_lo_del_puente_y_no_lo_de_los_plugins() {
        for linea in [
            "17:10:09  INFO [plugin] [PatchBukkit] onSimpleCommandMapRegister: label='lp' prefix='null'",
            "INFO: [PatchBukkit] Patched net.minecraft.world.level.Level with 1 bridge(s): [WorldBridge]",
            "17:10:08  INFO [plugin] Registering Bukkit command 'mspt' from plugin 'paper' (aliases: [])",
            "17:10:10  INFO [plugin] [PatchBukkit] Mirrored command 'jails' to Pumpkin (plugin)",
            "WARNING: sun.misc.Unsafe::objectFieldOffset will be removed in a future release",
        ] {
            assert!(es_ruido(linea), "{linea}");
        }
        for linea in [
            "17:10:09  INFO [plugin] [LuckPerms] Enabling LuckPerms v5.5.95",
            "17:10:09  WARN [plugin] [PatchBukkit] Not implemented: Player#setTitle",
            "17:10:09  INFO [plugin] [PatchBukkit] Failed to load plugin X",
            "17:10:09  INFO [plugin] Using Paper 26.3 build 205 (105 classpath entries)",
        ] {
            assert!(!es_ruido(linea), "{linea}");
        }
    }

    #[test]
    fn la_memoria_se_cambia_sin_tocar_lo_demas() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(memoria(d.path()), None);
        poner_memoria(d.path(), 768).unwrap();
        assert_eq!(memoria(d.path()), Some(768));
        let texto = "# Mío\n[jvm]\n# max-heap = \"2G\"\nmax-heap = \"2G\"\nextra-args = [\"-Dx=1\"]\n\n[plugins]\ndisabled = [\"a\"]\n";
        fs::write(datos(d.path()).join(CONFIG), texto).unwrap();
        assert_eq!(memoria(d.path()), Some(2048));
        poner_memoria(d.path(), 1536).unwrap();
        let ahora = fs::read_to_string(datos(d.path()).join(CONFIG)).unwrap();
        assert_eq!(ahora, texto.replace("max-heap = \"2G\"\nextra", "max-heap = \"1536M\"\nextra"));
    }

    #[test]
    fn se_encuentra_el_java_que_tiene_programa() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(java_en(d.path()), None);
        let programa = format!("java{}", std::env::consts::EXE_SUFFIX);
        for (nombre, con) in [("jdk-25.0.4-jre", true), ("jdk-25.0.5-jre", true), ("jdk-25.0.9-jre", false)] {
            fs::create_dir_all(d.path().join(nombre).join("bin")).unwrap();
            if con {
                fs::write(d.path().join(nombre).join("bin").join(&programa), b"").unwrap();
            }
        }
        assert_eq!(java_en(d.path()), Some(d.path().join("jdk-25.0.5-jre")));
    }
}
