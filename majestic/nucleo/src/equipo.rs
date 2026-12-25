//! El PC: procesador, memoria y disco, y qué parte se lleva el servidor según el modo.
use crate::ajustes::{Modo, Prioridad, Rendimiento, Variante};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Equipo {
    pub procesador: String,
    /// Núcleos de verdad y los hilos que ve el sistema.
    pub nucleos: u16,
    pub hilos: u16,
    pub memoria: u64,
    pub memoria_libre: u64,
    pub disco_libre: u64,
    /// `None` si el sistema no lo dice.
    pub disco_solido: Option<bool>,
    pub avx2: bool,
    pub sistema: String,
}

impl Equipo {
    /// Lee el PC; `carpeta` dice de qué disco se mira el espacio.
    pub fn leer(carpeta: &Path) -> Self {
        let mut equipo = Self::sin_disco();
        equipo.mirar_disco(carpeta);
        equipo
    }

    /// Lo que se sabe al instante. Los discos van aparte: uno de red que no contesta puede tardar segundos.
    pub fn sin_disco() -> Self {
        let mut sistema = sysinfo::System::new();
        sistema.refresh_memory();
        sistema.refresh_cpu_list(sysinfo::CpuRefreshKind::nothing());
        let hilos = std::thread::available_parallelism().map_or(1, |n| n.get() as u16);
        let procesador = sistema
            .cpus()
            .first()
            .map(|c| c.brand().split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|b| !b.is_empty())
            .unwrap_or_else(|| "Procesador".into());
        let nucleos = sysinfo::System::physical_core_count().map_or(hilos, |n| n as u16).clamp(1, hilos.max(1));
        Self {
            procesador,
            nucleos,
            hilos,
            memoria: sistema.total_memory(),
            memoria_libre: sistema.available_memory(),
            disco_libre: 0,
            disco_solido: None,
            avx2: avx2(),
            sistema: sysinfo::System::long_os_version().unwrap_or_else(|| std::env::consts::OS.into()),
        }
    }

    fn mirar_disco(&mut self, carpeta: &Path) {
        let discos = sysinfo::Disks::new_with_refreshed_list();
        // El disco de la carpeta es el del punto de montaje más largo que la contiene.
        let carpeta = carpeta.ancestors().find_map(|p| p.canonicalize().ok()).unwrap_or_default();
        let sin_prefijo = |p: &Path| p.to_string_lossy().replace("\\\\?\\", "");
        let carpeta = std::path::PathBuf::from(sin_prefijo(&carpeta));
        let disco = discos
            .list()
            .iter()
            .filter(|d| carpeta.starts_with(sin_prefijo(d.mount_point())))
            .max_by_key(|d| d.mount_point().as_os_str().len());
        self.disco_libre = disco.map_or(0, sysinfo::Disk::available_space);
        self.disco_solido = disco.and_then(|d| match d.kind() {
            sysinfo::DiskKind::SSD => Some(true),
            sysinfo::DiskKind::HDD => Some(false),
            sysinfo::DiskKind::Unknown(_) => None,
        });
    }
}

/// Todo lo que pide una compilación `x86-64-v3`, no solo AVX2: si falta algo, el motor se cerraría al abrir.
#[cfg(target_arch = "x86_64")]
fn avx2() -> bool {
    std::arch::is_x86_feature_detected!("avx2")
        && std::arch::is_x86_feature_detected!("bmi1")
        && std::arch::is_x86_feature_detected!("bmi2")
        && std::arch::is_x86_feature_detected!("f16c")
        && std::arch::is_x86_feature_detected!("fma")
        && std::arch::is_x86_feature_detected!("lzcnt")
        && std::arch::is_x86_feature_detected!("movbe")
}

#[cfg(not(target_arch = "x86_64"))]
const fn avx2() -> bool {
    false
}

/// Lo que se le da al motor al encenderlo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reparto {
    pub hilos: u16,
    pub hilos_terreno: u16,
    pub prioridad: Prioridad,
    pub avx2: bool,
}

/// El reparto del modo, con lo que se haya puesto a mano encima.
pub fn reparto(r: &Rendimiento, equipo: &Equipo) -> Reparto {
    let todos = equipo.hilos.max(1);
    // Con la afinidad puesta, más hilos que procesadores permitidos solo estorban.
    let techo = match r.fijar_a.iter().filter(|h| **h < todos).count() as u16 {
        0 => todos,
        n => n,
    };
    let del_modo = match r.modo {
        Modo::Dedicado => todos,
        Modo::Compartido => todos.div_ceil(2).max(2),
        Modo::Ligero => 2,
    };
    let hilos = if r.hilos == 0 { del_modo } else { r.hilos }.clamp(1, techo);
    let terreno_del_modo = match r.modo {
        // El terreno nuevo es lo que más pide: deja sitio al hilo del juego y a la red.
        Modo::Dedicado => (hilos * 3 / 4).clamp(1, 24),
        Modo::Compartido => (hilos / 2).clamp(1, 8),
        Modo::Ligero => 1,
    };
    let hilos_terreno = if r.hilos_terreno == 0 { terreno_del_modo } else { r.hilos_terreno }.clamp(1, hilos);
    let prioridad = match (r.prioridad, r.modo) {
        (Prioridad::Automatica, Modo::Dedicado) => Prioridad::Alta,
        (Prioridad::Automatica, Modo::Compartido) => Prioridad::Normal,
        (Prioridad::Automatica, Modo::Ligero) => Prioridad::Baja,
        (puesta, _) => puesta,
    };
    Reparto {
        hilos,
        hilos_terreno,
        prioridad,
        avx2: match r.variante {
            Variante::Automatica | Variante::Avx2 => equipo.avx2,
            Variante::Compatible => false,
        },
    }
}

