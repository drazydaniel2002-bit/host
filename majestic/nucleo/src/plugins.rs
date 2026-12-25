//! Los plugins de un servidor: los archivos de su carpeta `plugins/`. Uno desactivado se queda ahí con otro final.
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const APAGADO: &str = "desactivado";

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
    let mut lista: Vec<Plugin> = fs::read_dir(carpeta(servidor))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let ruta = e.path();
            let activo = ruta.extension().is_none_or(|f| f != APAGADO);
            let de_verdad = if activo { ruta.clone() } else { ruta.with_extension("") };
            let nativo = clase(&de_verdad)?;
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

/// Copia un plugin a la carpeta del servidor. Si ya estaba, lo cambia por este.
pub fn anadir(servidor: &Path, archivo: &Path) -> io::Result<()> {
    let malo = |t: String| io::Error::new(io::ErrorKind::InvalidInput, t);
    if clase(archivo).is_none() {
        return Err(malo(format!(
            "un plugin de aquí termina en .wasm o .{}; los .jar de Paper o Spigot no valen",
            std::env::consts::DLL_EXTENSION
        )));
    }
    let nombre = archivo.file_name().ok_or_else(|| malo("ese archivo no tiene nombre".into()))?;
    let destino = carpeta(servidor);
    fs::create_dir_all(&destino)?;
    let mut parcial = nombre.to_os_string();
    parcial.push(".parcial");
    let parcial = destino.join(parcial);
    fs::copy(archivo, &parcial).and_then(|_| fs::rename(&parcial, destino.join(nombre))).inspect_err(|_| {
        let _ = fs::remove_file(&parcial);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
