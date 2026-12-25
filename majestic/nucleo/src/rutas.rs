//! Dónde guarda Majestic Host sus cosas.
//!
//! ```text
//! <datos>/
//!   motor/<versión>/        el motor bajado (majestic-motor…)
//!   servidores/<id>/        la carpeta de trabajo de cada servidor
//!     majestic.toml         lo nuestro: nombre, rendimiento, copias, tareas
//!     core.toml             la configuración del juego (la del motor)
//!     guardian.json         puerto y clave del guardián mientras está encendido
//!   copias/<id>/            copias del mundo
//!   java/                   el Java del puente de Paper, solo si se usa
//! ```
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Cambia la carpeta de datos (pruebas, instalaciones portátiles, Majestic Launcher).
pub const VARIABLE_DATOS: &str = "MAJESTIC_HOST_DATOS";

/// La carpeta de datos: la variable, `datos/` junto al programa si existe (portátil), o la del usuario.
pub fn datos() -> PathBuf {
    if let Some(ruta) = std::env::var_os(VARIABLE_DATOS).filter(|r| !r.is_empty()) {
        return PathBuf::from(ruta);
    }
    if let Some(portatil) = junto_al_programa("datos").filter(|p| p.is_dir()) {
        return portatil;
    }
    // La local: los mundos ocupan mucho para una carpeta que Windows puede sincronizar entre equipos.
    dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join("majestic-host")
}

/// `nombre` en la carpeta del ejecutable.
pub fn junto_al_programa(nombre: &str) -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join(nombre))
}

pub fn servidores() -> PathBuf {
    datos().join("servidores")
}

pub fn servidor(id: &str) -> PathBuf {
    servidores().join(id)
}

pub fn copias(id: &str) -> PathBuf {
    datos().join("copias").join(id)
}

/// El Java que usa el puente de Paper. El motor no lo necesita.
pub fn java() -> PathBuf {
    datos().join("java")
}

pub fn motores() -> PathBuf {
    datos().join("motor")
}

/// Escribe el archivo entero o no lo toca: si el PC se apaga a medias queda el de antes.
pub fn escribir(ruta: &Path, contenido: &[u8]) -> io::Result<()> {
    if let Some(carpeta) = ruta.parent() {
        fs::create_dir_all(carpeta)?;
    }
    let mut nombre = ruta.file_name().unwrap_or_default().to_os_string();
    nombre.push(format!(".{}.nuevo", std::process::id()));
    let nuevo = ruta.with_file_name(nombre);
    let hecho = (|| {
        let mut archivo = fs::File::create(&nuevo)?;
        io::Write::write_all(&mut archivo, contenido)?;
        archivo.sync_all()?;
        drop(archivo);
        fs::rename(&nuevo, ruta)
    })();
    if hecho.is_err() {
        let _ = fs::remove_file(&nuevo);
    }
    hecho
}

/// Un id de servidor es también el nombre de su carpeta: solo minúsculas, números y guiones.
pub fn id_valido(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.starts_with('-')
}

/// El id de un nombre («Mi Servidor Ñandú» → `mi-servidor-nandu`), sin repetir los que ya hay.
pub fn id_para(nombre: &str, ocupado: impl Fn(&str) -> bool) -> String {
    let mut id = String::new();
    for ch in nombre.trim().to_lowercase().chars() {
        let ch = match ch {
            'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            otro => otro,
        };
        if ch.is_ascii_alphanumeric() {
            id.push(ch);
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
        if id.len() >= 40 {
            break;
        }
    }
    let mut id = id.trim_matches('-').to_string();
    // Windows no deja crear carpetas con estos nombres.
    const RESERVADOS: [&str; 4] = ["con", "prn", "aux", "nul"];
    let puerto = (id.starts_with("com") || id.starts_with("lpt")) && id.len() == 4;
    if id.is_empty() || RESERVADOS.contains(&id.as_str()) || puerto {
        id = format!("servidor-{id}").trim_end_matches('-').to_string();
    }
    if !ocupado(&id) {
        return id;
    }
    (2..).map(|n| format!("{id}-{n}")).find(|c| !ocupado(c)).unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_sirven_de_carpeta_en_cualquier_sistema() {
        let libre = |_: &str| false;
        assert_eq!(id_para("Mi Servidor Ñandú!", libre), "mi-servidor-nandu");
        assert_eq!(id_para("  ¡¡ ", libre), "servidor");
        assert_eq!(id_para("CON", libre), "servidor-con");
        assert_eq!(id_para("com1", libre), "servidor-com1");
        assert_eq!(id_para("../../etc", libre), "etc");
        assert_eq!(id_para("a", |c| c == "a" || c == "a-2"), "a-3");
        for nombre in ["Mi Servidor", "日本", "x".repeat(200).as_str()] {
            assert!(id_valido(&id_para(nombre, libre)), "{nombre}");
        }
        for malo in ["", "..", "a/b", "A", "-a", "a b"] {
            assert!(!id_valido(malo), "{malo}");
        }
    }

    #[test]
    fn escribir_no_deja_restos() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("sub/a.toml");
        escribir(&ruta, b"uno").unwrap();
        escribir(&ruta, b"dos").unwrap();
        assert_eq!(fs::read(&ruta).unwrap(), b"dos");
        assert_eq!(fs::read_dir(dir.path().join("sub")).unwrap().count(), 1);
    }
}
