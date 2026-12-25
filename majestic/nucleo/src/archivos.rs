//! Los archivos de un servidor: verlos, editarlos, crearlos, moverlos y borrarlos sin salir de su carpeta.
//!
//! Las rutas son siempre relativas a la carpeta del servidor, con `/`. Ni `..` ni un enlace llevan fuera.
use crate::{configuracion, rutas};
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};

/// Más grande no se edita aquí: un registro de cientos de megas no cabe en un editor.
pub const EDITABLE: u64 = 2 << 20;
/// Lo que usa el guardián mientras vive: ni se enseña ni se toca.
const DEL_GUARDIAN: [&str; 2] = ["guardian.json", "guardian.lock"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entrada {
    pub nombre: String,
    pub carpeta: bool,
    pub bytes: u64,
    /// Segundos desde 1970.
    pub cambiado: u64,
}

impl Entrada {
    /// Cuándo se cambió, con la hora de este PC.
    pub fn fecha(&self) -> String {
        chrono::DateTime::from_timestamp(self.cambiado as i64, 0)
            .map(|f| f.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string())
            .unwrap_or_default()
    }
}

/// Un archivo de texto abierto para editar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texto {
    pub contenido: String,
    /// Los finales de línea de Windows se guardan como estaban.
    pub crlf: bool,
    /// Cuándo se cambió por última vez al leerlo: si al guardar es otro, lo ha tocado alguien más.
    pub cambiado: u128,
}

fn malo(texto: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, texto.into())
}

/// Un nombre que vale para un archivo en Windows y en lo demás.
pub fn nombre_valido(nombre: &str) -> bool {
    let sin_final = nombre.split('.').next().unwrap_or_default().trim_end().to_ascii_lowercase();
    let reservado = matches!(sin_final.as_str(), "con" | "prn" | "aux" | "nul")
        || ((sin_final.starts_with("com") || sin_final.starts_with("lpt")) && sin_final.len() == 4);
    !nombre.is_empty()
        && nombre.len() <= 200
        && !nombre.ends_with([' ', '.'])
        && !nombre.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !nombre.contains(char::is_control)
        && !reservado
}

/// Que la ruta, tal como está escrita, se quede en la carpeta y no sea de las del guardián.
fn revisar_ruta(ruta: &str) -> io::Result<()> {
    if !Path::new(ruta).components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(malo("esa ruta sale de la carpeta del servidor"));
    }
    if DEL_GUARDIAN.iter().any(|g| g.eq_ignore_ascii_case(ruta.trim_end_matches('/'))) {
        return Err(malo("ese archivo lo usa Majestic Host mientras el servidor está abierto"));
    }
    Ok(())
}

/// La ruta de verdad. Falla si sale de la carpeta del servidor, también por un enlace.
pub fn dentro(servidor: &Path, ruta: &str) -> io::Result<PathBuf> {
    revisar_ruta(ruta)?;
    let entera = servidor.join(ruta);
    // Lo que aún no existe se mira por su carpeta.
    let existe = entera.ancestors().find(|p| p.symlink_metadata().is_ok()).unwrap_or(servidor);
    if existe.canonicalize()?.starts_with(servidor.canonicalize()?) {
        Ok(entera)
    } else {
        Err(malo("esa ruta sale de la carpeta del servidor"))
    }
}

/// `carpeta/nombre`, y solo el nombre si es la carpeta del servidor.
pub fn unir(carpeta: &str, nombre: &str) -> String {
    if carpeta.is_empty() { nombre.to_string() } else { format!("{carpeta}/{nombre}") }
}

/// La carpeta de fuera de `ruta`; la del servidor es la cadena vacía.
pub fn padre(ruta: &str) -> &str {
    ruta.rsplit_once('/').map_or("", |(p, _)| p)
}

