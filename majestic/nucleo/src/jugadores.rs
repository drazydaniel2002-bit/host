//! Administradores, lista blanca y vetados: los archivos de `data/` que lee el motor.
//!
//! Con el servidor encendido mandan sus comandos (`/op`, `/whitelist add`…) y estos archivos solo se leen. Apagado, se
//! quita a alguien cambiando el archivo; añadir necesita su UUID, que pone el motor cuando está encendido.
use crate::rutas;
use serde_json::Value;
use std::{fs, io, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lista {
    Administradores,
    Blanca,
    Vetados,
}

impl Lista {
    const fn archivo(self) -> &'static str {
        match self {
            Self::Administradores => "ops.json",
            Self::Blanca => "whitelist.json",
            Self::Vetados => "banned-players.json",
        }
    }

    /// El comando que añade a alguien, y el que lo quita.
    pub fn comando(self, anadir: bool, nombre: &str) -> Option<String> {
        // Un nombre con espacios o saltos de línea sería otro comando.
        if !nombre_valido(nombre) {
            return None;
        }
        Some(match (self, anadir) {
            (Self::Administradores, true) => format!("op {nombre}"),
            (Self::Administradores, false) => format!("deop {nombre}"),
            (Self::Blanca, true) => format!("whitelist add {nombre}"),
            (Self::Blanca, false) => format!("whitelist remove {nombre}"),
            (Self::Vetados, true) => format!("ban {nombre}"),
            (Self::Vetados, false) => format!("pardon {nombre}"),
        })
    }
}

/// Nombres de Java (3 a 16 letras, números y `_`) y los de Bedrock con su prefijo.
pub fn nombre_valido(nombre: &str) -> bool {
    (1..=32).contains(&nombre.len())
        && nombre.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.*-+".contains(&b))
        && !nombre.starts_with('-')
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Apuntado {
    pub nombre: String,
    pub uuid: String,
    /// El nivel de un administrador o el motivo de un veto.
    pub detalle: String,
}

fn ruta(carpeta: &Path, lista: Lista) -> std::path::PathBuf {
    carpeta.join("data").join(lista.archivo())
}

fn valores(carpeta: &Path, lista: Lista) -> io::Result<Vec<Value>> {
    match fs::read(ruta(carpeta, lista)) {
        Ok(b) => serde_json::from_slice(&b).map_err(io::Error::from),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

pub fn leer(carpeta: &Path, lista: Lista) -> io::Result<Vec<Apuntado>> {
    let texto = |v: &Value, clave: &str| match v.get(clave) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    Ok(valores(carpeta, lista)?
        .iter()
        .map(|v| Apuntado {
            nombre: texto(v, "name"),
            uuid: texto(v, "uuid"),
            detalle: match lista {
                Lista::Administradores => texto(v, "level"),
                Lista::Blanca => String::new(),
                Lista::Vetados => texto(v, "reason"),
            },
        })
        .collect())
}

/// Quita a alguien con el servidor apagado.
pub fn quitar(carpeta: &Path, lista: Lista, uuid: &str) -> io::Result<()> {
    let mut valores = valores(carpeta, lista)?;
    valores.retain(|v| v.get("uuid").and_then(Value::as_str) != Some(uuid));
    let texto = serde_json::to_vec_pretty(&valores)?;
    rutas::escribir(&ruta(carpeta, lista), &texto)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_nombre_no_puede_colar_otro_comando() {
        assert_eq!(Lista::Administradores.comando(true, "Dan_1").as_deref(), Some("op Dan_1"));
        for malo in ["", "a b", "a\nstop", "@a", "-x", "a;b"] {
            assert_eq!(Lista::Vetados.comando(true, malo), None, "{malo:?}");
        }
    }

    #[test]
    fn se_lee_y_se_quita_sin_perder_campos() {
        let dir = tempfile::tempdir().unwrap();
        assert!(leer(dir.path(), Lista::Administradores).unwrap().is_empty());
        fs::create_dir_all(dir.path().join("data")).unwrap();
        fs::write(
            dir.path().join("data/ops.json"),
            r#"[{"uuid":"u1","name":"Ana","level":4,"bypassesPlayerLimit":true},{"uuid":"u2","name":"Leo","level":2}]"#,
        )
        .unwrap();
        let ops = leer(dir.path(), Lista::Administradores).unwrap();
        assert_eq!((ops[0].nombre.as_str(), ops[0].detalle.as_str()), ("Ana", "4"));
        quitar(dir.path(), Lista::Administradores, "u2").unwrap();
        let texto = fs::read_to_string(dir.path().join("data/ops.json")).unwrap();
        assert!(texto.contains("bypassesPlayerLimit") && !texto.contains("Leo"));
    }
}
