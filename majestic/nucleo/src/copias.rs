//! Copias del mundo: un `.tar.zst` con el mundo, los jugadores y la configuración.
use crate::{ajustes, rutas};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs, io,
    io::{Read, Seek},
    path::{Path, PathBuf},
};

const FINAL: &str = ".tar.zst";
const FECHA: &str = "%Y-%m-%d_%H-%M-%S";
/// Hasta aquí un archivo se lee entero antes de guardarlo; los trozos de mundo no llegan ni de lejos.
const ENTERO: u64 = 128 << 20;
/// Lo que no es del servidor sino de esta sesión o se vuelve a hacer solo.
const FUERA: [&str; 6] = ["guardian.json", "guardian.lock", "session.lock", "logs", "latest.log", "crash-reports"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copia {
    pub archivo: PathBuf,
    /// Hora del PC: `2026-12-25 05:30:00`.
    pub cuando: String,
    pub bytes: u64,
    pub automatica: bool,
    pub nota: String,
}

impl Copia {
    pub fn nombre(&self) -> &str {
        self.archivo.file_name().and_then(|n| n.to_str()).unwrap_or_default()
    }
}

/// Qué se copia y cómo.
pub struct Peticion<'a> {
    pub carpeta: &'a Path,
    pub destino: &'a Path,
    pub automatica: bool,
    pub nota: &'a str,
    pub nivel: i32,
}

fn limpia(nota: &str) -> String {
    let nota: String = nota.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { ' ' }).collect();
    let nota = nota.split_whitespace().collect::<Vec<_>>().join("-");
    nota.chars().take(40).collect()
}

fn archivos(carpeta: &Path) -> io::Result<Vec<(PathBuf, u64)>> {
    fn entra(base: &Path, en: &Path, salida: &mut Vec<(PathBuf, u64)>) -> io::Result<()> {
        for entrada in fs::read_dir(en)? {
            let entrada = entrada?;
            let nombre = entrada.file_name();
            let nombre = nombre.to_string_lossy();
            if FUERA.contains(&nombre.as_ref()) || nombre.starts_with('.') || nombre.ends_with(".nuevo") {
                continue;
            }
            let ruta = entrada.path();
            // Los enlaces no se siguen: podrían llevar a cualquier parte del disco.
            let tipo = entrada.file_type()?;
            if tipo.is_dir() {
                entra(base, &ruta, salida)?;
            } else if tipo.is_file() {
                let bytes = match entrada.metadata() {
                    Ok(m) => m.len(),
                    // El servidor lo ha borrado mientras tanto.
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(e),
                };
                if let Ok(relativa) = ruta.strip_prefix(base) {
                    salida.push((relativa.to_path_buf(), bytes));
                }
            }
        }
        Ok(())
    }
    let mut salida = Vec::new();
    entra(carpeta, carpeta, &mut salida)?;
    salida.sort();
    Ok(salida)
}

