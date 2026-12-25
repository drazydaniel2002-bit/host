//! La tienda de plugins (`market.pumpkinmc.org`): qué hay, cuáles entiende este motor y cómo se instalan.
//!
//! No hace falta cuenta. Solo se bajan los gratuitos: los de pago se compran en su página.
use crate::{plugins, rutas};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

/// Se puede cambiar para pruebas.
pub const VARIABLE_TIENDA: &str = "MAJESTIC_HOST_TIENDA";
const TIENDA: &str = "https://market.pumpkinmc.org";
const POR_PAGINA: usize = 100;
/// La tienda crecerá, pero una lista más larga que esto no es la tienda.
const PAGINAS: usize = 40;
const MAXIMO: u64 = 64 << 20;
/// Con lo que empieza todo programa WebAssembly.
const WASM: &[u8] = b"\0asm";
/// La interfaz de plugins que entiende el motor: las 0.2.
const API: &str = "0.2.";
/// De qué ficha de la tienda salió cada archivo.
const ORIGENES: &str = "majestic-tienda.json";

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct DeTienda {
    pub id: u64,
    pub name: String,
    pub version: String,
    pub api_version: Option<String>,
    pub category: String,
    #[serde(rename = "type")]
    pub clase: String,
    pub price: f64,
    pub downloads: u64,
    pub dev_name: String,
    pub updated_at: String,
}

/// Si este motor puede con un plugin de la tienda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vale {
    Si,
    /// Su autor no dijo para qué versión es: se sabe al instalarlo.
    QuienSabe,
    No,
}

impl DeTienda {
    pub fn gratis(&self) -> bool {
        self.clase == "free" && self.price <= 0.0
    }

    pub fn vale(&self) -> Vale {
        match self.api_version.as_deref() {
            None | Some("") => Vale::QuienSabe,
            Some(v) if v.starts_with(API) => Vale::Si,
            Some(_) => Vale::No,
        }
    }

    pub fn pagina(&self) -> String {
        format!("{TIENDA}/plugins/{}", self.id)
    }

    fn archivo(&self) -> String {
        format!("{}-{}.wasm", rutas::id_para(&self.name, |_| false), self.id)
    }
}

/// De dónde salió un plugin instalado.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origen {
    pub id: u64,
    pub version: String,
}

fn red() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .user_agent("majestic-host")
        .build()
}

fn donde() -> String {
    let otra = std::env::var(VARIABLE_TIENDA).ok().filter(|o| !o.is_empty());
    otra.as_deref().unwrap_or(TIENDA).trim_end_matches('/').to_string()
}

fn fallo(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Status(403 | 404, _) => "su autor todavía no lo ha publicado".into(),
        ureq::Error::Status(429, _) => "la tienda pide ir más despacio: prueba en un minuto".into(),
        ureq::Error::Status(n, _) => format!("la tienda contestó con el error {n}"),
        ureq::Error::Transport(t) => format!("no hay conexión con la tienda: {t}"),
    }
}

/// Las fichas que se entienden. Los datos que faltan llegan como `null`, y una ficha rara no puede dejar sin tienda. Las que
/// no tienen versión están a medias: su autor aún no ha subido nada.
fn fichas(trozo: Vec<serde_json::Value>) -> impl Iterator<Item = DeTienda> {
    trozo.into_iter().filter_map(|mut ficha| {
        ficha.as_object_mut()?.retain(|_, v| !v.is_null());
        serde_json::from_value(ficha).ok().filter(|p: &DeTienda| !p.version.is_empty())
    })
}

/// Todo lo que hay, primero lo que este motor entiende y, dentro, lo más bajado.
pub fn traer() -> Result<Vec<DeTienda>, String> {
    let (red, donde) = (red(), donde());
    let mut todos: Vec<DeTienda> = Vec::new();
    for pagina in 1..=PAGINAS {
        let url = format!("{donde}/api/v1/rest/plugins?limit={POR_PAGINA}&page={pagina}");
        let trozo: Vec<serde_json::Value> = red
            .get(&url)
            .call()
            .map_err(|e| fallo(&e))?
            .into_json()
            .map_err(|e| format!("la lista de la tienda no se entiende: {e}"))?;
        let ultima = trozo.len() < POR_PAGINA;
        // Mientras se lee puede entrar uno nuevo y correr la lista: el de la frontera saldría dos veces.
        todos.extend(fichas(trozo));
        if ultima {
            break;
        }
    }
    todos.sort_by_key(|p| p.id);
    todos.dedup_by_key(|p| p.id);
    todos.sort_by_key(|p| (p.vale() as u8, std::cmp::Reverse(p.downloads), p.name.to_lowercase()));
    Ok(todos)
}

