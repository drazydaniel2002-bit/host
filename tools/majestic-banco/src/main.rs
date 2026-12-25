//! Mide un motor ya compilado: lo abre en una carpeta nueva con la misma semilla, le conecta jugadores de mentira y
//! dice cuánto tarda en arrancar, cuánta memoria y procesador usa, cuánto terreno saca y cuánto dura cada tick.
//!
//! ```bash
//! cargo run --release -p majestic-banco -- --motor target/release/majestic-motor --escenas arranque,terreno,criaturas
//! ```
//!
//! Para comparar dos motores, hay que alternarlos varias veces en el mismo PC (`tools/majestic-banco/comparar.py`): entre una
//! pasada y otra hay un 5-10 % de ruido.
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "es un programa de consola"
)]

mod bedrock;
mod bot;

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener},
    path::PathBuf,
    process::{Child, ChildStdin, Command, ExitCode, Stdio},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

use clap::Parser;
use serde_json::{Map, Value, json};

#[derive(Parser)]
struct Opciones {
    /// El motor que se mide.
    #[arg(long, default_value = "target/release/pumpkin")]
    motor: PathBuf,
    /// En vez del motor, un servidor de Java: Paper, Purpur o el de Mojang.
    #[arg(long, value_name = "ARCHIVO.jar")]
    jar: Option<PathBuf>,
    #[arg(long, default_value = "java")]
    java: PathBuf,
    /// Los ajustes de Java, separados por espacios.
    #[arg(long, default_value = "-Xmx4G", allow_hyphen_values = true)]
    jvm: String,
    /// El puerto del servidor, para poner algo delante. Si no se dice, uno libre.
    #[arg(long)]
    puerto: Option<u16>,
    /// Los jugadores entran por aquí en vez de al servidor: lo que se le haya puesto delante, como Geyser.
    #[arg(long, value_name = "IP:PUERTO")]
    por: Option<SocketAddr>,
    /// No mide nada: mete a los jugadores en un servidor ya encendido que admita cuentas sin comprar, a pasear.
    #[arg(long, value_name = "IP:PUERTO")]
    visitar: Option<SocketAddr>,
    /// `arranque`, `terreno`, `explorar`, `juntos` o `criaturas`, separadas por comas.
    #[arg(long, default_value = "arranque,terreno,explorar,criaturas")]
    escenas: String,
    #[arg(long, default_value_t = 6)]
    jugadores: usize,
    /// Los jugadores entran por Bedrock. En `arranque`, solo enciende el puente: lo que cuesta tenerlo puesto.
    #[arg(long)]
    bedrock: bool,
    /// Los de Bedrock guardan el terreno en su aparato, como en Windows y consola.
    #[arg(long)]
    con_cache: bool,
    /// Segundos de cada escena.
    #[arg(long, default_value_t = 30)]
    segundos: u64,
    #[arg(long, default_value_t = 10)]
    vista: u8,
    /// La distancia de visión en `terreno`: el tamaño del trozo de mundo que se genera.
    #[arg(long, default_value_t = 20)]
    vista_terreno: u8,
    /// Bloques por segundo de cada jugador al explorar: 20 es volar en creativo, 33 élitros con cohetes.
    #[arg(long, default_value_t = 20.0)]
    velocidad: f64,
    #[arg(long, default_value_t = 600)]
    criaturas: usize,
    /// Variables para el motor: `NOMBRE=valor`, se puede repetir.
    #[arg(long)]
    entorno: Vec<String>,
    /// Enseña lo que dice el motor.
    #[arg(long)]
    ver: bool,
}

struct Motor {
    proceso: Child,
    entrada: ChildStdin,
    direccion: SocketAddr,
    direccion_bedrock: SocketAddr,
    ticks: Arc<Mutex<Ticks>>,
    errores: Arc<AtomicU64>,
    arranque: Duration,
    sistema: sysinfo::System,
    _carpeta: tempfile::TempDir,
}

