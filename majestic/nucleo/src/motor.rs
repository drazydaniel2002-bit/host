//! El motor (Majestic Core): cuál toca para este PC, dónde está y cómo se baja.
//!
//! Se busca, por este orden: la variable `MAJESTIC_HOST_MOTOR`, la carpeta `motor/` junto al programa (la versión
//! portátil lo trae ahí) y lo bajado de la Release `motor` del repositorio. Lo bajado se comprueba con su SHA-256.
use crate::rutas;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs, io,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

pub const VARIABLE: &str = "MAJESTIC_HOST_MOTOR";
/// De dónde se baja; se puede cambiar para pruebas o para otro repositorio.
pub const VARIABLE_ORIGEN: &str = "MAJESTIC_HOST_ORIGEN";
const ORIGEN: &str = "https://github.com/drazydaniel2002-bit/host/releases/download/motor";
const FICHA: &str = "motor.json";
/// Ningún motor pasa de aquí: una descarga más grande no es un motor.
const MAXIMO: u64 = 400 << 20;

/// La ficha de una versión publicada.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ficha {
    /// `<versión>-<commit>`: también el nombre de su carpeta.
    pub version: String,
    /// La versión de Minecraft, para enseñarla.
    pub minecraft: String,
    /// El archivo del que lee la configuración. Vacío en los motores de antes de que se llamara así.
    #[serde(default)]
    pub configuracion: String,
    pub archivos: BTreeMap<String, Archivo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Archivo {
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Motor {
    pub ruta: PathBuf,
    /// Vacía si no viene de una Release.
    pub version: String,
    /// Aún no conoce `core.toml`.
    pub antiguo: bool,
}

/// El archivo del motor para este sistema: `majestic-motor-windows-x64-v3.exe`.
pub fn archivo(avx2: bool) -> String {
    let arquitectura = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        otra => otra,
    };
    let v3 = if avx2 && arquitectura == "x64" { "-v3" } else { "" };
    format!("majestic-motor-{}-{arquitectura}{v3}{}", std::env::consts::OS, std::env::consts::EXE_SUFFIX)
}

/// Los que valen, del mejor al peor: el de AVX2 si se puede y el compatible.
fn candidatos(avx2: bool) -> Vec<String> {
    let mut lista = vec![archivo(avx2)];
    if avx2 {
        lista.push(archivo(false));
        lista.dedup();
    }
    lista
}

/// El motor que ya está en este PC.
pub fn localizar(avx2: bool) -> Option<Motor> {
    if let Some(ruta) = std::env::var_os(VARIABLE).filter(|r| !r.is_empty()) {
        let ruta = PathBuf::from(ruta);
        return ruta.is_file().then_some(Motor { ruta, version: String::new(), antiguo: false });
    }
    let junto = rutas::junto_al_programa("motor");
    localizar_en(junto.as_deref(), &rutas::motores(), avx2)
}

fn localizar_en(junto: Option<&Path>, bajados: &Path, avx2: bool) -> Option<Motor> {
    let ficha = instalada(bajados);
    let bajado = ficha.map(|f| (bajados.join(&f.version), Some(f)));
    let sitios = junto.map(|j| (j.to_path_buf(), leer_ficha(&j.join(FICHA)))).into_iter().chain(bajado);
    for (sitio, ficha) in sitios {
        let antiguo = ficha.as_ref().is_some_and(|f| f.configuracion.is_empty());
        let version = ficha.map_or_else(String::new, |f| f.version);
        for nombre in candidatos(avx2) {
            let ruta = sitio.join(nombre);
            if ruta.is_file() {
                return Some(Motor { ruta, version, antiguo });
            }
        }
    }
    None
}

fn leer_ficha(ruta: &Path) -> Option<Ficha> {
    let ficha: Ficha = serde_json::from_slice(&fs::read(ruta).ok()?).ok()?;
    version_valida(&ficha.version).then_some(ficha)
}

/// Es el nombre de una carpeta: nada que salga de ella.
fn version_valida(version: &str) -> bool {
    (1..=80).contains(&version.len())
        && version.bytes().all(|b| b.is_ascii_alphanumeric() || b".-+_".contains(&b))
        && !version.starts_with('.')
}

fn instalada(bajados: &Path) -> Option<Ficha> {
    leer_ficha(&bajados.join(FICHA))
}