/// Lo baja y lo deja en el servidor. Se nota al reiniciar, y antes hay que decidir sus permisos.
pub fn instalar(servidor: &Path, plugin: &DeTienda) -> Result<PathBuf, String> {
    if !plugin.gratis() {
        return Err("es de pago: se compra y se baja en su página de la tienda".into());
    }
    let respuesta =
        red().get(&format!("{}/api/v1/rest/plugins/{}/download", donde(), plugin.id)).call().map_err(|e| fallo(&e))?;
    let mut bytes = Vec::new();
    respuesta
        .into_reader()
        .take(MAXIMO + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("la descarga se cortó: {e}"))?;
    guardar(servidor, plugin, &bytes).map_err(|e| e.to_string())
}

fn guardar(servidor: &Path, plugin: &DeTienda, bytes: &[u8]) -> io::Result<PathBuf> {
    if bytes.len() as u64 > MAXIMO {
        return Err(io::Error::other("es demasiado grande para ser un plugin"));
    }
    if !bytes.starts_with(WASM) {
        return Err(io::Error::other("lo que ha mandado la tienda no es un plugin"));
    }
    let mut origenes = origenes(servidor);
    // Al actualizar se cambia el mismo archivo, se llame como se llame; si estaba apagado, sigue apagado.
    let instalado =
        plugins::listar(servidor).into_iter().find(|p| origenes.get(&p.nombre).is_some_and(|o| o.id == plugin.id));
    let nombre = instalado.as_ref().map_or_else(|| plugin.archivo(), |p| p.nombre.clone());
    let ruta = instalado.map_or_else(|| plugins::carpeta(servidor).join(&nombre), |p| p.ruta);
    rutas::escribir(&ruta, bytes)?;
    origenes.insert(nombre, Origen { id: plugin.id, version: plugin.version.clone() });
    rutas::escribir(&servidor.join(ORIGENES), &serde_json::to_vec_pretty(&origenes)?)?;
    Ok(ruta)
}

/// Los plugins del servidor que vinieron de la tienda, por el nombre de su archivo.
pub fn origenes(servidor: &Path) -> BTreeMap<String, Origen> {
    fs::read(servidor.join(ORIGENES)).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_entiende_la_ficha_de_la_tienda() {
        let json = r#"[{"id":15,"name":"VEssentials","version":"1.2.8","api_version":"0.2.0","category":"Admin Tools","type":"free","price":0.0,"downloads":907,"dev_name":"vyPal","preview_url":"x","public_id":"I","created_at":"a","updated_at":"b"},{"id":2,"name":"Viejo","type":"paid","price":5.0,"api_version":"0.1.0"},{"id":3,"name":"?","type":"free","api_version":null}]"#;
        let lista: Vec<DeTienda> = serde_json::from_str(json).unwrap();
        assert_eq!((lista[0].vale(), lista[1].vale(), lista[2].vale()), (Vale::Si, Vale::No, Vale::QuienSabe));
        assert!(lista[0].gratis() && !lista[1].gratis());
        assert_eq!(lista[0].archivo(), "vessentials-15.wasm");
    }

    #[test]
    fn una_ficha_rara_no_deja_sin_tienda() {
        let json = r#"[{"id":1,"name":"Bien","version":"1","api_version":null,"category":null,"type":"free","price":0},{"id":2,"name":"A medias","version":null},{"id":"tres","version":"1"},7]"#;
        let lista: Vec<_> = fichas(serde_json::from_str(json).unwrap()).collect();
        assert_eq!(lista.len(), 1);
        assert!(lista[0].name == "Bien" && lista[0].gratis() && lista[0].vale() == Vale::QuienSabe);
    }

    #[test]
    fn se_guarda_solo_si_es_un_plugin_y_actualizar_cambia_el_mismo() {
        let dir = tempfile::tempdir().unwrap();
        let mut plugin = DeTienda {
            id: 7,
            name: "../Mi Plugin".into(),
            version: "1".into(),
            clase: "free".into(),
            ..DeTienda::default()
        };
        assert!(guardar(dir.path(), &plugin, b"This plugin is not yet published.").is_err());
        let ruta = guardar(dir.path(), &plugin, b"\0asmuno").unwrap();
        assert_eq!(ruta, dir.path().join("plugins/mi-plugin-7.wasm"));

        plugins::activar(&plugins::listar(dir.path())[0], false).unwrap();
        plugin.version = "2".into();
        plugin.name = "Otro nombre".into();
        guardar(dir.path(), &plugin, b"\0asmdos").unwrap();
        let lista = plugins::listar(dir.path());
        assert_eq!((lista.len(), lista[0].activo), (1, false), "sigue siendo el mismo y sigue apagado");
        assert_eq!(fs::read(&lista[0].ruta).unwrap(), b"\0asmdos");
        assert_eq!(origenes(dir.path())["mi-plugin-7.wasm"], Origen { id: 7, version: "2".into() });
    }
}
