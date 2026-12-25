//! Traer un mundo que ya existe (de un jugador, de otro servidor o de Majestic Launcher) y saber cuáles tiene cada servidor.
use crate::{
    configuracion::{Configuracion, Valor},
    copias, rutas, sistema,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const DATOS: &str = "level.dat";
/// Dónde guardaban los jugadores los mundos de antes de Minecraft 26.1 y dónde los busca el motor.
const JUGADORES: [(&str, &str); 3] = [("playerdata", "data"), ("stats", "stats"), ("advancements", "advancements")];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mundo {
    /// La carpeta dentro de la del servidor.
    pub nombre: String,
    pub bytes: u64,
    /// El que se abre al encender.
    pub puesto: bool,
}

/// Los mundos de la carpeta de un servidor.
pub fn listar(carpeta: &Path) -> Vec<Mundo> {
    let puesto = Configuracion::leer(carpeta).map_or_else(|_| "world".into(), |c| c.mundo());
    let mut mundos: Vec<Mundo> = fs::read_dir(carpeta)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join(DATOS).is_file())
        .filter_map(|e| {
            let nombre = e.file_name().into_string().ok()?;
            (!nombre.starts_with('.')).then(|| Mundo {
                puesto: nombre == puesto,
                bytes: copias::ocupa(&e.path()),
                nombre,
            })
        })
        .collect();
    mundos.sort_by_key(|m| (!m.puesto, m.nombre.to_lowercase()));
    mundos
}

/// La carpeta del mundo dentro de lo que se ha elegido: la propia carpeta, su `level.dat` o una de fuera que solo
/// tiene ese mundo (como sale al descomprimir una descarga).
pub fn buscar(elegido: &Path) -> Option<PathBuf> {
    if elegido.join(DATOS).is_file() {
        return Some(elegido.to_path_buf());
    }
    if elegido.is_file() {
        return (elegido.file_name()? == DATOS).then(|| elegido.parent().map(Path::to_path_buf))?;
    }
    let mut dentro = fs::read_dir(elegido).ok()?.flatten().map(|e| e.path()).filter(|r| r.join(DATOS).is_file());
    let uno = dentro.next()?;
    dentro.next().is_none().then_some(uno)
}

/// Copia un mundo al servidor (apagado) y lo deja puesto. El original no se toca y el que hubiera, tampoco.
pub fn importar(origen: &Path, carpeta: &Path, mut progreso: impl FnMut(u64, u64) -> bool) -> io::Result<String> {
    let malo = |t: &str| io::Error::new(io::ErrorKind::InvalidInput, t);
    let origen = buscar(origen).ok_or_else(|| malo("ahí no hay ningún mundo: falta su level.dat"))?;
    if carpeta.canonicalize()?.starts_with(origen.canonicalize()?) {
        return Err(malo("el servidor está dentro de esa carpeta"));
    }
    let titulo = origen.file_name().map_or_else(|| "mundo".into(), |n| n.to_string_lossy());
    let nombre = rutas::id_para(&titulo, |id| carpeta.join(id).exists());
    // Hasta que no está entero no se llama como un mundo.
    let parcial = carpeta.join(format!(".{nombre}.parcial"));
    let destino = carpeta.join(&nombre);
    let hecho = (|| {
        copias::copiar_carpeta(&origen, &parcial, &mut progreso)?;
        for (antes, ahora) in JUGADORES {
            let (antes, ahora) = (parcial.join(antes), parcial.join("players").join(ahora));
            if antes.is_dir() && !ahora.exists() {
                fs::create_dir_all(parcial.join("players"))?;
                fs::rename(antes, ahora)?;
            }
        }
        fs::rename(&parcial, &destino)?;
        poner(carpeta, &nombre)
    })();
    if let Err(e) = hecho {
        let _ = fs::remove_dir_all(&parcial);
        return Err(e);
    }
    Ok(nombre)
}

/// El mundo que se abre la próxima vez que se encienda.
pub fn poner(carpeta: &Path, nombre: &str) -> io::Result<()> {
    let mut c = Configuracion::leer(carpeta)?;
    c.poner("default_level_name", Valor::Texto(nombre.into())).map_err(io::Error::other)?;
    c.guardar()
}