/// Lo que hay en una carpeta: primero las carpetas y luego los archivos, por nombre.
pub fn listar(servidor: &Path, carpeta: &str) -> io::Result<Vec<Entrada>> {
    let ruta = if carpeta.is_empty() { servidor.to_path_buf() } else { dentro(servidor, carpeta)? };
    let mut lista: Vec<Entrada> = fs::read_dir(ruta)?
        .flatten()
        .filter_map(|e| {
            let nombre = e.file_name().into_string().ok()?;
            if carpeta.is_empty() && DEL_GUARDIAN.contains(&nombre.as_str()) {
                return None;
            }
            // El de lo que hay al final de un enlace, si se puede.
            let datos = fs::metadata(e.path()).or_else(|_| e.metadata()).ok()?;
            let cambiado = datos.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            Some(Entrada {
                nombre,
                carpeta: datos.is_dir(),
                bytes: if datos.is_dir() { 0 } else { datos.len() },
                cambiado: cambiado.map_or(0, |d| d.as_secs()),
            })
        })
        .collect();
    lista.sort_by_key(|e| (!e.carpeta, e.nombre.to_lowercase()));
    Ok(lista)
}

fn cuando(ruta: &Path) -> io::Result<u128> {
    Ok(fs::metadata(ruta)?.modified()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos()))
}

pub fn leer(servidor: &Path, ruta: &str) -> io::Result<Texto> {
    let entera = dentro(servidor, ruta)?;
    let datos = fs::metadata(&entera)?;
    if !datos.is_file() {
        return Err(malo("eso no es un archivo"));
    }
    if datos.len() > EDITABLE {
        return Err(malo("es demasiado grande para editarlo aquí: ábrelo con otro programa"));
    }
    let cambiado = cuando(&entera)?;
    let bytes = fs::read(&entera)?;
    if bytes.contains(&0) {
        return Err(malo("no es un archivo de texto"));
    }
    let contenido = String::from_utf8(bytes).map_err(|_| malo("no es un archivo de texto"))?;
    let crlf = contenido.contains("\r\n");
    Ok(Texto { contenido: if crlf { contenido.replace("\r\n", "\n") } else { contenido }, crlf, cambiado })
}

/// Lo que no se entendería del archivo, dicho antes de guardarlo.
pub fn revisar(ruta: &str, contenido: &str) -> Result<(), String> {
    let final_ = ruta.rsplit_once('.').map_or("", |(_, f)| f).to_ascii_lowercase();
    match final_.as_str() {
        "toml" => contenido.parse::<toml_edit::DocumentMut>().map(|_| ()).map_err(|e| {
            let antes = e.span().map_or("", |s| contenido.get(..s.start).unwrap_or(contenido));
            format!("línea {}: {}", antes.matches('\n').count() + 1, e.message())
        }),
        "json" if !contenido.trim().is_empty() => serde_json::from_str::<serde::de::IgnoredAny>(contenido)
            .map(|_| ())
            .map_err(|e| format!("línea {}: {e}", e.line())),
        _ => Ok(()),
    }
}

/// Guarda un archivo de texto entero. `leido`: el [`Texto::cambiado`] de cuando se abrió; `None` lo guarda sin mirar si
/// alguien lo ha cambiado mientras tanto. Devuelve cuándo quedó cambiado.
pub fn escribir(servidor: &Path, ruta: &str, texto: &str, crlf: bool, leido: Option<u128>) -> io::Result<u128> {
    let entera = dentro(servidor, ruta)?;
    if let Some(leido) = leido
        && cuando(&entera).is_ok_and(|ahora| ahora != leido)
    {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, "otro programa lo ha cambiado mientras lo editabas"));
    }
    let entero = if crlf { texto.replace('\n', "\r\n") } else { texto.to_string() };
    rutas::escribir(&entera, entero.as_bytes())?;
    cuando(&entera)
}

pub fn crear(servidor: &Path, ruta: &str, carpeta: bool) -> io::Result<()> {
    comprobar_nombre(ruta)?;
    let entera = dentro(servidor, ruta)?;
    if carpeta { fs::create_dir(entera) } else { fs::File::create_new(entera).map(|_| ()) }.map_err(ya_esta)
}