/// Las distancias que aguanta este PC: el mundo que ve cada jugador y el que se mueve a su alrededor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Distancias {
    pub vista: u8,
    pub simulacion: u8,
}

/// Un punto de partida prudente: por núcleos y memoria, y menos si el PC se comparte con el juego.
pub fn distancias(modo: Modo, equipo: &Equipo) -> Distancias {
    let gib = equipo.memoria / (1 << 30);
    let puntos = equipo.nucleos.min(16) + u16::from(gib >= 15) * 2 + u16::from(gib >= 30) * 2;
    let (vista, simulacion) = match puntos {
        0..=3 => (8, 5),
        4..=7 => (10, 6),
        8..=11 => (12, 8),
        12..=15 => (16, 10),
        _ => (20, 12),
    };
    match modo {
        Modo::Dedicado => Distancias { vista, simulacion },
        Modo::Compartido => Distancias { vista: vista.min(12), simulacion: simulacion.min(8) },
        Modo::Ligero => Distancias { vista: 6, simulacion: 4 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(nucleos: u16, hilos: u16, gib: u64) -> Equipo {
        Equipo {
            procesador: "CPU".into(),
            nucleos,
            hilos,
            memoria: gib << 30,
            memoria_libre: gib << 29,
            disco_libre: 0,
            disco_solido: None,
            avx2: true,
            sistema: String::new(),
        }
    }

    #[test]
    fn el_reparto_nunca_pasa_de_lo_que_hay() {
        for hilos in [1u16, 2, 4, 6, 8, 12, 16, 24, 32, 64] {
            for modo in [Modo::Dedicado, Modo::Compartido, Modo::Ligero] {
                for (a_mano, terreno) in [(0, 0), (500, 500), (3, 9)] {
                    let r = Rendimiento { modo, hilos: a_mano, hilos_terreno: terreno, ..Rendimiento::default() };
                    let p = reparto(&r, &pc(hilos.div_ceil(2), hilos, 16));
                    assert!(p.hilos >= 1 && p.hilos <= hilos, "{modo:?} {hilos} {p:?}");
                    assert!(p.hilos_terreno >= 1 && p.hilos_terreno <= p.hilos, "{p:?}");
                }
            }
        }
    }

    #[test]
    fn cada_modo_deja_lo_que_promete() {
        let equipo = pc(8, 16, 32);
        let con = |modo| reparto(&Rendimiento { modo, ..Rendimiento::default() }, &equipo);
        assert_eq!(con(Modo::Dedicado).hilos, 16);
        assert_eq!(con(Modo::Dedicado).prioridad, Prioridad::Alta);
        assert_eq!(con(Modo::Compartido).hilos, 8);
        assert_eq!(con(Modo::Compartido).prioridad, Prioridad::Normal);
        assert_eq!(con(Modo::Ligero).hilos, 2);
    }

    #[test]
    fn fijarlo_a_unos_hilos_baja_los_suyos() {
        let r = Rendimiento { modo: Modo::Dedicado, fijar_a: vec![0, 1, 2, 99], ..Rendimiento::default() };
        assert_eq!(reparto(&r, &pc(8, 16, 32)).hilos, 3);
    }

    #[test]
    fn sin_avx2_nunca_se_elige_esa_compilacion() {
        let mut equipo = pc(4, 8, 16);
        equipo.avx2 = false;
        let r = Rendimiento { variante: Variante::Avx2, ..Rendimiento::default() };
        assert!(!reparto(&r, &equipo).avx2);
    }

    #[test]
    fn mas_pc_nunca_da_menos_distancia() {
        for modo in [Modo::Dedicado, Modo::Compartido] {
            let mut antes = Distancias { vista: 0, simulacion: 0 };
            for (nucleos, gib) in [(2, 4), (4, 8), (6, 16), (8, 16), (12, 32), (16, 64)] {
                let d = distancias(modo, &pc(nucleos, nucleos * 2, gib));
                assert!(d.vista >= antes.vista && d.simulacion >= antes.simulacion);
                assert!(d.simulacion <= d.vista);
                antes = d;
            }
        }
    }

    #[test]
    fn se_lee_este_pc() {
        let equipo = Equipo::leer(Path::new("."));
        assert!(equipo.hilos >= 1 && equipo.nucleos >= 1 && equipo.nucleos <= equipo.hilos);
        assert!(equipo.memoria > 0);
        assert!(!equipo.procesador.is_empty());
    }
}