fn configuracion(puerto: u16, bedrock: Option<u16>, vista: u8) -> String {
    let simulacion = vista.min(8);
    let (con_bedrock, puerto_bedrock) = (bedrock.is_some(), bedrock.unwrap_or(19132));
    format!(
        "seed = \"20261225\"\ndefault_gamemode = \"Creative\"\nallow_flight = true\nspawn_protection = 0\n\
         [networking.java]\naddress = \"127.0.0.1:{puerto}\"\nonline_mode = false\nencryption = false\n\
         view_distance = {vista}\nsimulation_distance = {simulacion}\n\
         [networking.java.packet_limiter]\nenabled = false\n\
         [networking.bedrock]\nenabled = {con_bedrock}\nonline_mode = false\nview_distance = {vista}\n\
         simulation_distance = {simulacion}\n\
         [networking.bedrock.authentication]\nenabled = false\n\
         [networking.bedrock.nethernet]\naddress = \"127.0.0.1:{puerto_bedrock}\"\n\
         [networking.bedrock.packet_limiter]\nenabled = false\n\
         [logging]\ncolor = false\nbanner = false\nfile = \"\"\n\
         [telemetry]\nenabled = false\n[update_checker]\nenabled = false\n"
    )
}

fn puerto_libre() -> Result<u16, String> {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|e| e.local_addr())
        .map(|e| e.port())
        .map_err(|e| e.to_string())
}

/// Lo mismo que `configuracion`, para un servidor de Java.
fn propiedades(puerto: u16, vista: u8) -> String {
    let simulacion = vista.min(8);
    format!(
        "level-seed=20261225\ngamemode=creative\nallow-flight=true\nspawn-protection=0\nserver-ip=127.0.0.1\n\
         server-port={puerto}\nonline-mode=false\nview-distance={vista}\nsimulation-distance={simulacion}\n\
         difficulty=normal\nwhite-list=false\nenforce-secure-profile=false\nsync-chunk-writes=false\n"
    )
}

/// Lo que dice `tick query` de los últimos 100 ticks: lo contesta igual que el servidor de Mojang.
#[derive(Default)]
struct Ticks {
    media: Vec<f64>,
    p95: Vec<f64>,
    p99: Vec<f64>,
}

impl Ticks {
    fn apuntar(&mut self, linea: &str) {
        self.media.extend(leer_ms(linea, "Average time per tick: "));
        self.p95.extend(leer_ms(linea, "P95: "));
        self.p99.extend(leer_ms(linea, "P99: "));
    }
}

/// Con `que = "P95: "`, `P50: 1.02ms P95: 1.23ms` → 1.23
fn leer_ms(linea: &str, que: &str) -> Option<f64> {
    let (_, resto) = linea.split_once(que)?;
    resto.split_once("ms")?.0.trim().parse().ok()
}

