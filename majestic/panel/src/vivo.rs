//! Lo que se sabe de un servidor en cada momento, y el hilo que habla con su guardián. La ventana nunca espera: ni a
//! abrir el guardián, ni a conectar, ni a mandar.
use crate::ansi::{self, Renglon};
use majestic_host_nucleo::{
    cliente::{self, Conexion},
    protocolo::{Aviso, Estado, EstadoCopia, Jugador, Medida, Orden, Router},
};
use std::{collections::VecDeque, path::PathBuf, sync::mpsc, thread, time::Duration};

/// Lo que se guarda de la consola y de las medidas (una por segundo: diez minutos).
pub const LINEAS: usize = 5000;
pub const MEDIDAS: usize = 600;
const ESPERA_CORTE: Duration = Duration::from_millis(200);

/// Lo que llega a la ventana desde los hilos: de qué servidor, de qué conexión y qué.
pub struct Suceso {
    pub id: String,
    pub vez: u64,
    pub que: Que,
}

pub enum Que {
    Aviso(Aviso),
    /// Se cortó la conexión, pero el guardián sigue: el servidor está como estaba y se vuelve a conectar.
    Corte,
    /// Ya no hay guardián, o no se pudo conectar (y por qué).
    Fin(Option<String>),
}

#[derive(Default)]
pub struct Vivo {
    pub estado: Estado,
    pub lineas: VecDeque<Renglon>,
    pub medidas: VecDeque<Medida>,
    pub jugadores: Vec<Jugador>,
    pub copia: Option<EstadoCopia>,
    pub router: Router,
    /// Cuántas líneas viejas se han tirado ya: la consola lo usa para seguir en su sitio.
    pub tiradas: u64,
    ordenes: Option<mpsc::Sender<Orden>>,
    /// La conexión de ahora: lo que diga una anterior ya no cuenta.
    vez: u64,
    /// Aún no ha llegado ninguna línea de esta conexión. Un guardián nuevo las cuenta desde el principio.
    sin_lineas: bool,
}

impl Vivo {
    pub fn conectado(&self) -> bool {
        self.ordenes.is_some()
    }

    pub fn ultima(&self) -> Option<&Medida> {
        self.medidas.back().filter(|_| self.estado.encendido())
    }

    /// Conecta con su guardián; con `abrirlo`, lo abre si no está. `primera` se manda nada más entrar.
    pub fn conectar(
        &mut self,
        id: &str,
        abrirlo: Option<PathBuf>,
        primera: Option<Orden>,
        sucesos: async_channel::Sender<Suceso>,
    ) {
        self.vez += 1;
        self.sin_lineas = true;
        let (tx, rx) = mpsc::channel();
        if let Some(orden) = primera {
            let _ = tx.send(orden);
        }
        self.ordenes = Some(tx);
        let solo_mirar = abrirlo.is_none();
        let (id, vez) = (id.to_string(), self.vez);
        thread::spawn(move || {
            let avisar = {
                let (id, sucesos) = (id.clone(), sucesos);
                move |que| drop(sucesos.send_blocking(Suceso { id: id.clone(), vez, que }))
            };
            if let Some(programa) = abrirlo
                && let Err(e) = cliente::asegurar_guardian(&id, &programa)
            {
                return avisar(Que::Fin(Some(e.to_string())));
            }
            let cada_aviso = {
                let (avisar, id) = (avisar.clone(), id.clone());
                move |aviso: Option<Aviso>| {
                    avisar(match aviso {
                        Some(aviso) => Que::Aviso(aviso),
                        None => {
                            // Un guardián que se cierra corta y suelta el candado casi a la vez.
                            thread::sleep(ESPERA_CORTE);
                            if cliente::hay_guardian(&id) { Que::Corte } else { Que::Fin(None) }
                        }
                    });
                }
            };
            match Conexion::abrir(&id, LINEAS, cada_aviso) {
                Ok(mut conexion) => {
                    // Al soltar el `Sender` (o cerrar la ventana) se acaba el bucle y con él la conexión.
                    for orden in rx {
                        if conexion.mandar(&orden).is_err() {
                            break;
                        }
                    }
                }
                // Se ha cerrado justo ahora: no es un error.
                Err(_) if solo_mirar && !cliente::hay_guardian(&id) => avisar(Que::Fin(None)),
                Err(e) => avisar(Que::Fin(Some(e.to_string()))),
            }
        });
    }

