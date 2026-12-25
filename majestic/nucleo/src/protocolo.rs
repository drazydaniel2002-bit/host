//! Lo que se dicen el guardián de un servidor y quien lo maneja (el panel, Majestic Launcher o la línea de comandos).
//!
//! Un mensaje JSON por línea, por TCP en `127.0.0.1`. El primero del cliente lleva la clave que el guardián dejó en
//! `guardian.json`, en la carpeta del servidor: quien no puede leer esa carpeta no puede mandar.
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

/// Sube si un mensaje cambia de forma que un cliente viejo no lo entienda.
pub const VERSION: u32 = 1;
pub const ARCHIVO: &str = "guardian.json";
/// La línea más larga que se acepta de un cliente.
pub const LINEA_MAXIMA: u64 = 64 * 1024;

/// Dónde escucha el guardián de un servidor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Direccion {
    pub version: u32,
    pub puerto: u16,
    pub clave: String,
    pub pid: u32,
}

impl Direccion {
    pub fn leer(carpeta: &Path) -> Option<Self> {
        serde_json::from_slice(&fs::read(carpeta.join(ARCHIVO)).ok()?).ok()
    }
}

/// Del cliente al guardián.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "orden", rename_all = "snake_case")]
pub enum Orden {
    /// La primera: la clave, y cuántas líneas de la consola quiere de golpe.
    Entrar {
        clave: String,
        lineas: usize,
    },
    Encender,
    Apagar,
    Reiniciar,
    /// Sin guardar: solo si no responde.
    Forzar,
    Comando {
        texto: String,
    },
    Copiar {
        nota: String,
    },
    /// Qué puede seguir a un comando a medio escribir. Contesta [`Aviso::Completar`] con el mismo `n`, solo a quien
    /// pregunta y solo si el servidor está encendido.
    Completar {
        n: u32,
        texto: String,
    },
    /// Los ajustes de `majestic.toml` han cambiado.
    Releer,
    /// Apaga el servidor (si está encendido) y cierra el guardián.
    Salir,
}

/// Del guardián al cliente.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "aviso", rename_all = "snake_case")]
pub enum Aviso {
    /// Clave buena.
    Dentro {
        version: u32,
    },
    Estado {
        estado: Estado,
    },
    Linea {
        linea: Linea,
    },
    Medida {
        medida: Medida,
    },
    Jugadores {
        jugadores: Vec<Jugador>,
    },
    Copia {
        copia: EstadoCopia,
    },
    Router {
        router: Router,
    },
    Completar {
        n: u32,
        /// Desde qué byte del texto se cambia por una de las opciones.
        desde: usize,
        opciones: Vec<String>,
    },
    Error {
        texto: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "es", rename_all = "snake_case")]
pub enum Estado {
    #[default]
    Apagado,
    Arrancando,
    /// Segundos desde 1970 en que terminó de arrancar.
    Encendido {
        desde: u64,
    },
    Apagando,
    /// Se cayó; si `reintento_s` no es 0, vuelve a encenderse solo en esos segundos.
    Caido {
        motivo: String,
        reintento_s: u32,
    },
}

impl Estado {
    /// El motor existe como proceso.
    pub fn vivo(&self) -> bool {
        matches!(self, Self::Arrancando | Self::Encendido { .. } | Self::Apagando)
    }

