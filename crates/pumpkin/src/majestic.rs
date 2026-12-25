//! Majestic Host: el puente entre el motor y su guardián.
//!
//! El guardián abre el motor con `MAJESTIC_GUARDIAN=1`, le escribe comandos y lee lo que dice. Además de la consola de
//! siempre, el motor le cuenta cómo va en líneas que empiezan por [`MARCA`] y llevan un JSON, y entiende tres órdenes
//! con la misma marca: `guardar`, `seguir` y `completar`. El otro lado está en `majestic/nucleo/src/protocolo.rs`.
use std::{
    collections::VecDeque,
    env, io,
    io::{BufRead, Write},
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};

use pumpkin_core::{
    STOP_INTERRUPT,
    command::CommandSender,
    plugin::{loader::PluginLoader, server::server_command::ServerCommandEvent},
    server::Server,
    stop_server,
    world::World,
};
use pumpkin_util::serde_json::{Value, json};
use pumpkin_wasm_host::WasmPluginLoader;
use tokio::{
    select,
    sync::mpsc::{Receiver, channel},
    time::{MissedTickBehavior, interval},
};
use tracing::warn;

const MARCA: char = '\u{1e}';
const CADA: Duration = Duration::from_secs(1);
/// La velocidad se mide en los últimos cinco segundos, como los tiempos de los ticks.
const VENTANA: usize = 6;
/// El ping cambia siempre: la lista se repite cada tantos segundos aunque nadie entre ni salga.
const REPETIR_JUGADORES: u32 = 5;
/// Las propuestas que se dan para un comando a medio escribir: más no caben en ninguna lista.
const PROPUESTAS: usize = 40;

pub fn activo() -> bool {
    env::var_os("MAJESTIC_GUARDIAN").is_some_and(|v| v == "1")
}

/// En Windows una espera de 50 ms puede durar 62: el reloj va a saltos de 15,6. Cada tick llegaría tarde y a destiempo.
#[cfg(windows)]
pub fn fine_timer() {
    // SAFETY: `timeBeginPeriod` solo recibe un número y vale para todo el proceso hasta que termina.
    unsafe {
        windows_sys::Win32::Media::timeBeginPeriod(1);
    }
}

#[cfg(not(windows))]
pub const fn fine_timer() {}

/// En la compilación que aprende para PGO, escribe lo aprendido. LLVM lo deja para el final del programa, pero en Windows
/// `exit` cierra el proceso sin pasar por ahí.
#[cfg(majestic_pgo)]
pub fn save_profile() {
    unsafe extern "C" {
        fn __llvm_profile_dump() -> std::ffi::c_int;
    }
    // SAFETY: es de la biblioteca que Rust enlaza con `-Cprofile-generate`; no recibe nada y lleva su propio cerrojo.
    let mal = unsafe { __llvm_profile_dump() } != 0;
    if mal {
        warn!("No se ha podido guardar lo aprendido para PGO");
    }
}

#[cfg(not(majestic_pgo))]
pub const fn save_profile() {}

const DESCRIBIR: &str = "--majestic-describir";

/// `motor --majestic-describir <plugin>…`: en vez de abrir un servidor, dice qué es cada plugin. Detrás puede venir
/// `--init-settings`, para que un motor que no entienda esto no abra uno.
pub fn plugins_por_describir() -> Option<Vec<PathBuf>> {
    let mut args = env::args_os().skip(1);
    (args.next()? == DESCRIBIR).then(|| {
        args.filter(|a| a != "--init-settings")
            .map(PathBuf::from)
            .collect()
    })
}

/// Dice de cada plugin cómo se llama, de quién es y qué permisos pide, para poder decidirlos antes de encender. Un
/// `.wasm` se abre en su jaula sin darle ningún permiso, y de paso queda compilado para el arranque. Uno nativo no se
/// abre: solo con cargarlo ya corre su código, con todo el poder de un programa.
pub async fn describir(plugins: Vec<PathBuf>) {
    let loader = WasmPluginLoader::new(false);
    for ruta in plugins {
        let mut ficha = if loader.can_load(&ruta) {
            describir_wasm(&loader, &ruta).await
        } else {
            json!({ "bien": true, "nativo": true })
        };
        ficha["t"] = json!("plugin");
        ficha["archivo"] = json!(ruta.to_string_lossy());
        decir(&ficha);
    }
}