/// El archivo tal como estaba en un momento: el motor puede escribir en un trozo de mundo mientras se copia (alguien se
/// aleja y ese terreno se descarga), y media versión de cada no vale. Se lee hasta que dos lecturas seguidas coinciden.
fn quieto(archivo: &mut fs::File) -> io::Result<Vec<u8>> {
    let mut antes = Vec::new();
    archivo.read_to_end(&mut antes)?;
    for _ in 0..20 {
        archivo.rewind()?;
        let mut ahora = Vec::with_capacity(antes.len());
        archivo.read_to_end(&mut ahora)?;
        if ahora == antes {
            return Ok(ahora);
        }
        antes = ahora;
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err(io::Error::other("un archivo del mundo no para de cambiar"))
}

/// Hace la copia. `progreso` recibe los bytes leídos y el total; si devuelve `false`, se cancela.
pub fn hacer(p: &Peticion, mut progreso: impl FnMut(u64, u64) -> bool) -> io::Result<Copia> {
    fs::create_dir_all(p.destino)?;
    let lista = archivos(p.carpeta)?;
    if lista.is_empty() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "aún no hay nada que copiar"));
    }
    let total: u64 = lista.iter().map(|(_, b)| b).sum();
    let ahora = chrono::Local::now().format(FECHA);
    let nota = limpia(p.nota);
    let tipo = if p.automatica { "auto" } else { "mano" };
    let cola = if nota.is_empty() { String::new() } else { format!("_{nota}") };
    let final_ = p.destino.join(format!("{ahora}_{tipo}{cola}{FINAL}"));
    let parcial = p.destino.join(format!(".{ahora}_{tipo}.parcial"));

    let hecho = (|| {
        let salida = io::BufWriter::with_capacity(1 << 20, fs::File::create(&parcial)?);
        let mut comprimido = zstd::Encoder::new(salida, p.nivel)?;
        // Una suma de comprobación al final: una copia dañada se nota al restaurarla, no jugando.
        comprimido.include_checksum(true)?;
        let mut tar = tar::Builder::new(comprimido);
        let mut leidos = 0u64;
        for (relativa, _) in &lista {
            let mut archivo = match fs::File::open(p.carpeta.join(relativa)) {
                Ok(a) => a,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            let datos = archivo.metadata()?;
            let mut cabecera = tar::Header::new_gnu();
            cabecera.set_metadata(&datos);
            let (contenido, bytes): (Box<dyn Read>, u64) = if datos.len() <= ENTERO {
                let todo = quieto(&mut archivo)?;
                let bytes = todo.len() as u64;
                (Box::new(io::Cursor::new(todo)), bytes)
            } else {
                // Si cambia de tamaño mientras se lee, el tar sigue siendo válido.
                (Box::new(archivo.chain(io::repeat(0)).take(datos.len())), datos.len())
            };
            cabecera.set_size(bytes);
            let mut contado = Contado { dentro: contenido, leidos: &mut leidos, total, progreso: &mut progreso };
            tar.append_data(&mut cabecera, relativa, &mut contado)?;
        }
        let salida = tar.into_inner()?.finish()?;
        salida.into_inner().map_err(io::IntoInnerError::into_error)?.sync_all()?;
        fs::rename(&parcial, &final_)
    })();
    if let Err(e) = hecho {
        let _ = fs::remove_file(&parcial);
        return Err(e);
    }
    leer(&final_).ok_or_else(|| io::Error::other("la copia no está donde se dejó"))
}

struct Contado<'a, R, F> {
    dentro: R,
    leidos: &'a mut u64,
    total: u64,
    progreso: &'a mut F,
}

impl<R: Read, F: FnMut(u64, u64) -> bool> Read for Contado<'_, R, F> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.dentro.read(buf)?;
        *self.leidos += n as u64;
        // Un mundo que crece mientras se copia no pasa del 100 %.
        if (self.progreso)((*self.leidos).min(self.total), self.total) {
            Ok(n)
        } else {
            Err(io::Error::other("cancelada"))
        }
    }
}

fn leer(ruta: &Path) -> Option<Copia> {
    let nombre = ruta.file_name()?.to_str()?.strip_suffix(FINAL)?;
    let (fecha, resto) = nombre.split_at_checked(19)?;
    let cuando = chrono::NaiveDateTime::parse_from_str(fecha, FECHA).ok()?;
    let resto = resto.strip_prefix('_')?;
    let (tipo, nota) = resto.split_once('_').unwrap_or((resto, ""));
    Some(Copia {
        archivo: ruta.to_path_buf(),
        cuando: cuando.format("%Y-%m-%d %H:%M:%S").to_string(),
        bytes: fs::metadata(ruta).ok()?.len(),
        automatica: tipo == "auto",
        nota: nota.replace('-', " "),
    })
}

/// Las copias de una carpeta, de la más nueva a la más vieja.
pub fn listar(destino: &Path) -> Vec<Copia> {
    let mut copias: Vec<Copia> =
        fs::read_dir(destino).into_iter().flatten().flatten().filter_map(|e| leer(&e.path())).collect();
    copias.sort_by(|a, b| b.archivo.cmp(&a.archivo));
    copias
}

/// Borra las automáticas que pasan de `guardar`. Las hechas a mano no se tocan nunca.
pub fn podar(destino: &Path, guardar: usize) -> usize {
    listar(destino)
        .iter()
        .filter(|c| c.automatica)
        .skip(guardar.max(1))
        .filter(|c| fs::remove_file(&c.archivo).is_ok())
        .count()
}