impl Motor {
    fn abrir(o: &Opciones, vista: u8) -> Result<Self, String> {
        let carpeta = tempfile::tempdir().map_err(|e| e.to_string())?;
        let puerto = o.puerto.map_or_else(puerto_libre, Ok)?;
        let puerto_bedrock = puerto_libre()?;
        let mut orden = if let Some(jar) = &o.jar {
            let jar = jar.canonicalize().map_err(|e| e.to_string())?;
            for (archivo, texto) in [
                ("server.properties", propiedades(puerto, vista)),
                ("eula.txt", "eula=true\n".into()),
            ] {
                fs::write(carpeta.path().join(archivo), texto).map_err(|e| e.to_string())?;
            }
            let mut orden = Command::new(&o.java);
            // Lo que baja y prepara la primera vez se queda junto al `.jar`: solo tarda en la primera pasada.
            orden
                .args(o.jvm.split_whitespace())
                .arg(format!(
                    "-DbundlerRepoDir={}",
                    jar.with_extension("").display()
                ))
                .arg("-jar")
                .arg(jar)
                .arg("--nogui");
            orden
        } else {
            // El segundo es como se llamaba antes: así se puede comparar con los motores de entonces.
            for archivo in ["core.toml", "pumpkin.toml"] {
                fs::write(
                    carpeta.path().join(archivo),
                    configuracion(puerto, o.bedrock.then_some(puerto_bedrock), vista),
                )
                .map_err(|e| e.to_string())?;
            }
            Command::new(o.motor.canonicalize().map_err(|e| e.to_string())?)
        };
        orden
            .current_dir(carpeta.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        for variable in &o.entorno {
            let (nombre, valor) = variable
                .split_once('=')
                .ok_or_else(|| format!("«{variable}» no es NOMBRE=valor"))?;
            orden.env(nombre, valor);
        }
        let desde = Instant::now();
        let mut proceso = orden.spawn().map_err(|e| e.to_string())?;
        let entrada = proceso.stdin.take().ok_or("sin entrada")?;
        let salida = proceso.stdout.take().ok_or("sin salida")?;
        let ticks = Arc::new(Mutex::new(Ticks::default()));
        let errores = Arc::new(AtomicU64::new(0));
        let (listo, espera) = std::sync::mpsc::channel();
        let (sus_ticks, sus_errores, ver) = (ticks.clone(), errores.clone(), o.ver);
        std::thread::spawn(move || {
            for linea in BufReader::new(salida).lines() {
                let Ok(linea) = linea else { break };
                if ver {
                    eprintln!("  | {linea}");
                }
                if linea.contains("Started server") || linea.contains("Done (") {
                    let _ = listo.send(desde.elapsed());
                }
                if linea.contains("ERROR") || linea.contains("panicked") {
                    sus_errores.fetch_add(1, Relaxed);
                    eprintln!("  ! {linea}");
                }
                sus_ticks
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .apuntar(&linea);
            }
        });
        let arranque = espera
            .recv_timeout(Duration::from_secs(240))
            .map_err(|_| "el motor no arranca".to_string())?;
        Ok(Self {
            proceso,
            entrada,
            direccion: SocketAddr::from(([127, 0, 0, 1], puerto)),
            direccion_bedrock: SocketAddr::from(([127, 0, 0, 1], puerto_bedrock)),
            ticks,
            errores,
            arranque,
            sistema: sysinfo::System::new().map_err(|e| e.to_string())?,
            _carpeta: carpeta,
        })
    }

    /// Por dónde entran los jugadores.
    fn puerta(&self, o: &Opciones) -> SocketAddr {
        o.por.unwrap_or(if o.bedrock {
            self.direccion_bedrock
        } else {
            self.direccion
        })
    }

    fn mandar(&mut self, comando: &str) {
        let _ = writeln!(self.entrada, "{comando}");
        let _ = self.entrada.flush();
    }

    /// Memoria en MB y procesador gastado en segundos.
    fn gasto(&mut self) -> (f64, f64) {
        let pid = sysinfo::Pid::from_u32(self.proceso.id());
        self.sistema.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&[pid]),
            true,
            sysinfo::ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory(),
        );
        self.sistema.process(pid).map_or((0.0, 0.0), |p| {
            (
                p.memory() as f64 / f64::from(1 << 20),
                p.accumulated_cpu_time() as f64 / 1000.0,
            )
        })
    }

    /// Deja pasar `segundos` preguntando cómo va; devuelve lo gastado y los ms por tick.
    async fn medir(&mut self, segundos: u64) -> Map<String, Value> {
        let hasta = Instant::now() + Duration::from_secs(segundos);
        // La media del motor es de los últimos 5 s: la primera pregunta útil es a los 5.
        *self.ticks.lock().unwrap_or_else(PoisonError::into_inner) = Ticks::default();
        let (_, cpu_antes) = self.gasto();
        let desde = Instant::now();
        let mut memoria = 0.0f64;
        while Instant::now() < hasta {
            tokio::time::sleep(Duration::from_secs(5).min(hasta - Instant::now())).await;
            self.mandar("tick query");
            memoria = memoria.max(self.gasto().0);
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        let (_, cpu) = self.gasto();
        let tiempo = desde.elapsed().as_secs_f64();
        let mut datos = Map::new();
        let ticks = self.ticks.lock().unwrap_or_else(PoisonError::into_inner);
        let media = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        datos.insert("mspt_media".into(), redondo(media(&ticks.media)));
        datos.insert("mspt_p95".into(), redondo(media(&ticks.p95)));
        let peor = ticks.p99.iter().copied().fold(0.0, f64::max);
        datos.insert("mspt_p99_peor".into(), redondo(peor));
        drop(ticks);
        datos.insert("nucleos_usados".into(), redondo((cpu - cpu_antes) / tiempo));
        datos.insert("cpu_s".into(), redondo(cpu - cpu_antes));
        datos.insert("memoria_mb".into(), redondo(memoria));
        datos
    }

    /// Espera a que lleguen todos los chunks que se ven sin moverse: es siempre el mismo trabajo, y lo que cambia es
    /// cuánto tarda y cuánto procesador cuesta.
    async fn llenar(&mut self, cuentas: &bot::Cuentas) -> Result<Map<String, Value>, String> {
        const SILENCIO: Duration = Duration::from_secs(2);
        let (_, cpu_antes) = self.gasto();
        let desde = Instant::now();
        let (mut chunks, mut llego, mut cpu, mut memoria) = (0, desde, cpu_antes, 0.0f64);
        while chunks == 0 || llego.elapsed() < SILENCIO {
            if desde.elapsed() > Duration::from_secs(180) {
                return Err(format!("no acaba: {chunks} chunks en 3 minutos"));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            let ahora = cuentas.chunks.load(Relaxed);
            if ahora != chunks {
                let gasto = self.gasto();
                (chunks, llego, cpu) = (ahora, Instant::now(), gasto.1);
                memoria = memoria.max(gasto.0);
            }
        }
        let tiempo = (llego - desde).as_secs_f64();
        let mut datos = Map::new();
        datos.insert("chunks".into(), json!(chunks));
        datos.insert("segundos".into(), redondo(tiempo));
        datos.insert("chunks_por_segundo".into(), redondo(chunks as f64 / tiempo));
        datos.insert("cpu_s".into(), redondo(cpu - cpu_antes));
        datos.insert("memoria_mb".into(), redondo(memoria));
        Ok(datos)
    }

    fn cerrar(mut self) -> Result<f64, String> {
        let desde = Instant::now();
        self.mandar("stop");
        while desde.elapsed() < Duration::from_secs(90) {
            if let Ok(Some(estado)) = self.proceso.try_wait() {
                return if estado.success() {
                    Ok(desde.elapsed().as_secs_f64())
                } else {
                    Err(format!("el motor terminó mal: {estado}"))
                };
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.proceso.kill();
        Err("el motor no se apaga".into())
    }
}

/// Si el banco falla a medias, el motor no se queda abierto.
impl Drop for Motor {
    fn drop(&mut self) {
        let _ = self.proceso.kill();
        let _ = self.proceso.wait();
    }
}

fn redondo(valor: f64) -> Value {
    json!((valor * 1000.0).round() / 1000.0)
}

/// Mete al jugador número `i` de `cuantos`, cada uno mirando a un lado, y lo pone a volar.
#[expect(clippy::too_many_arguments, reason = "son las opciones de la escena")]
async fn jugador(
    o: &Opciones,
    direccion: SocketAddr,
    i: usize,
    cuantos: usize,
    vista: u8,
    velocidad: f64,
    cuentas: &Arc<bot::Cuentas>,
    vivo: &Arc<AtomicBool>,
) -> Result<tokio::task::JoinHandle<()>, String> {
    let (nombre, rumbo) = (format!("Bot{i}"), i as f64 / cuantos as f64);
    let (cuentas, vivo) = (cuentas.clone(), vivo.clone());
    Ok(if o.bedrock {
        bedrock::Bedrock::entrar(direccion, &nombre, vista, o.con_cache)
            .await?
            .jugar(rumbo, velocidad, cuentas, vivo)
    } else {
        bot::Bot::entrar(direccion, &nombre, vista)
            .await?
            .jugar(rumbo, velocidad, cuentas, vivo)
    })
}

async fn escena(o: &Opciones, nombre: &str) -> Result<Map<String, Value>, String> {
    let vista = if nombre == "terreno" {
        o.vista_terreno
    } else {
        o.vista
    };
    let mut motor = Motor::abrir(o, vista)?;
    let arranque = motor.arranque.as_secs_f64();
    let cuentas = Arc::new(bot::Cuentas::default());
    let vivo = Arc::new(AtomicBool::new(true));
    let mut datos = match nombre {
        "arranque" => {
            tokio::time::sleep(Duration::from_secs(5)).await;
            motor.medir(10).await
        }
        "terreno" => {
            let bot = jugador(o, motor.puerta(o), 0, 1, vista, 0.0, &cuentas, &vivo).await?;
            let mut datos = motor.llenar(&cuentas).await?;
            datos.insert("bots_caidos".into(), json!(cuentas.caidos.load(Relaxed)));
            vivo.store(false, Relaxed);
            let _ = bot.await;
            datos
        }
        "explorar" | "juntos" | "criaturas" => {
            let explora = nombre != "criaturas";
            // Juntos van todos hacia el mismo lado: el terreno se genera una vez y se manda a cada uno.
            let vuelta = if nombre == "juntos" {
                usize::MAX
            } else {
                o.jugadores
            };
            let mut bots = Vec::new();
            for i in 0..o.jugadores {
                let velocidad = if explora { o.velocidad } else { 0.0 };
                bots.push(
                    jugador(
                        o,
                        motor.puerta(o),
                        i,
                        vuelta,
                        o.vista,
                        velocidad,
                        &cuentas,
                        &vivo,
                    )
                    .await?,
                );
            }
            if !explora {
                // Que carguen lo de alrededor antes de medir.
                tokio::time::sleep(Duration::from_secs(8)).await;
            }
            if nombre == "criaturas" {
                for i in 0..o.criaturas {
                    let especie = ["cow", "zombie", "villager", "chicken"][i % 4];
                    let (x, z) = ((i % 40) * 3, (i / 40) * 3);
                    motor.mandar(&format!("summon minecraft:{especie} {x} 120 {z}"));
                }
                tokio::time::sleep(Duration::from_secs(8)).await;
            }
            let antes = cuentas.chunks.load(Relaxed);
            let mut datos = motor.medir(o.segundos).await;
            let chunks = cuentas.chunks.load(Relaxed) - antes;
            if explora {
                datos.insert("chunks".into(), json!(chunks));
                let cpu = datos.get("cpu_s").and_then(Value::as_f64).unwrap_or(0.0);
                datos.insert(
                    "cpu_ms_por_chunk".into(),
                    redondo(cpu * 1000.0 / chunks.max(1) as f64),
                );
            }
            datos.insert("bots_caidos".into(), json!(cuentas.caidos.load(Relaxed)));
            vivo.store(false, Relaxed);
            for bot in bots {
                let _ = bot.await;
            }
            datos
        }
        otra => return Err(format!("no hay ninguna escena «{otra}»")),
    };
    datos.insert("arranque_s".into(), redondo(arranque));
    datos.insert("errores".into(), json!(motor.errores.load(Relaxed)));
    datos.insert("apagado_s".into(), redondo(motor.cerrar()?));
    Ok(datos)
}

async fn visitar(o: &Opciones, direccion: SocketAddr) -> Result<(), String> {
    let cuentas = Arc::new(bot::Cuentas::default());
    let vivo = Arc::new(AtomicBool::new(true));
    let mut bots = Vec::new();
    for i in 0..o.jugadores {
        let bot = jugador(
            o,
            direccion,
            i,
            o.jugadores,
            o.vista,
            o.velocidad,
            &cuentas,
            &vivo,
        );
        bots.push(bot.await?);
    }
    tokio::time::sleep(Duration::from_secs(o.segundos)).await;
    vivo.store(false, Relaxed);
    for bot in bots {
        let _ = bot.await;
    }
    println!(
        "{}",
        json!({ "chunks": cuentas.chunks.load(Relaxed), "bots_caidos": cuentas.caidos.load(Relaxed) })
    );
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    let o = Opciones::parse();
    if let Some(direccion) = o.visitar {
        return match visitar(&o, direccion).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    let mut todo = Map::new();
    for nombre in o.escenas.split(',').map(str::trim) {
        match escena(&o, nombre).await {
            Ok(datos) => {
                eprintln!("{nombre}: {}", Value::Object(datos.clone()));
                todo.insert(nombre.into(), Value::Object(datos));
            }
            Err(e) => {
                eprintln!("{nombre}: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    println!("{}", Value::Object(todo));
    ExitCode::SUCCESS
}