async fn describir_wasm(loader: &WasmPluginLoader, ruta: &Path) -> Value {
    match loader.load(ruta).await {
        Ok((_, ficha, _)) => json!({
            "bien": true,
            "nombre": ficha.name,
            "version": ficha.version,
            "autores": ficha.authors,
            "descripcion": ficha.description,
            "necesita": ficha.dependencies,
            "permisos": ficha.permissions,
            "firmado": loader.is_signed(ruta),
        }),
        Err(error) => json!({ "bien": false, "error": error.to_string() }),
    }
}

pub fn abrir(server: &Arc<Server>) {
    let (tx, rx) = channel(64);
    // Leer la entrada bloquea: va en un hilo suyo, que se queda ahí al apagar.
    thread::spawn(move || {
        for linea in io::stdin().lock().lines() {
            let Ok(linea) = linea else { break };
            if tx.blocking_send(linea).is_err() {
                return;
            }
        }
        // El guardián ya no está: nadie más podría apagar este servidor, y dejaría cogidos el puerto y el mundo.
        warn!("Majestic Host se ha cerrado: guardando y apagando.");
        stop_server();
    });
    server.spawn_task(obedecer(server.clone(), rx));
    server.spawn_task(contar(server.clone()));
}

/// Una línea para el guardián, entera de una vez.
fn decir(dicho: &Value) {
    let mut salida = io::stdout().lock();
    let _ = writeln!(salida, "{MARCA}{dicho}").and_then(|()| salida.flush());
}

async fn obedecer(server: Arc<Server>, mut lineas: Receiver<String>) {
    // Los mundos en los que se paró el guardado: `seguir` no enciende uno que ya estaba parado con `save-off`.
    let mut parados: Vec<Arc<World>> = Vec::new();
    loop {
        let linea = select! {
            linea = lineas.recv() => linea,
            () = STOP_INTERRUPT.cancelled() => None,
        };
        let Some(linea) = linea else { return };
        match linea.strip_prefix(MARCA) {
            Some("guardar") => {
                for world in server.worlds.load().iter() {
                    if world.level.save_enabled.swap(false, Ordering::Relaxed) {
                        parados.push(world.clone());
                    }
                }
                let bien = server.save_all().await.is_ok();
                decir(&json!({ "t": "guardado", "bien": bien }));
            }
            Some("seguir") => {
                for world in std::mem::take(&mut parados) {
                    world.level.save_enabled.store(true, Ordering::Relaxed);
                }
            }
            Some(orden) => {
                if let Some((n, texto)) = orden
                    .strip_prefix("completar ")
                    .and_then(|o| o.split_once(' '))
                {
                    decir(&completar(&server, n, texto));
                }
            }
            None => {
                let comando = linea.trim();
                if !comando.is_empty() {
                    mandar(&server, comando).await;
                }
            }
        }
    }
}

/// Como la consola del motor.
async fn mandar(server: &Arc<Server>, comando: &str) {
    let suceso = ServerCommandEvent::new(comando.to_string());
    if !server.plugin_manager.fire(server, suceso).await.cancelled {
        server
            .command_dispatcher
            .load()
            .handle_command(&CommandSender::Console.into_source(server), comando);
    }
}

/// Lo que puede seguir a un comando a medio escribir, y desde qué byte lo cambia. `n` vuelve tal cual: dice a qué
/// pregunta contesta.
fn completar(server: &Arc<Server>, n: &str, texto: &str) -> Value {
    let comando = texto.strip_prefix('/').unwrap_or(texto);
    let barra = texto.len() - comando.len();
    let dispatcher = server.command_dispatcher.load();
    let (desde, opciones): (usize, Vec<String>) = if comando.trim().is_empty() {
        let todos = dispatcher.get_all_commands();
        (0, todos.keys().map(ToString::to_string).collect())
    } else {
        let source = CommandSender::Console.into_source(server);
        let propuestas = dispatcher.suggest_with_range(comando, &source);
        let opciones = propuestas.suggestions.into_iter();
        (
            propuestas.range.start,
            opciones
                .take(PROPUESTAS)
                .map(|p| p.text.cached_text().clone())
                .collect(),
        )
    };
    json!({ "t": "completar", "n": n, "desde": desde + barra, "opciones": opciones })
}