    pub fn encendido(&self) -> bool {
        matches!(self, Self::Encendido { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origen {
    Motor,
    /// Lo que ha escrito alguien en la consola.
    Comando,
    /// Lo que dice Majestic Host.
    Host,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Linea {
    /// Sube de uno en uno: sirve para no repetir al volver a conectar.
    pub n: u64,
    pub origen: Origen,
    /// Con los colores ANSI del motor.
    pub texto: String,
}

/// Cómo va el servidor, una vez por segundo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Medida {
    /// Segundos desde 1970 (los pone el guardián).
    pub cuando: u64,
    pub tps: f32,
    /// Milisegundos por tick en los últimos 5 segundos: la media, el que supera 1 de cada 20 y el peor.
    pub mspt: f32,
    pub mspt_p95: f32,
    pub mspt_max: f32,
    pub jugadores: u32,
    pub chunks: u32,
    pub entidades: u32,
    /// Memoria del motor en bytes y procesador en % de todo el PC (los mide el guardián).
    pub memoria: u64,
    pub cpu: f32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Jugador {
    pub nombre: String,
    pub uuid: String,
    pub ping: u32,
    pub mundo: String,
    pub modo: String,
    /// Entró con Bedrock.
    #[serde(default)]
    pub bedrock: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "es", rename_all = "snake_case")]
pub enum EstadoCopia {
    Haciendo { hecho: u64, total: u64 },
    Hecha { archivo: String, bytes: u64 },
    Fallo { texto: String },
}

/// El puerto en el router.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "es", rename_all = "snake_case")]
pub enum Router {
    #[default]
    Sin,
    Pidiendo,
    /// La IP de fuera, si el router la dice.
    Abierto {
        ip: Option<String>,
        puerto: u16,
    },
    Fallo {
        texto: String,
    },
}

/// Lo que escribe el motor en su salida para el guardián: una línea que empieza por este carácter y un JSON.
pub const MARCA_MOTOR: char = '\u{1e}';
/// Y al revés: el guardián le pide que guarde todo y deje de guardar solo…
pub const GUARDAR: &str = "\u{1e}guardar";
/// …y que siga como antes.
pub const SEGUIR: &str = "\u{1e}seguir";
/// …y qué puede seguir a un comando: `completar <de quién> <texto>`.
pub const COMPLETAR: &str = "\u{1e}completar";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum DelMotor {
    Medida(Medida),
    Jugadores {
        lista: Vec<Jugador>,
    },
    /// Terminó el guardado pedido con [`GUARDAR`].
    Guardado {
        bien: bool,
    },
    /// La respuesta a [`COMPLETAR`]; `n` es lo que se le mandó.
    Completar {
        n: String,
        desde: usize,
        opciones: Vec<String>,
    },
}

/// Lee una línea del motor si es para el guardián.
pub fn del_motor(linea: &str) -> Option<DelMotor> {
    serde_json::from_str(linea.strip_prefix(MARCA_MOTOR)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_mensajes_van_y_vuelven_en_una_linea() {
        let avisos = [
            Aviso::Dentro { version: VERSION },
            Aviso::Estado { estado: Estado::Caido { motivo: "a\nb".into(), reintento_s: 5 } },
            Aviso::Linea { linea: Linea { n: 7, origen: Origen::Motor, texto: "\u{1b}[32mhola\u{1b}[0m\r".into() } },
            Aviso::Copia { copia: EstadoCopia::Haciendo { hecho: 1, total: 2 } },
            Aviso::Router { router: Router::Abierto { ip: None, puerto: 25565 } },
        ];
        for aviso in avisos {
            let texto = serde_json::to_string(&aviso).unwrap();
            assert!(!texto.contains('\n'), "{texto}");
            assert_eq!(serde_json::from_str::<Aviso>(&texto).unwrap(), aviso);
        }
    }

    /// El texto exacto que escribe `crates/pumpkin/src/majestic.rs`.
    #[test]
    fn se_entiende_lo_que_dice_el_motor() {
        let linea = "\u{1e}{\"t\":\"medida\",\"tps\":20.0,\"mspt\":1.25,\"mspt_p95\":2.5,\"mspt_max\":9.0,\"jugadores\":3,\"chunks\":441,\"entidades\":80}";
        let Some(DelMotor::Medida(m)) = del_motor(linea) else { panic!() };
        assert_eq!((m.tps, m.jugadores, m.chunks), (20.0, 3, 441));
        let linea = "\u{1e}{\"t\":\"jugadores\",\"lista\":[{\"nombre\":\"Dan\",\"uuid\":\"u\",\"ping\":12,\"mundo\":\"minecraft:overworld\",\"modo\":\"survival\"}]}";
        assert!(matches!(del_motor(linea), Some(DelMotor::Jugadores { lista }) if lista[0].nombre == "Dan"));
        assert_eq!(del_motor("\u{1e}{\"t\":\"guardado\",\"bien\":true}"), Some(DelMotor::Guardado { bien: true }));
        let linea = "\u{1e}{\"desde\":3,\"n\":\"4-7\",\"opciones\":[\"day\"],\"t\":\"completar\"}";
        assert_eq!(
            del_motor(linea),
            Some(DelMotor::Completar { n: "4-7".into(), desde: 3, opciones: vec!["day".into()] })
        );
        assert_eq!(del_motor("{\"t\":\"guardado\",\"bien\":true}"), None);
        assert_eq!(del_motor("\u{1e}{\"t\":\"otra\"}"), None);
    }
}
