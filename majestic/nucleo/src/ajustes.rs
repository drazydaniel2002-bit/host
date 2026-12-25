//! Los ajustes de un servidor que no son del juego (`majestic.toml`): cómo se llama, cuánto PC puede usar, cuándo se
//! copia, cuándo se reinicia. Los del juego están en `core.toml` ([`crate::configuracion`]).
use crate::rutas;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::Path};

pub const ARCHIVO: &str = "majestic.toml";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ajustes {
    pub nombre: String,
    /// Segundos desde 1970.
    pub creado: u64,
    /// Se enciende al abrir Majestic Host.
    pub encender_al_abrir: bool,
    pub rendimiento: Rendimiento,
    pub reinicio: Reinicio,
    pub copias: Copias,
    pub red: Red,
    pub arranque: Arranque,
    pub tareas: Vec<Tarea>,
}

impl Default for Ajustes {
    fn default() -> Self {
        Self {
            nombre: "Mi servidor".into(),
            creado: 0,
            encender_al_abrir: false,
            rendimiento: Rendimiento::default(),
            reinicio: Reinicio::default(),
            copias: Copias::default(),
            red: Red::default(),
            arranque: Arranque::default(),
            tareas: Vec::new(),
        }
    }
}

/// Cuánto PC se lleva el servidor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modo {
    /// El PC es para el servidor: todos los núcleos y prioridad alta.
    Dedicado,
    /// Juegas en este mismo PC: el servidor le deja al juego la mitad de los hilos (u ocho, si el PC es grande).
    #[default]
    Compartido,
    /// Lo mínimo: para un PC flojo o para tenerlo de fondo.
    Ligero,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Prioridad {
    /// La del modo.
    #[default]
    Automatica,
    Baja,
    Normal,
    Superior,
    Alta,
}

/// Qué compilación del motor se usa.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Variante {
    /// La más rápida que entiende tu procesador.
    #[default]
    Automatica,
    /// Cualquier PC de 64 bits.
    Compatible,
    /// Procesadores con AVX2 (Intel desde 2013, AMD desde 2015).
    Avx2,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rendimiento {
    pub modo: Modo,
    /// Hilos del procesador para el servidor; 0, los del modo.
    pub hilos: u16,
    /// Hilos que crean terreno nuevo; 0, los del modo.
    pub hilos_terreno: u16,
    pub prioridad: Prioridad,
    pub variante: Variante,
    /// Hilos del procesador en los que puede correr (vacío: en todos).
    pub fijar_a: Vec<u16>,
    /// Que Windows no suspenda el PC con el servidor encendido.
    pub sin_suspender: bool,
}