/// Cómo guarda el motor los chunks: el suyo, el de Minecraft (lo abren otros programas) y el que menos ocupa.
pub const FORMATOS: [(&str, &str); 3] =
    [("pump", "Majestic, rápido"), ("anvil", "Anvil, de Minecraft"), ("linear", "Linear, pequeño")];

/// Pasa el mundo puesto a otro formato, con el servidor apagado. Se hace antes una copia: el motor borra los archivos
/// de antes en cuanto termina.
pub fn convertir(id: &str, formato: &str, motor: &Path) -> io::Result<()> {
    if !FORMATOS.iter().any(|(f, _)| *f == formato) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "ese formato no existe"));
    }
    let carpeta = rutas::servidor(id);
    let peticion = copias::Peticion {
        carpeta: &carpeta,
        destino: &copias::carpeta(id),
        automatica: false,
        nota: "antes de cambiar el formato del mundo",
        nivel: 3,
    };
    copias::hacer(&peticion, |_, _| true)?;
    let mut orden = Command::new(motor);
    orden.args(["--convert-world", formato]).current_dir(&carpeta).stdin(Stdio::null());
    sistema::preparar_motor(&mut orden, &[]);
    let salida = orden.output()?;
    if !salida.status.success() {
        let texto = [salida.stdout, salida.stderr].concat();
        let texto = crate::guardian::sin_colores(&String::from_utf8_lossy(&texto));
        let ultima = texto.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("el motor no pudo convertirlo");
        return Err(io::Error::other(ultima.trim().to_string()));
    }
    let mut c = Configuracion::leer(&carpeta)?;
    c.poner("world.chunk.type", Valor::Texto(formato.into())).map_err(io::Error::other)?;
    c.guardar()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn importa_un_mundo_antiguo_y_lo_deja_puesto() {
        let dir = tempfile::tempdir().unwrap();
        let (origen, servidor) = (dir.path().join("Mi Mundo"), dir.path().join("servidor"));
        for (ruta, texto) in [
            ("level.dat", "nivel"),
            ("region/r.0.0.mca", "trozo"),
            ("playerdata/a.dat", "jugador"),
            ("session.lock", "x"),
        ] {
            let ruta = origen.join(ruta);
            fs::create_dir_all(ruta.parent().unwrap()).unwrap();
            fs::write(ruta, texto).unwrap();
        }
        fs::create_dir(&servidor).unwrap();
        Configuracion::nueva(&servidor).guardar().unwrap();

        // Vale la carpeta, su level.dat y la carpeta de fuera si solo hay un mundo.
        assert_eq!(buscar(&origen.join("level.dat")).as_deref(), Some(origen.as_path()));
        assert_eq!(buscar(dir.path()).as_deref(), Some(origen.as_path()));
        assert_eq!(buscar(&servidor), None);

        let nombre = importar(&origen, &servidor, |_, _| true).unwrap();
        let mundo = servidor.join(&nombre);
        assert_eq!(fs::read_to_string(mundo.join("region/r.0.0.mca")).unwrap(), "trozo");
        assert_eq!(fs::read_to_string(mundo.join("players/data/a.dat")).unwrap(), "jugador");
        assert!(!mundo.join("session.lock").exists());
        assert!(origen.join("playerdata/a.dat").exists(), "el original no se toca");
        let mundos = listar(&servidor);
        assert_eq!(mundos.len(), 1);
        assert!(mundos[0].puesto && mundos[0].nombre == nombre);

        // Otra vez el mismo: con otro nombre. Cancelado: no deja nada.
        assert_ne!(importar(&origen, &servidor, |_, _| true).unwrap(), nombre);
        assert!(importar(&origen, &servidor, |_, _| false).is_err());
        assert_eq!(listar(&servidor).len(), 2);
        assert_eq!(fs::read_dir(&servidor).unwrap().count(), 3);
        // El servidor no se puede meter dentro de sí mismo.
        assert!(importar(&servidor.join(&nombre), &servidor.join(&nombre), |_, _| true).is_err());
    }
}