/// La versión bajada, si hay.
pub fn version_instalada() -> Option<Ficha> {
    instalada(&rutas::motores())
}

fn origen() -> String {
    std::env::var(VARIABLE_ORIGEN)
        .ok()
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| ORIGEN.into())
        .trim_end_matches('/')
        .to_string()
}

pub(crate) fn red() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .user_agent("majestic-host")
        .build()
}

pub(crate) fn fallo(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Status(404, _) => "Todavía no está publicado para este sistema.".into(),
        ureq::Error::Status(n, _) => format!("GitHub contestó con el error {n}."),
        ureq::Error::Transport(t) => format!("No hay conexión con GitHub: {t}"),
    }
}

/// La última versión publicada.
pub fn publicada() -> Result<Ficha, String> {
    publicada_en(&format!("{}/{FICHA}", origen()))
}

/// La ficha que hay en esa dirección.
pub(crate) fn publicada_en(url: &str) -> Result<Ficha, String> {
    let ficha: Ficha = red()
        .get(url)
        .call()
        .map_err(|e| fallo(&e))?
        .into_json()
        .map_err(|e| format!("La ficha publicada no se entiende: {e}"))?;
    if version_valida(&ficha.version) {
        Ok(ficha)
    } else {
        Err("La ficha publicada trae una versión que no vale.".into())
    }
}

/// Baja un archivo a `ruta` y no lo deja ahí si no es exactamente el que dice `datos`.
pub(crate) fn bajar(
    url: &str,
    ruta: &Path,
    datos: &Archivo,
    progreso: impl FnMut(u64, u64) -> bool,
) -> Result<(), String> {
    let respuesta = red().get(url).call().map_err(|e| fallo(&e))?;
    recibir(ruta, datos, respuesta.into_reader(), progreso).map_err(|e| format!("La descarga no ha ido bien: {e}"))
}

/// Baja la versión de la ficha y la deja puesta. `progreso` recibe lo bajado y el total; si devuelve `false`, se deja.
pub fn instalar(ficha: &Ficha, avx2: bool, progreso: impl FnMut(u64, u64) -> bool) -> Result<Motor, String> {
    let (nombre, datos) = candidatos(avx2)
        .into_iter()
        .find_map(|n| ficha.archivos.get(&n).cloned().map(|a| (n, a)))
        .ok_or("Todavía no hay un motor publicado para este sistema.")?;
    let respuesta = red().get(&format!("{}/{nombre}", origen())).call().map_err(|e| fallo(&e))?;
    poner(&rutas::motores(), ficha, &nombre, &datos, respuesta.into_reader(), progreso)
}

