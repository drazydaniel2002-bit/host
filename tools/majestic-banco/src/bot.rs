//! Un jugador de mentira: entra, contesta a lo que el servidor exige y vuela en línea recta.
use std::{
    net::SocketAddr,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

use bytes::Bytes;
use pumpkin_data::packet::{CURRENT_MC_VERSION, clientbound};
use pumpkin_protocol::{
    ClientPacket, ConnectionState, RawPacket, ServerPacket,
    codec::var_int::VarInt,
    java::{
        client::{
            config::{CFinishConfig, CKnownPacks},
            login::{CLoginSuccess, CSetCompression},
            play::{CKeepAlive, CLogin, CPlayerPosition},
        },
        packet_decoder::TCPNetworkDecoder,
        packet_encoder::TCPNetworkEncoder,
        server::{
            config::{SAcknowledgeFinishConfig, SClientInformationConfig, SKnownPacks},
            handshake::SHandShake,
            login::{SLoginAcknowledged, SLoginStart},
            play::{
                SChunkBatch, SClientTickEnd, SConfirmTeleport, SKeepAlive, SPlayerLoaded,
                SPlayerPosition,
            },
        },
    },
    packet::MultiVersionJavaPacket,
    ser::NetworkWriteExt,
};
use pumpkin_util::math::vector3::Vector3;
use tokio::{
    io::{BufReader, BufWriter},
    net::{
        TcpStream,
        tcp::{OwnedReadHalf, OwnedWriteHalf},
    },
    task::JoinHandle,
    time::timeout,
};
use uuid::Uuid;

/// Lo que cuentan entre todos.
#[derive(Default)]
pub struct Cuentas {
    pub chunks: AtomicU64,
    pub caidos: AtomicU64,
}

type Entrada = TCPNetworkDecoder<BufReader<OwnedReadHalf>>;
type Salida = TCPNetworkEncoder<BufWriter<OwnedWriteHalf>>;

pub struct Bot {
    nombre: String,
    entrada: Entrada,
    salida: Salida,
    sitio: Vector3<f64>,
    /// Los que llegaron mientras entraba.
    chunks: u64,
    /// El número del último paquete recibido, para contar por dónde iba si se cae.
    ultimo: i32,
}

/// La respuesta a cada tanda de chunks: que mande todos los que pueda.
const RECIBIDA: SChunkBatch = SChunkBatch {
    chunks_per_tick: 64.0,
};

/// A la que se vuela.
const ALTURA: f64 = 200.0;

async fn mandar<P: ClientPacket + MultiVersionJavaPacket>(
    salida: &mut Salida,
    paquete: &P,
) -> Result<(), String> {
    mandar_con(salida, paquete, &[]).await
}

/// `mandar` con algo más al final: lo que el juego manda y el motor no mira, pero Paper sí.
async fn mandar_con<P: ClientPacket + MultiVersionJavaPacket>(
    salida: &mut Salida,
    paquete: &P,
    cola: &[u8],
) -> Result<(), String> {
    let mut datos = Vec::new();
    datos
        .write_var_int(&VarInt(P::to_id(CURRENT_MC_VERSION)))
        .map_err(|e| format!("{e:?}"))?;
    paquete
        .write_packet_data(&mut datos, &CURRENT_MC_VERSION)
        .map_err(|e| format!("{e:?}"))?;
    datos.extend_from_slice(cola);
    salida
        .write_packet(Bytes::from(datos))
        .await
        .map_err(|e| e.to_string())?;
    salida.flush().await.map_err(|e| e.to_string())
}

fn sitio(paquete: &RawPacket) -> Result<CPlayerPosition, String> {
    CPlayerPosition::read(&mut &paquete.payload[..], &CURRENT_MC_VERSION)
        .map_err(|e| format!("{e:?}"))
}

const fn confirmar(p: &CPlayerPosition) -> SConfirmTeleport {
    SConfirmTeleport {
        teleport_id: p.teleport_id,
        position: p.position,
        yaw: p.yaw,
        pitch: p.pitch,
    }
}

impl Bot {
    async fn leer(&mut self) -> Result<RawPacket, String> {
        let (nombre, ultimo) = (&self.nombre, self.ultimo);
        let paquete = timeout(Duration::from_secs(60), self.entrada.get_raw_packet())
            .await
            .map_err(|_| format!("{nombre}: el servidor calla tras el paquete {ultimo}"))?
            .map_err(|e| format!("{nombre}: {e} tras el paquete {ultimo}"))?;
        self.ultimo = paquete.id;
        if std::env::var_os("BANCO_VER").is_some() && paquete.payload.len() < 700 {
            eprintln!(
                "  {nombre} {} {}",
                paquete.id,
                String::from_utf8_lossy(&paquete.payload)
            );
        }
        Ok(paquete)
    }

    pub async fn entrar(direccion: SocketAddr, nombre: &str, vista: u8) -> Result<Self, String> {
        let conexion = TcpStream::connect(direccion)
            .await
            .map_err(|e| e.to_string())?;
        conexion.set_nodelay(true).map_err(|e| e.to_string())?;
        let (leer, escribir) = conexion.into_split();
        let mut bot = Self {
            nombre: nombre.into(),
            entrada: TCPNetworkDecoder::new(BufReader::new(leer)),
            salida: TCPNetworkEncoder::new(BufWriter::new(escribir)),
            sitio: Vector3::new(0.0, 0.0, 0.0),
            chunks: 0,
            ultimo: -1,
        };
        let saludo = SHandShake {
            protocol_version: VarInt(CURRENT_MC_VERSION.protocol_version()),
            server_address: "127.0.0.1".into(),
            server_port: direccion.port(),
            next_state: ConnectionState::Login,
        };
        mandar(&mut bot.salida, &saludo).await?;
        let inicio = SLoginStart {
            name: nombre.into(),
            uuid: Uuid::new_v4(),
        };
        mandar(&mut bot.salida, &inicio).await?;
        let mut umbral = None;
        loop {
            let paquete = bot.leer().await?;
            if paquete.id == CSetCompression::to_id(CURRENT_MC_VERSION) {
                let leido = CSetCompression::read(&mut &paquete.payload[..], &CURRENT_MC_VERSION)
                    .map_err(|e| format!("{e:?}"))?;
                umbral = Some(leido.threshold.0.max(0) as usize);
            } else if paquete.id == CLoginSuccess::to_id(CURRENT_MC_VERSION) {
                break;
            }
        }
        mandar(&mut bot.salida, &SLoginAcknowledged).await?;
        // Desde 26.4 se anuncia antes y se empieza a comprimir tras este último paquete.
        if let Some(umbral) = umbral {
            bot.entrada.set_compression(umbral);
            bot.salida.set_compression((umbral, 1));
        }
        let datos = SClientInformationConfig {
            locale: "es_es",
            view_distance: vista as i8,
            chat_mode: VarInt(0),
            chat_colors: true,
            skin_parts: 0x7F,
            main_hand: VarInt(1),
            text_filtering: false,
            server_listing: true,
        };
        // Las partículas: todas.
        mandar_con(&mut bot.salida, &datos, &[0]).await?;
        loop {
            let id = bot.leer().await?.id;
            if id == CKnownPacks::to_id(CURRENT_MC_VERSION) {
                let paquetes = SKnownPacks {
                    known_packs: Vec::new(),
                };
                mandar(&mut bot.salida, &paquetes).await?;
            } else if id == CFinishConfig::to_id(CURRENT_MC_VERSION) {
                mandar(&mut bot.salida, &SAcknowledgeFinishConfig).await?;
                break;
            }
        }
        let (mut dentro, mut puesto) = (false, false);
        let chunk = clientbound::play::LEVEL_CHUNK_WITH_LIGHT.to_id(CURRENT_MC_VERSION);
        let fin_tanda = clientbound::play::CHUNK_BATCH_FINISHED.to_id(CURRENT_MC_VERSION);
        while !(dentro && puesto) {
            let paquete = bot.leer().await?;
            // La primera tanda puede llegar antes que la posición. Si no se contesta, el servidor no manda más.
            if paquete.id == chunk {
                bot.chunks += 1;
            } else if paquete.id == fin_tanda {
                mandar(&mut bot.salida, &RECIBIDA).await?;
            } else if paquete.id == CLogin::to_id(CURRENT_MC_VERSION) {
                dentro = true;
            } else if paquete.id == CPlayerPosition::to_id(CURRENT_MC_VERSION) {
                let p = sitio(&paquete)?;
                bot.sitio = p.position;
                mandar(&mut bot.salida, &confirmar(&p)).await?;
                mandar(&mut bot.salida, &SPlayerLoaded).await?;
                puesto = true;
            }
        }
        Ok(bot)
    }

    /// Vuela hacia `rumbo` (de 0 a 1, una vuelta) hasta que `vivo` sea falso.
    pub fn jugar(
        self,
        rumbo: f64,
        velocidad: f64,
        cuentas: Arc<Cuentas>,
        vivo: Arc<AtomicBool>,
    ) -> JoinHandle<()> {
        tokio::spawn(async move {
            let nombre = self.nombre.clone();
            if let Err(e) = self.vivir(rumbo, velocidad, &cuentas, &vivo).await
                && vivo.load(Relaxed)
            {
                eprintln!("  ! {nombre} se cayó: {e}");
                cuentas.caidos.fetch_add(1, Relaxed);
            }
        })
    }

    async fn vivir(
        self,
        rumbo: f64,
        velocidad: f64,
        cuentas: &Cuentas,
        vivo: &AtomicBool,
    ) -> Result<(), String> {
        let Self {
            mut entrada,
            salida,
            sitio: inicio,
            chunks,
            ..
        } = self;
        cuentas.chunks.fetch_add(chunks, Relaxed);
        let (salida, aqui) = (tokio::sync::Mutex::new(salida), Mutex::new(inicio));
        let (adios, chunk, fin_tanda, latido, mueve) = (
            clientbound::play::DISCONNECT.to_id(CURRENT_MC_VERSION),
            clientbound::play::LEVEL_CHUNK_WITH_LIGHT.to_id(CURRENT_MC_VERSION),
            clientbound::play::CHUNK_BATCH_FINISHED.to_id(CURRENT_MC_VERSION),
            CKeepAlive::to_id(CURRENT_MC_VERSION),
            CPlayerPosition::to_id(CURRENT_MC_VERSION),
        );
        let contestar = async {
            loop {
                let paquete = entrada.get_raw_packet().await.map_err(|e| e.to_string())?;
                if paquete.id == adios {
                    return Err(format!(
                        "lo han echado: {}",
                        String::from_utf8_lossy(&paquete.payload)
                    ));
                } else if paquete.id == chunk {
                    cuentas.chunks.fetch_add(1, Relaxed);
                } else if paquete.id == fin_tanda {
                    mandar(&mut *salida.lock().await, &RECIBIDA).await?;
                } else if paquete.id == latido {
                    let id = paquete.payload.first_chunk::<8>().ok_or("latido corto")?;
                    let vuelta = SKeepAlive {
                        keep_alive_id: i64::from_be_bytes(*id),
                    };
                    mandar(&mut *salida.lock().await, &vuelta).await?;
                } else if paquete.id == mueve {
                    let p = sitio(&paquete)?;
                    *aqui.lock().unwrap_or_else(PoisonError::into_inner) = p.position;
                    mandar(&mut *salida.lock().await, &confirmar(&p)).await?;
                }
            }
        };
        let volar = async {
            let (dz, dx) = (rumbo * std::f64::consts::TAU).sin_cos();
            // Se avanza lo que toca por el tiempo que ha pasado, no por paso: en Windows el reloj de 50 ms va a 47 o
            // a 62 según quién más haya pedido precisión, y a más velocidad, otro trabajo para el servidor.
            let mut antes = tokio::time::Instant::now();
            let mut reloj = tokio::time::interval(Duration::from_millis(50));
            reloj.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            while vivo.load(Relaxed) {
                let ahora = reloj.tick().await;
                let paso = velocidad * ahora.duration_since(antes).as_secs_f64();
                antes = ahora;
                let position = {
                    let mut aqui = aqui.lock().unwrap_or_else(PoisonError::into_inner);
                    // Por encima de cualquier montaña, sin dar saltos que un servidor tome por trampa.
                    aqui.y += (ALTURA - aqui.y).clamp(0.0, 5.0);
                    aqui.x += dx * paso;
                    aqui.z += dz * paso;
                    *aqui
                };
                let paquete = SPlayerPosition {
                    position,
                    collision: 0,
                };
                let mut salida = salida.lock().await;
                mandar(&mut salida, &paquete).await?;
                // Paper echa a quien se mueve dos veces sin decir que se ha acabado su tick.
                mandar(&mut salida, &SClientTickEnd).await?;
            }
            Ok(())
        };
        tokio::select! {
            fin = contestar => fin,
            fin = volar => fin,
        }
    }
}