/// Deja la carpeta del servidor como en la copia. El servidor tiene que estar apagado.
///
/// Primero se saca y comprueba entera en una carpeta aparte; solo entonces se cambia una por otra, y si algo falla a
/// medias vuelve lo que había. Los ajustes de Majestic Host (`majestic.toml`) no se tocan.
pub fn restaurar(archivo: &Path, carpeta: &Path) -> io::Result<()> {
    let nueva = carpeta.join(".restaurando");
    let vieja = carpeta.join(".antes");
    for resto in [&nueva, &vieja] {
        if resto.exists() {
            fs::remove_dir_all(resto)?;
        }
        fs::create_dir_all(resto)?;
    }
    let sacada = (|| {
        let entrada = io::BufReader::with_capacity(1 << 20, fs::File::open(archivo)?);
        let mut tar = tar::Archive::new(zstd::Decoder::new(entrada)?);
        for pieza in tar.entries()? {
            let mut pieza = pieza?;
            if !pieza.header().entry_type().is_file() {
                continue;
            }
            // `unpack_in` no deja salir de la carpeta (`..`, rutas absolutas).
            if !pieza.unpack_in(&nueva)? {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "la copia tiene rutas que salen de su carpeta"));
            }
        }
        // Hasta el final: aquí se comprueba la suma de zstd.
        io::copy(&mut tar.into_inner(), &mut io::sink())?;
        let mut cuales = BTreeSet::new();
        for entrada in fs::read_dir(&nueva)? {
            cuales.insert(entrada?.file_name());
        }
        cuales.remove(std::ffi::OsStr::new(ajustes::ARCHIVO));
        if cuales.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "la copia está vacía"));
        }
        Ok(cuales)
    })();
    let cuales = match sacada {
        Ok(c) => c,
        Err(e) => {
            let _ = fs::remove_dir_all(&nueva);
            let _ = fs::remove_dir_all(&vieja);
            return Err(e);
        }
    };
    let mut cambiadas = Vec::new();
    let cambio = cuales.iter().try_for_each(|nombre| {
        let sitio = carpeta.join(nombre);
        if sitio.exists() {
            fs::rename(&sitio, vieja.join(nombre))?;
        }
        cambiadas.push(nombre.clone());
        fs::rename(nueva.join(nombre), sitio)
    });
    if let Err(e) = cambio {
        for nombre in cambiadas {
            let (sitio, antes) = (carpeta.join(&nombre), vieja.join(&nombre));
            if sitio.is_dir() {
                let _ = fs::remove_dir_all(&sitio);
            } else {
                let _ = fs::remove_file(&sitio);
            }
            if antes.exists() {
                let _ = fs::rename(antes, sitio);
            }
        }
        let _ = fs::remove_dir_all(&nueva);
        return Err(e);
    }
    let _ = fs::remove_dir_all(&nueva);
    let _ = fs::remove_dir_all(&vieja);
    Ok(())
}

/// Copia una carpeta en otra que no existe, sin lo que es solo de esta sesión.
pub(crate) fn copiar_carpeta(
    origen: &Path,
    destino: &Path,
    progreso: &mut impl FnMut(u64, u64) -> bool,
) -> io::Result<()> {
    let lista = archivos(origen)?;
    let total = lista.iter().map(|(_, b)| b).sum();
    let mut hecho = 0;
    for (relativa, bytes) in lista {
        let ruta = destino.join(&relativa);
        if let Some(padre) = ruta.parent() {
            fs::create_dir_all(padre)?;
        }
        fs::copy(origen.join(&relativa), ruta)?;
        hecho += bytes;
        if !progreso(hecho, total) {
            return Err(io::Error::other("cancelada"));
        }
    }
    Ok(())
}

/// Lo que ocupa una carpeta.
pub fn ocupa(carpeta: &Path) -> u64 {
    archivos(carpeta).map_or(0, |l| l.iter().map(|(_, b)| b).sum())
}