fn comprobar_nombre(ruta: &str) -> io::Result<()> {
    let nombre = ruta.rsplit('/').next().unwrap_or_default();
    if nombre_valido(nombre) { Ok(()) } else { Err(malo("ese nombre no vale para un archivo")) }
}

fn ya_esta(e: io::Error) -> io::Error {
    if e.kind() == io::ErrorKind::AlreadyExists { io::Error::new(e.kind(), "ya hay algo con ese nombre") } else { e }
}

/// Cambia de nombre o de carpeta. Nunca escribe encima de otro.
pub fn mover(servidor: &Path, de: &str, a: &str) -> io::Result<()> {
    comprobar_nombre(a)?;
    let (origen, destino) = (dentro(servidor, de)?, dentro(servidor, a)?);
    // En Windows y en Mac, `Hola` y `hola` son el mismo: cambiar solo las mayúsculas sí se puede.
    if destino.symlink_metadata().is_ok() && !de.eq_ignore_ascii_case(a) {
        return Err(ya_esta(io::ErrorKind::AlreadyExists.into()));
    }
    fs::rename(origen, destino)
}

/// Copia archivos y carpetas de fuera a una carpeta del servidor. Nunca escribe encima de otro.
pub fn traer(servidor: &Path, carpeta: &str, de: &[PathBuf]) -> io::Result<()> {
    for origen in de {
        let nombre = origen.file_name().and_then(|n| n.to_str()).ok_or_else(|| malo("ese nombre no vale"))?;
        let ruta = unir(carpeta, nombre);
        comprobar_nombre(&ruta)?;
        let destino = dentro(servidor, &ruta)?;
        if destino.symlink_metadata().is_ok() {
            return Err(malo(format!("ya hay algo que se llama {nombre}")));
        }
        if origen.is_dir() {
            if servidor.canonicalize()?.starts_with(origen.canonicalize()?) {
                return Err(malo("el servidor está dentro de esa carpeta"));
            }
            crate::copias::copiar_carpeta(origen, &destino, &mut |_, _| true)?;
        } else {
            fs::copy(origen, destino)?;
        }
    }
    Ok(())
}

/// Lo borra del todo. De un enlace solo se borra el enlace.
pub fn borrar(servidor: &Path, ruta: &str) -> io::Result<()> {
    if ruta.is_empty() {
        return Err(malo("esa es la carpeta del servidor"));
    }
    revisar_ruta(ruta)?;
    dentro(servidor, padre(ruta))?;
    let entera = servidor.join(ruta);
    let datos = entera.symlink_metadata()?;
    if datos.is_dir() { fs::remove_dir_all(entera) } else { fs::remove_file(entera) }
}