/// Cada segundo dice cómo va. Calla si no hay ticks nuevos: así el guardián sabe que está colgado.
async fn contar(server: Arc<Server>) {
    let mut reloj = interval(CADA);
    reloj.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut antes = VecDeque::with_capacity(VENTANA);
    let mut gente = Value::Null;
    let mut sin_repetir = 0;
    loop {
        select! {
            _ = reloj.tick() => {}
            () = STOP_INTERRUPT.cancelled() => return,
        }
        let (ahora, ticks) = (Instant::now(), server.tick_count.load(Ordering::Relaxed));
        if antes.back().is_some_and(|(_, t)| *t == ticks) {
            continue;
        }
        if antes.len() == VENTANA {
            antes.pop_front();
        }
        antes.push_back((ahora, ticks));
        decir(&medida(&server, &antes));

        let lista = jugadores(&server);
        sin_repetir += 1;
        if sin_ping(&lista) != sin_ping(&gente)
            || (sin_repetir >= REPETIR_JUGADORES && lista != gente)
        {
            decir(&json!({ "t": "jugadores", "lista": lista }));
            gente = lista;
            sin_repetir = 0;
        }
    }
}

#[expect(clippy::cast_precision_loss, reason = "milisegundos para enseñar")]
fn medida(server: &Server, antes: &VecDeque<(Instant, i32)>) -> Value {
    let tps = match (antes.front(), antes.back()) {
        (Some((t0, n0)), Some((t1, n1))) if t1 > t0 => {
            f64::from(n1.wrapping_sub(*n0)) / t1.duration_since(*t0).as_secs_f64()
        }
        _ => f64::from(server.tick_rate_manager.tickrate()),
    };
    let ms = |nanos: i64| (nanos as f64 / 10_000.0).round() / 100.0;
    let mut ticks = server.get_tick_times_nanos_copy().to_vec();
    ticks
        .truncate(usize::try_from(server.tick_count.load(Ordering::Relaxed)).unwrap_or(usize::MAX));
    ticks.sort_unstable();
    let p95 = ticks
        .len()
        .saturating_mul(95)
        .div_ceil(100)
        .saturating_sub(1);
    let suma: i64 = ticks.iter().sum();
    let mundos = server.worlds.load();
    json!({
        "t": "medida",
        "tps": (tps * 100.0).round() / 100.0,
        "mspt": ms(suma / i64::try_from(ticks.len()).unwrap_or(1).max(1)),
        "mspt_p95": ms(ticks.get(p95).copied().unwrap_or(0)),
        "mspt_max": ms(ticks.last().copied().unwrap_or(0)),
        "jugadores": server.get_player_count(),
        "chunks": mundos.iter().map(|w| w.level.loaded_chunks.len()).sum::<usize>(),
        "entidades": mundos.iter().map(|w| w.entities.load().len()).sum::<usize>(),
    })
}

fn jugadores(server: &Server) -> Value {
    let mut lista: Vec<_> = server
        .get_all_players()
        .iter()
        .map(|p| {
            json!({
                "nombre": p.gameprofile.name,
                "uuid": p.gameprofile.id.to_string(),
                "ping": p.ping.load(Ordering::Relaxed),
                "mundo": p.world().dimension.minecraft_name,
                "modo": p.gamemode.load().to_str(),
                "bedrock": p.client.bedrock().is_some(),
            })
        })
        .collect();
    lista.sort_by(|a, b| a["nombre"].as_str().cmp(&b["nombre"].as_str()));
    Value::Array(lista)
}

fn sin_ping(lista: &Value) -> Value {
    let mut lista = lista.clone();
    for jugador in lista.as_array_mut().into_iter().flatten() {
        jugador["ping"] = Value::Null;
    }
    lista
}