/// La carpeta de copias de un servidor.
pub fn carpeta(id: &str) -> PathBuf {
    rutas::copias(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mundo(dir: &Path) {
        fs::create_dir_all(dir.join("world/region")).unwrap();
        fs::create_dir_all(dir.join("logs")).unwrap();
        fs::write(dir.join("world/level.dat"), b"nivel").unwrap();
        fs::write(dir.join("world/region/r.0.0.pump"), vec![7u8; 300_000]).unwrap();
        fs::write(dir.join("world/session.lock"), b"x").unwrap();
        fs::write(dir.join("logs/a.log"), b"x").unwrap();
        fs::write(dir.join("pumpkin.toml"), b"seed = \"1\"").unwrap();
        fs::write(dir.join("majestic.toml"), b"nombre = \"A\"").unwrap();
        fs::write(dir.join("guardian.json"), b"clave").unwrap();
    }

    fn pide<'a>(carpeta: &'a Path, destino: &'a Path, automatica: bool, nota: &'a str) -> Peticion<'a> {
        Peticion { carpeta, destino, automatica, nota, nivel: 3 }
    }

    #[test]
    fn ida_y_vuelta() {
        let dir = tempfile::tempdir().unwrap();
        let (servidor, destino) = (dir.path().join("s"), dir.path().join("c"));
        mundo(&servidor);
        let mut ultimo = (0, 0);
        let copia = hacer(&pide(&servidor, &destino, false, "antes del evento!"), |h, t| {
            ultimo = (h, t);
            true
        })
        .unwrap();
        assert_eq!(ultimo.0, ultimo.1);
        assert_eq!(copia.nota, "antes del evento");
        assert!(!copia.automatica && copia.bytes < 300_000);

        fs::write(servidor.join("world/level.dat"), b"roto").unwrap();
        fs::write(servidor.join("world/region/r.9.9.pump"), b"nuevo").unwrap();
        fs::write(servidor.join("majestic.toml"), b"nombre = \"B\"").unwrap();
        restaurar(&copia.archivo, &servidor).unwrap();
        assert_eq!(fs::read(servidor.join("world/level.dat")).unwrap(), b"nivel");
        assert!(!servidor.join("world/region/r.9.9.pump").exists());
        assert_eq!(fs::read(servidor.join("majestic.toml")).unwrap(), b"nombre = \"B\"");
        // La clave del guardián y los registros nunca van en una copia; los de ahora siguen.
        assert_eq!(fs::read(servidor.join("guardian.json")).unwrap(), b"clave");
        assert!(!servidor.join(".antes").exists() && !servidor.join(".restaurando").exists());
    }

    #[test]
    fn una_copia_danada_no_toca_el_mundo() {
        let dir = tempfile::tempdir().unwrap();
        let (servidor, destino) = (dir.path().join("s"), dir.path().join("c"));
        mundo(&servidor);
        let copia = hacer(&pide(&servidor, &destino, true, ""), |_, _| true).unwrap();
        let mut bytes = fs::read(&copia.archivo).unwrap();
        bytes.truncate(bytes.len() - 6);
        fs::write(&copia.archivo, bytes).unwrap();
        fs::write(servidor.join("world/level.dat"), b"el de ahora").unwrap();
        assert!(restaurar(&copia.archivo, &servidor).is_err());
        assert_eq!(fs::read(servidor.join("world/level.dat")).unwrap(), b"el de ahora");
        assert!(!servidor.join(".restaurando").exists());
    }

    #[test]
    fn podar_solo_quita_automaticas_viejas() {
        let dir = tempfile::tempdir().unwrap();
        for (dia, tipo) in [(1, "auto"), (2, "mano"), (3, "auto"), (4, "auto"), (5, "mano_x")] {
            fs::write(dir.path().join(format!("2026-12-0{dia}_10-00-00_{tipo}{FINAL}")), b"").unwrap();
        }
        fs::write(dir.path().join("otra cosa.txt"), b"").unwrap();
        assert_eq!(podar(dir.path(), 2), 1);
        let quedan: Vec<String> = listar(dir.path()).into_iter().map(|c| c.cuando[..10].into()).collect();
        assert_eq!(quedan, ["2026-12-05", "2026-12-04", "2026-12-03", "2026-12-02"]);
        assert!(dir.path().join("otra cosa.txt").exists());
    }

    #[test]
    fn cancelada_no_deja_nada() {
        let dir = tempfile::tempdir().unwrap();
        let (servidor, destino) = (dir.path().join("s"), dir.path().join("c"));
        mundo(&servidor);
        assert!(hacer(&pide(&servidor, &destino, true, ""), |_, _| false).is_err());
        assert_eq!(fs::read_dir(&destino).unwrap().count(), 0);
    }
}