/// Lo que haría daño borrar o mover con el servidor encendido: su mundo y su configuración.
pub fn delicado(servidor: &Path, ruta: &str) -> bool {
    let primera = ruta.split('/').next().unwrap_or_default();
    let mundo = configuracion::Configuracion::leer(servidor).map_or_else(|_| "world".into(), |c| c.mundo());
    primera == mundo || primera == configuracion::ARCHIVO || primera == crate::ajustes::ARCHIVO
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_edita_sin_salir_de_la_carpeta() {
        let dir = tempfile::tempdir().unwrap();
        let servidor = dir.path().join("s");
        fs::create_dir_all(servidor.join("world")).unwrap();
        fs::write(dir.path().join("secreto.txt"), "x").unwrap();
        fs::write(servidor.join("guardian.json"), "{}").unwrap();
        fs::write(servidor.join("notas.txt"), "uno\r\ndos\r\n").unwrap();
        for mala in ["../secreto.txt", "/etc/passwd", "world/../../secreto.txt", "guardian.json", "Guardian.JSON"] {
            assert!(leer(&servidor, mala).is_err(), "{mala}");
            assert!(borrar(&servidor, mala).is_err(), "{mala}");
        }
        assert!(dir.path().join("secreto.txt").exists());

        let nombres: Vec<_> = listar(&servidor, "").unwrap().into_iter().map(|e| (e.nombre, e.carpeta)).collect();
        assert_eq!(nombres, [("world".into(), true), ("notas.txt".into(), false)]);

        let t = leer(&servidor, "notas.txt").unwrap();
        assert_eq!((t.contenido.as_str(), t.crlf), ("uno\ndos\n", true));
        let despues = escribir(&servidor, "notas.txt", "uno\ntres\n", t.crlf, Some(t.cambiado)).unwrap();
        assert_eq!(fs::read(servidor.join("notas.txt")).unwrap(), b"uno\r\ntres\r\n");
        // Otro programa lo toca: no se pisa sin querer.
        fs::write(servidor.join("notas.txt"), "otro").unwrap();
        fs::File::options()
            .write(true)
            .open(servidor.join("notas.txt"))
            .unwrap()
            .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(9))
            .unwrap();
        assert!(escribir(&servidor, "notas.txt", "mío", false, Some(despues)).is_err());
        escribir(&servidor, "notas.txt", "mío", false, None).unwrap();

        crear(&servidor, "datos", true).unwrap();
        crear(&servidor, "datos/a.json", false).unwrap();
        assert!(crear(&servidor, "datos/a.json", false).is_err());
        assert!(crear(&servidor, "datos/con", false).is_err());
        mover(&servidor, "datos/a.json", "datos/b.json").unwrap();
        assert!(mover(&servidor, "datos/b.json", "notas.txt").is_err(), "no escribe encima");
        assert!(mover(&servidor, "datos/b.json", "../b.json").is_err());
        traer(&servidor, "datos", &[dir.path().join("secreto.txt")]).unwrap();
        assert!(traer(&servidor, "datos", &[dir.path().join("secreto.txt")]).is_err());
        assert_eq!(listar(&servidor, "datos").unwrap().len(), 2);
        borrar(&servidor, "datos").unwrap();
        assert!(borrar(&servidor, "").is_err());
        assert_eq!(listar(&servidor, "").unwrap().len(), 2);
        assert!(delicado(&servidor, "world/level.dat") && delicado(&servidor, "core.toml"));
        assert!(!delicado(&servidor, "logs/latest.log"));
    }

    #[cfg(unix)]
    #[test]
    fn un_enlace_no_lleva_fuera() {
        let dir = tempfile::tempdir().unwrap();
        let (servidor, fuera) = (dir.path().join("s"), dir.path().join("fuera"));
        fs::create_dir_all(&servidor).unwrap();
        fs::create_dir_all(&fuera).unwrap();
        fs::write(fuera.join("a.txt"), "x").unwrap();
        std::os::unix::fs::symlink(&fuera, servidor.join("enlace")).unwrap();
        assert!(leer(&servidor, "enlace/a.txt").is_err());
        assert!(crear(&servidor, "enlace/b.txt", false).is_err());
        assert!(borrar(&servidor, "enlace/a.txt").is_err());
        borrar(&servidor, "enlace").unwrap();
        assert!(fuera.join("a.txt").exists() && !servidor.join("enlace").exists());
    }

    #[test]
    fn se_dice_en_que_linea_esta_el_fallo() {
        assert!(revisar("a.toml", "a = 1\nb = \n").unwrap_err().starts_with("línea 2"));
        assert!(revisar("ops.json", "[\n1,\n]").unwrap_err().starts_with("línea 3"));
        assert_eq!(revisar("a.toml", "a = 1"), Ok(()));
        assert_eq!(revisar("a.txt", "lo que sea ="), Ok(()));
    }

    #[test]
    fn nombres_que_windows_no_deja() {
        for malo in ["", "a/b", "a:b", "con", "NUL.txt", "com1", "a.", "a ", "x?"] {
            assert!(!nombre_valido(malo), "{malo}");
        }
        for bueno in ["config.toml", "Mi carpeta", ".oculto", "consola.txt", "ñandú.json"] {
            assert!(nombre_valido(bueno), "{bueno}");
        }
    }
}