/// Guarda lo que llega comprobando su tamaño y su SHA-256. Hasta que está entero y bien no toma su nombre.
fn recibir(
    ruta: &Path,
    datos: &Archivo,
    mut de: impl Read,
    mut progreso: impl FnMut(u64, u64) -> bool,
) -> io::Result<()> {
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    let parcial = ruta.with_file_name(format!("{nombre}.{}.parcial", std::process::id()));
    let bajado = (|| -> io::Result<()> {
        if let Some(carpeta) = ruta.parent() {
            fs::create_dir_all(carpeta)?;
        }
        let mut salida = fs::File::create(&parcial)?;
        let mut suma = Sha256::new();
        let (mut hecho, mut trozo) = (0u64, vec![0; 256 << 10]);
        loop {
            let n = de.read(&mut trozo)?;
            if n == 0 {
                break;
            }
            hecho += n as u64;
            if hecho > datos.bytes.min(MAXIMO) {
                return Err(io::Error::other("la descarga es más grande de lo que dice su ficha"));
            }
            suma.update(&trozo[..n]);
            salida.write_all(&trozo[..n])?;
            if !progreso(hecho, datos.bytes) {
                return Err(io::Error::other("cancelada"));
            }
        }
        let suma: String = suma.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if hecho != datos.bytes || !suma.eq_ignore_ascii_case(&datos.sha256) {
            return Err(io::Error::other("la descarga llegó dañada; prueba otra vez"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            salida.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
        salida.sync_all()?;
        drop(salida);
        fs::rename(&parcial, ruta)
    })();
    if bajado.is_err() {
        let _ = fs::remove_file(&parcial);
    }
    bajado
}

fn poner(
    motores: &Path,
    ficha: &Ficha,
    nombre: &str,
    datos: &Archivo,
    de: impl Read,
    progreso: impl FnMut(u64, u64) -> bool,
) -> Result<Motor, String> {
    let ruta = motores.join(&ficha.version).join(nombre);
    recibir(&ruta, datos, de, progreso).map_err(|e| format!("No se pudo bajar el motor: {e}"))?;
    // La ficha, lo último: hasta aquí se sigue usando el de antes.
    let texto = serde_json::to_vec_pretty(ficha).map_err(|e| e.to_string())?;
    rutas::escribir(&motores.join(FICHA), &texto).map_err(|e| e.to_string())?;
    // Las versiones viejas se borran; en Windows, la que aún esté en marcha no se deja y se queda para la próxima.
    for vieja in fs::read_dir(motores).into_iter().flatten().flatten() {
        if vieja.path().is_dir() && vieja.file_name() != ficha.version.as_str() {
            let _ = fs::remove_dir_all(vieja.path());
        }
    }
    Ok(Motor { ruta, version: ficha.version.clone(), antiguo: ficha.configuracion.is_empty() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ficha(version: &str, nombre: &str, contenido: &[u8]) -> (Ficha, Archivo) {
        let suma: String = Sha256::digest(contenido).iter().map(|b| format!("{b:02x}")).collect();
        let datos = Archivo { sha256: suma, bytes: contenido.len() as u64 };
        let ficha = Ficha {
            version: version.into(),
            minecraft: "26.4.1".into(),
            configuracion: "core.toml".into(),
            archivos: BTreeMap::from([(nombre.to_string(), datos.clone())]),
        };
        (ficha, datos)
    }

    #[test]
    fn se_instala_se_encuentra_y_la_nueva_sustituye_a_la_vieja() {
        let dir = tempfile::tempdir().unwrap();
        let nombre = archivo(false);
        for version in ["0.1-aaa", "0.2-bbb"] {
            let (f, d) = ficha(version, &nombre, version.as_bytes());
            poner(dir.path(), &f, &nombre, &d, version.as_bytes(), |_, _| true).unwrap();
        }
        // Aunque el PC tenga AVX2, si solo está el compatible se usa ese.
        let motor = localizar_en(None, dir.path(), true).unwrap();
        assert_eq!(motor.version, "0.2-bbb");
        assert_eq!(fs::read(&motor.ruta).unwrap(), b"0.2-bbb");
        assert!(!dir.path().join("0.1-aaa").exists());
    }

    #[test]
    fn una_descarga_mala_deja_el_de_antes() {
        let dir = tempfile::tempdir().unwrap();
        let nombre = archivo(false);
        let (f, d) = ficha("1-a", &nombre, b"bueno");
        poner(dir.path(), &f, &nombre, &d, &b"bueno"[..], |_, _| true).unwrap();
        let (f2, d2) = ficha("2-b", &nombre, b"nuevo");
        for malo in [&b"malos"[..], b"nue", b"nuevo y mas"] {
            assert!(poner(dir.path(), &f2, &nombre, &d2, malo, |_, _| true).is_err());
        }
        assert!(poner(dir.path(), &f2, &nombre, &d2, &b"nuevo"[..], |_, _| false).is_err());
        assert_eq!(localizar_en(None, dir.path(), false).unwrap().version, "1-a");
        assert_eq!(fs::read_dir(dir.path().join("2-b")).unwrap().count(), 0);
    }

    #[test]
    fn el_de_al_lado_del_programa_manda() {
        let dir = tempfile::tempdir().unwrap();
        let junto = dir.path().join("motor");
        fs::create_dir_all(&junto).unwrap();
        fs::write(junto.join(archivo(false)), b"x").unwrap();
        assert_eq!(
            localizar_en(Some(&junto), &dir.path().join("bajados"), false).unwrap().ruta,
            junto.join(archivo(false))
        );
    }

    #[test]
    fn una_version_no_puede_salir_de_su_carpeta() {
        for mala in ["", "..", "../x", "a/b", "a\\b", ".oculta"] {
            assert!(!version_valida(mala), "{mala}");
        }
        assert!(version_valida("0.3.0+26.4.1-26.70-731287d"));
    }
}