    pub fn mandar(&self, orden: Orden) -> bool {
        self.ordenes.as_ref().is_some_and(|o| o.send(orden).is_ok())
    }

    /// Apunta lo que ha pasado. Devuelve `false` si es de una conexión vieja.
    pub fn apuntar(&mut self, vez: u64, que: &Que) -> bool {
        if vez != self.vez {
            return false;
        }
        match que {
            Que::Corte => self.ordenes = None,
            Que::Fin(_) => {
                self.ordenes = None;
                // Sin guardián no hay motor: se cierran a la vez.
                if self.estado.vivo() {
                    self.estado = Estado::Apagado;
                }
                self.jugadores.clear();
                self.router = Router::Sin;
                if matches!(self.copia, Some(EstadoCopia::Haciendo { .. })) {
                    self.copia = None;
                }
            }
            Que::Aviso(aviso) => match aviso {
                Aviso::Dentro { .. } | Aviso::Error { .. } | Aviso::Completar { .. } => {}
                Aviso::Estado { estado } => {
                    if *estado == Estado::Arrancando {
                        self.medidas.clear();
                    }
                    if !estado.encendido() {
                        self.jugadores.clear();
                    }
                    self.estado = estado.clone();
                }
                Aviso::Linea { linea } => {
                    if std::mem::take(&mut self.sin_lineas) {
                        self.olvidar_consola();
                    }
                    if self.lineas.back().is_none_or(|u| linea.n > u.n) {
                        self.lineas.push_back(ansi::renglon(linea));
                        while self.lineas.len() > LINEAS {
                            self.lineas.pop_front();
                            self.tiradas += 1;
                        }
                    }
                }
                Aviso::Medida { medida } => {
                    if self.medidas.back().is_none_or(|u| medida.cuando > u.cuando) {
                        self.medidas.push_back(*medida);
                        if self.medidas.len() > MEDIDAS {
                            self.medidas.pop_front();
                        }
                    }
                }
                Aviso::Jugadores { jugadores } => self.jugadores.clone_from(jugadores),
                Aviso::Copia { copia } => self.copia = Some(copia.clone()),
                Aviso::Router { router } => self.router = router.clone(),
            },
        }
        true
    }

    pub fn olvidar_consola(&mut self) {
        self.tiradas += self.lineas.len() as u64;
        self.lineas.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use majestic_host_nucleo::protocolo::{Linea, Origen};

    fn linea(n: u64) -> Que {
        Que::Aviso(Aviso::Linea { linea: Linea { n, origen: Origen::Motor, texto: format!("l{n}") } })
    }

    #[test]
    fn no_repite_lineas_ni_guarda_de_mas_ni_hace_caso_a_una_conexion_vieja() {
        let mut v = Vivo::default();
        for n in [1, 2, 2, 1, 3] {
            assert!(v.apuntar(0, &linea(n)));
        }
        assert_eq!(v.lineas.len(), 3);
        assert!(!v.apuntar(7, &linea(4)));
        for n in 4..=LINEAS as u64 + 10 {
            v.apuntar(0, &linea(n));
        }
        assert_eq!((v.lineas.len(), v.tiradas), (LINEAS, 10));

        v.apuntar(0, &Que::Aviso(Aviso::Estado { estado: Estado::Encendido { desde: 1 } }));
        v.apuntar(0, &Que::Aviso(Aviso::Medida { medida: Medida { cuando: 5, ..Medida::default() } }));
        assert!(v.ultima().is_some());
        // Un corte no apaga nada: el servidor sigue y lo que se enseña también.
        v.apuntar(0, &Que::Corte);
        assert_eq!(v.estado, Estado::Encendido { desde: 1 });
        assert!(v.ultima().is_some() && !v.conectado());
        v.apuntar(0, &Que::Fin(None));
        assert_eq!(v.estado, Estado::Apagado);
        assert!(v.ultima().is_none() && !v.conectado());
    }
}