impl Default for Rendimiento {
    fn default() -> Self {
        Self {
            modo: Modo::default(),
            hilos: 0,
            hilos_terreno: 0,
            prioridad: Prioridad::default(),
            variante: Variante::default(),
            fijar_a: Vec::new(),
            sin_suspender: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reinicio {
    /// Si el motor se cae, se vuelve a encender solo.
    pub si_se_cae: bool,
    /// Tras tantas caídas en una hora se queda apagado.
    pub maximo_por_hora: u32,
    /// Si lleva tantos segundos sin completar un tick, se reinicia; 0, nunca.
    pub si_se_cuelga_s: u32,
    /// Lo que se espera a que guarde y se apague antes de forzarlo.
    pub espera_apagado_s: u32,
}

impl Default for Reinicio {
    fn default() -> Self {
        Self { si_se_cae: true, maximo_por_hora: 5, si_se_cuelga_s: 90, espera_apagado_s: 90 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Copias {
    /// Copias solas mientras está encendido.
    pub activas: bool,
    pub cada_min: u32,
    /// Cuántas de las automáticas se guardan; las hechas a mano no se borran solas.
    pub guardar: u32,
    /// Otra al apagarlo.
    pub al_apagar: bool,
    /// Solo si ha entrado alguien desde la última.
    pub solo_con_gente: bool,
    /// Compresión zstd, de 1 a 19: más alto, más pequeño y más lento.
    pub nivel: i32,
}

impl Default for Copias {
    fn default() -> Self {
        Self { activas: true, cada_min: 60, guardar: 12, al_apagar: false, solo_con_gente: true, nivel: 3 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Red {
    /// Abre el puerto en el router (UPnP) mientras está encendido.
    pub abrir_router: bool,
}

/// Con qué se abre el motor. No hay nada de memoria: el motor no es de Java y coge la que usa.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Arranque {
    /// Se escriben en la consola en cuanto termina de arrancar.
    pub comandos: Vec<String>,
    /// Lo que se añade detrás del motor.
    pub argumentos: Vec<String>,
    /// Variables de entorno que se le dan además de las de Majestic Host.
    pub variables: BTreeMap<String, String>,
    /// La próxima vez, solo esa, pone al día todos los chunks de un mundo de una versión anterior.
    pub actualizar_mundo: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tarea {
    pub activa: bool,
    pub cuando: Cuando,
    pub accion: Accion,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cuando {
    /// Cada tantos minutos con el servidor encendido.
    CadaMin(u32),
    /// Todos los días a esta hora del PC.
    Diaria { hora: u8, minuto: u8 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Accion {
    /// Avisa en el chat y reinicia.
    Reiniciar {
        aviso_s: u32,
    },
    Comando(String),
    Anuncio(String),
    Copia,
}

impl Ajustes {
    /// Los de la carpeta de un servidor. `None` si ahí no hay ninguno.
    pub fn leer(carpeta: &Path) -> io::Result<Option<Self>> {
        match fs::read_to_string(carpeta.join(ARCHIVO)) {
            Ok(texto) => toml::from_str::<Self>(&texto)
                .map(|a| Some(a.dentro_de_limites()))
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn guardar(&self, carpeta: &Path) -> io::Result<()> {
        let texto =
            toml::to_string_pretty(&self.clone().dentro_de_limites()).map_err(|e| io::Error::other(e.to_string()))?;
        rutas::escribir(&carpeta.join(ARCHIVO), texto.as_bytes())
    }

    /// Un número escrito a mano no puede dejar una copia cada segundo ni un aviso eterno.
    fn dentro_de_limites(mut self) -> Self {
        self.nombre = self.nombre.trim().chars().take(48).collect();
        if self.nombre.is_empty() {
            self.nombre = Self::default().nombre;
        }
        self.copias.cada_min = self.copias.cada_min.clamp(5, 60 * 24 * 7);
        self.copias.guardar = self.copias.guardar.clamp(1, 500);
        self.copias.nivel = self.copias.nivel.clamp(1, 19);
        self.reinicio.maximo_por_hora = self.reinicio.maximo_por_hora.clamp(1, 60);
        self.reinicio.espera_apagado_s = self.reinicio.espera_apagado_s.clamp(10, 900);
        if self.reinicio.si_se_cuelga_s != 0 {
            self.reinicio.si_se_cuelga_s = self.reinicio.si_se_cuelga_s.clamp(20, 3600);
        }
        for textos in [&mut self.arranque.comandos, &mut self.arranque.argumentos] {
            textos.retain(|t| !t.trim().is_empty() && !t.contains(['\n', '\r', '\0']));
        }
        self.arranque.variables.retain(|nombre, valor| {
            !nombre.is_empty()
                && nombre.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && !valor.contains('\0')
                // Las de Majestic Host las pone el guardián.
                && !nombre.to_ascii_uppercase().starts_with("MAJESTIC_")
        });
        for tarea in &mut self.tareas {
            match &mut tarea.cuando {
                Cuando::CadaMin(min) => *min = (*min).clamp(1, 60 * 24 * 7),
                Cuando::Diaria { hora, minuto } => {
                    *hora = (*hora).min(23);
                    *minuto = (*minuto).min(59);
                }
            }
            if let Accion::Reiniciar { aviso_s } = &mut tarea.accion {
                *aviso_s = (*aviso_s).min(600);
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_guardan_y_se_leen_enteros() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Ajustes::leer(dir.path()).unwrap().is_none());
        let ajustes = Ajustes {
            nombre: "Survival".into(),
            tareas: vec![
                Tarea {
                    activa: true,
                    cuando: Cuando::Diaria { hora: 5, minuto: 30 },
                    accion: Accion::Reiniciar { aviso_s: 60 },
                },
                Tarea { activa: false, cuando: Cuando::CadaMin(15), accion: Accion::Comando("say hola".into()) },
                Tarea { activa: true, cuando: Cuando::CadaMin(30), accion: Accion::Copia },
            ],
            arranque: Arranque {
                comandos: vec!["say hola".into()],
                argumentos: Vec::new(),
                variables: BTreeMap::from([("RUST_LOG".into(), "debug".into())]),
                actualizar_mundo: true,
            },
            ..Ajustes::default()
        };
        ajustes.guardar(dir.path()).unwrap();
        assert_eq!(Ajustes::leer(dir.path()).unwrap().unwrap(), ajustes);
    }

    #[test]
    fn lo_que_falta_va_por_defecto_y_lo_absurdo_se_recorta() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(ARCHIVO),
            "nombre = \"A\"\n[copias]\ncada_min = 0\nnivel = 99\n[[tareas]]\nactiva = true\ncuando = { cada_min = 0 }\naccion = \"copia\"\n",
        )
        .unwrap();
        let a = Ajustes::leer(dir.path()).unwrap().unwrap();
        assert_eq!(a.copias.cada_min, 5);
        assert_eq!(a.copias.nivel, 19);
        assert_eq!(a.copias.guardar, 12);
        assert_eq!(a.tareas[0].cuando, Cuando::CadaMin(1));
        assert_eq!(a.rendimiento, Rendimiento::default());
    }

    #[test]
    fn el_arranque_no_deja_colar_lineas_ni_las_variables_de_majestic() {
        let dir = tempfile::tempdir().unwrap();
        let variables = [("MAJESTIC_HILOS", "99"), ("RUST_LOG", "debug"), ("A B", "x"), ("", "y")];
        let arranque = Arranque {
            comandos: vec!["say uno".into(), "  ".into(), "a\nstop".into()],
            variables: variables.map(|(n, v)| (n.to_string(), v.to_string())).into(),
            ..Arranque::default()
        };
        Ajustes { arranque, ..Ajustes::default() }.guardar(dir.path()).unwrap();
        let a = Ajustes::leer(dir.path()).unwrap().unwrap().arranque;
        assert_eq!(a.comandos, ["say uno"]);
        assert_eq!(a.variables.keys().collect::<Vec<_>>(), ["RUST_LOG"]);
    }

    #[test]
    fn un_archivo_roto_no_se_confunde_con_uno_que_falta() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(ARCHIVO), "nombre = ").unwrap();
        assert!(Ajustes::leer(dir.path()).is_err());
    }
}
