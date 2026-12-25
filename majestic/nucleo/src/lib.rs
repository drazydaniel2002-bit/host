//! Majestic Host sin interfaz: crear servidores de Minecraft en este PC, tenerlos encendidos y manejarlos.
//!
//! Lo usan el panel (`MajesticHost.exe`), `majestic-host-cli` y, cuando se integre, Majestic Launcher. No depende del
//! motor: lo abre como un programa aparte y habla con él por su consola, así que su licencia (LGPL) no cambia por la
//! del motor (GPL).
pub mod ajustes;
pub mod archivos;
pub mod cli;
pub mod cliente;
pub mod configuracion;
pub mod copias;
pub mod equipo;
pub mod guardian;
pub mod jugadores;
pub mod motor;
pub mod mundos;
pub mod plugins;
pub mod protocolo;
pub mod puente;
pub mod red;
pub mod rutas;
pub mod servidores;
pub mod sistema;
pub mod tareas;
pub mod tienda;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
