//! Un jugador de Bedrock de mentira. Hace lo mismo que un móvil o una consola: pide sitio por HTTP, abre la conexión
//! `WebRTC`, entra con una cuenta sin comprobar y vuela en línea recta contando el terreno que le llega.
use std::{
    fmt::Display,
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};

use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use bytes::{BufMut, BytesMut};
use pumpkin_auth::p384::{
    PublicKey,
    ecdsa::{Signature, SigningKey, signature::Signer},
    pkcs8::EncodePublicKey,
};
use pumpkin_protocol::{
    RawPacket,
    bedrock::{
        SubClient,
        packet_decoder::BedrockBatchDecoder,
        packet_encoder::BedrockBatchEncoder,
        server::player_auth_input::InputData::{HandledTeleport, StartFlying},
    },
    codec::{var_int::VarInt, var_long::VarLong, var_uint::VarUInt, var_ulong::VarULong},
    serial::{PacketRead, PacketWrite},
};
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::CURRENT_BEDROCK_MC_PROTOCOL;
use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::Notify,
    task::JoinHandle,
    time::timeout,
};
use uuid::Uuid;
use webrtc::{
    data_channel::{DataChannel, DataChannelEvent, RTCDataChannelInit},
    peer_connection::{
        PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler, RTCIceGatheringState,
        RTCSessionDescription,
    },
};

use crate::bot::Cuentas;

/// La marca que lleva cada tanda en el protocolo y que por `WebRTC` no viaja.
const TANDA: u8 = 0xfe;
/// Lo más que cabe en un mensaje: lo que pasa de aquí va en trozos numerados hacia atrás.
const TROZO: usize = 10_000;
/// De los pies a los ojos: Bedrock manda dónde están los ojos.
const OJOS: f32 = 1.62;

mod paquete {
    pub const ENTRAR: u16 = 1;
    pub const ESTADO: i32 = 2;
    pub const FUERA: i32 = 5;
    pub const RECURSOS: i32 = 6;
    pub const PILA_DE_RECURSOS: i32 = 7;
    pub const RESPUESTA_RECURSOS: u16 = 8;
    pub const EMPIEZA: i32 = 11;
    pub const MUEVE: i32 = 19;
    pub const CHUNK: i32 = 58;
    pub const RADIO: u16 = 69;
    pub const LISTO: u16 = 113;
    pub const CACHE: u16 = 129;
    pub const TROZOS_QUE_FALTAN: u16 = 135;
    pub const PASO: u16 = 144;
    pub const AJUSTES_DE_RED: i32 = 143;
    pub const PIDE_AJUSTES: u16 = 193;
}

fn texto(error: impl Display) -> String {
    error.to_string()
}

struct Manejador(Notify);

#[async_trait::async_trait]
impl PeerConnectionEventHandler for Manejador {
    async fn on_ice_gathering_state_change(&self, estado: RTCIceGatheringState) {
        if estado == RTCIceGatheringState::Complete {
            self.0.notify_one();
        }
    }
}

/// Lo que se manda y por dónde.
struct Salida {
    canal: Arc<dyn DataChannel>,
    codificador: BedrockBatchEncoder,
}

impl Salida {
    async fn mandar(&self, id: u16, datos: &[u8]) -> Result<(), String> {
        let mut tanda = Vec::new();
        self.codificador
            .write_game_packet(id, SubClient::Main, SubClient::Main, datos, &mut tanda)
            .map_err(texto)?;
        let tanda = &tanda[1..];
        let trozos = tanda.len().div_ceil(TROZO).max(1);
        for (i, trozo) in tanda.chunks(TROZO).enumerate() {
            let mut mensaje = BytesMut::with_capacity(trozo.len() + 1);
            mensaje.put_u8((trozos - i - 1) as u8);
            mensaje.extend_from_slice(trozo);
            self.canal.send(mensaje).await.map_err(texto)?;
        }
        Ok(())
    }
}

struct Entrada {
    canal: Arc<dyn DataChannel>,
    descodificador: BedrockBatchDecoder,
    /// Los trozos que van llegando de una tanda.
    a_medias: Vec<u8>,
    paquetes: std::collections::VecDeque<RawPacket>,
}

impl Entrada {
    /// El siguiente paquete, o `None` si se cierra la conexión.
    async fn leer(&mut self) -> Result<Option<RawPacket>, String> {
        loop {
            if let Some(paquete) = self.paquetes.pop_front() {
                return Ok(Some(paquete));
            }
            let mensaje = match self.canal.poll().await {
                Some(DataChannelEvent::OnMessage(mensaje)) => mensaje.data,
                Some(DataChannelEvent::OnClose | DataChannelEvent::OnError) | None => {
                    return Ok(None);
                }
                Some(_) => continue,
            };
            let (&faltan, datos) = mensaje.split_first().ok_or("mensaje vacío")?;
            if self.a_medias.is_empty() {
                self.a_medias.push(TANDA);
            }
            self.a_medias.extend_from_slice(datos);
            if faltan > 0 {
                continue;
            }
            let tanda = self
                .descodificador
                .get_packet_payload(std::mem::take(&mut self.a_medias))
                .await
                .map_err(texto)?;
            let mut cursor = std::io::Cursor::new(tanda);
            while (cursor.position() as usize) < cursor.get_ref().len() {
                let paquete = self
                    .descodificador
                    .get_game_packet(&mut cursor)
                    .map_err(texto)?;
                self.paquetes.push_back(paquete);
            }
        }
    }
}

pub struct Bedrock {
    nombre: String,
    conexion: Arc<dyn PeerConnection>,
    /// Vive tanto como el jugador: sin los dos canales abiertos el servidor no lo acepta.
    _suelto: Arc<dyn DataChannel>,
    entrada: Entrada,
    salida: Salida,
    /// Su número en el servidor.
    yo: u64,
    sitio: Vector3<f32>,
    chunks: u64,
    con_cache: bool,
}

/// `POST` a mano: es una sola pregunta y a este mismo PC.
async fn preguntar(direccion: SocketAddr, oferta: &str) -> Result<String, String> {
    let mut conexion = TcpStream::connect(direccion).await.map_err(texto)?;
    let pregunta = format!(
        "POST /v1/join/{} HTTP/1.1\r\nHost: {direccion}\r\nContent-Type: application/sdp\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{oferta}",
        Uuid::new_v4().as_u128() as u64,
        oferta.len()
    );
    conexion
        .write_all(pregunta.as_bytes())
        .await
        .map_err(texto)?;
    let mut respuesta = String::new();
    conexion
        .read_to_string(&mut respuesta)
        .await
        .map_err(texto)?;
    let (cabecera, cuerpo) = respuesta
        .split_once("\r\n\r\n")
        .ok_or("respuesta sin cuerpo")?;
    if cabecera.starts_with("HTTP/1.1 200") {
        Ok(cuerpo.into())
    } else {
        Err(format!("no deja entrar: {respuesta}"))
    }
}

/// La clave de un jugador sin cuenta: se avala a sí mismo.
struct Firma {
    clave: SigningKey,
    publica: String,
}

impl Firma {
    fn nueva(nombre: &str) -> Result<Self, String> {
        let mut semilla = [1; 48];
        for (hueco, letra) in semilla[1..].iter_mut().zip(nombre.bytes()) {
            *hueco = letra;
        }
        let clave = SigningKey::from_slice(&semilla).map_err(texto)?;
        let publica = PublicKey::from(clave.verifying_key())
            .to_public_key_der()
            .map_err(texto)?;
        Ok(Self {
            publica: STANDARD.encode(publica.as_bytes()),
            clave,
        })
    }

    fn firmar(&self, lo_que: &str) -> String {
        let firma: Signature = self.clave.sign(lo_que.as_bytes());
        URL_SAFE_NO_PAD.encode(firma.to_bytes())
    }

    fn token(&self, datos: &serde_json::Value) -> String {
        let cabecera = json!({"alg": "ES384", "x5u": self.publica}).to_string();
        let todo = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(cabecera),
            URL_SAFE_NO_PAD.encode(datos.to_string())
        );
        format!("{todo}.{}", self.firmar(&todo))
    }

    /// La oferta con quién la hace: Geyser no la mira si no la lleva, y el juego la lleva siempre.
    fn oferta(&self, sdp: &str) -> Result<String, String> {
        let huellas: Vec<_> = sdp
            .lines()
            .filter_map(|l| l.strip_prefix("a=fingerprint:")?.split_once(' '))
            .map(|(algoritmo, huella)| json!({"algorithm": algoritmo, "digest": huella}))
            .collect();
        let cabecera = URL_SAFE_NO_PAD.encode(r#"{"alg":"ES384"}"#);
        let huellas = URL_SAFE_NO_PAD.encode(json!({"fingerprint": huellas}).to_string());
        let firma = self.firmar(&format!("{cabecera}.{huellas}"));
        let ahora = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let token = self.token(&json!({"cpk": self.publica, "iat": ahora, "exp": ahora + 600}));
        let aval = json!({"fingerprints": format!("{cabecera}..{firma}"), "token": token});
        let quien = json!({
            "assertion": aval.to_string(),
            "idp": {"domain": "self", "protocol": "default"},
        });
        let (antes, despues) = sdp
            .split_once("m=application")
            .ok_or("la oferta no trae canal de datos")?;
        Ok(format!(
            "{antes}a=identity:{}\r\nm=application{despues}",
            STANDARD.encode(quien.to_string())
        ))
    }
}

/// Los datos de entrar, con una piel de 64×64 como la de casi todo el mundo.
fn entrar(firma: &Firma, nombre: &str, vista: u8) -> Result<Vec<u8>, String> {
    let piel = STANDARD.encode(vec![0x7f; 64 * 64 * 4]);
    let cuenta = json!({
        "AuthenticationType": 2,
        "Token": firma.token(&json!({
            "xname": nombre,
            "xid": nombre.bytes().fold(7u32, |n, l| n * 31 % 1_000_003 + u32::from(l)).to_string(),
            "leguuid": Uuid::new_v4().to_string(),
            "cpk": firma.publica,
        })),
        "Certificate": "",
    })
    .to_string();
    let cliente = firma.token(&json!({
        "ClientRandomId": 1,
        "DeviceOS": 7,
        "DeviceId": Uuid::new_v4().to_string(),
        "DeviceModel": "Banco",
        "GameVersion": pumpkin_world::CURRENT_BEDROCK_MC_VERSION.to_string(),
        "LanguageCode": "es_ES",
        "CurrentInputMode": 1,
        "DefaultInputMode": 1,
        "UIProfile": 0,
        "ServerAddress": "127.0.0.1:19132",
        "MaxViewDistance": vista,
        "ThirdPartyName": nombre,
        "SkinId": "banco",
        "SkinData": piel,
        "SkinImageHeight": 64,
        "SkinImageWidth": 64,
        "ArmSize": "wide",
        "SkinGeometryData": STANDARD.encode("{}"),
        "SkinResourcePatch": "eyJnZW9tZXRyeSI6eyJkZWZhdWx0IjoiZ2VvbWV0cnkuaHVtYW5vaWQuY3VzdG9tIn19",
    }));
    let mut datos = Vec::new();
    let largo = 4 + cuenta.len() + 4 + cliente.len();
    escribir(
        &mut datos,
        &(CURRENT_BEDROCK_MC_PROTOCOL as i32).to_be_bytes(),
    );
    poner(&mut datos, &VarUInt(largo as u32))?;
    escribir(&mut datos, &(cuenta.len() as u32).to_le_bytes());
    escribir(&mut datos, cuenta.as_bytes());
    escribir(&mut datos, &(cliente.len() as u32).to_le_bytes());
    escribir(&mut datos, cliente.as_bytes());
    Ok(datos)
}

fn escribir(datos: &mut Vec<u8>, mas: &[u8]) {
    datos.extend_from_slice(mas);
}

fn poner<T: PacketWrite>(datos: &mut Vec<u8>, valor: &T) -> Result<(), String> {
    valor.write(datos).map_err(texto)
}

/// «Tengo todos los paquetes de recursos» (3) o «ya está» (4).
fn recursos(respuesta: u32) -> Result<Vec<u8>, String> {
    let mut datos = Vec::new();
    poner(&mut datos, &VarUInt(respuesta - 1))?;
    poner(&mut datos, &VarUInt(0))?;
    Ok(datos)
}

/// Un paso: 20 por segundo, como el juego.
fn paso(
    sitio: Vector3<f32>,
    avance: Vector3<f32>,
    tick: u64,
    marcas: &[i32],
) -> Result<Vec<u8>, String> {
    let mut datos = Vec::with_capacity(160);
    for valor in [0.0, 0.0, sitio.x, sitio.y, sitio.z, 0.0, 1.0, 0.0f32] {
        poner(&mut datos, &valor)?;
    }
    poner(&mut datos, &VarUInt(marcas.len() as u32))?;
    for marca in marcas {
        poner(&mut datos, &VarInt(*marca))?;
    }
    // Ratón, pantalla, cruceta.
    poner(&mut datos, &VarUInt(1))?;
    poner(&mut datos, &VarUInt(0))?;
    poner(&mut datos, &VarInt(1))?;
    poner(&mut datos, &0.0f32)?;
    poner(&mut datos, &0.0f32)?;
    poner(&mut datos, &VarULong(tick))?;
    for valor in [avance.x, avance.y, avance.z] {
        poner(&mut datos, &valor)?;
    }
    // Ni objetos, ni bloques, ni montura.
    for _ in 0..5 {
        poner(&mut datos, &false)?;
    }
    for valor in [0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0f32] {
        poner(&mut datos, &valor)?;
    }
    Ok(datos)
}

/// `(quién, a dónde, cómo)` de un paquete que mueve a un jugador.
fn mueve(paquete: &RawPacket) -> Result<(u64, Vector3<f32>, u8), String> {
    let datos = &mut &paquete.payload[..];
    let quien = VarULong::read(datos).map_err(texto)?.0;
    let sitio = Vector3::<f32>::read(datos).map_err(texto)?;
    for _ in 0..3 {
        f32::read(datos).map_err(texto)?;
    }
    Ok((quien, sitio, u8::read(datos).map_err(texto)?))
}

/// Las huellas de los trozos de un chunk, si viene con caché.
fn huellas(paquete: &RawPacket) -> Result<Vec<u64>, String> {
    let datos = &mut &paquete.payload[..];
    for _ in 0..3 {
        VarInt::read(datos).map_err(texto)?;
    }
    VarUInt::read(datos).map_err(texto)?;
    bool::read(datos).map_err(texto)?;
    bool::read(datos).map_err(texto)?;
    let cuantas = VarUInt::read(datos).map_err(texto)?.0;
    (0..cuantas)
        .map(|_| u64::read(datos).map_err(texto))
        .collect()
}

impl Bedrock {
    async fn leer(&mut self) -> Result<RawPacket, String> {
        let paquete = timeout(Duration::from_secs(60), self.entrada.leer())
            .await
            .map_err(|_| format!("{}: el servidor calla", self.nombre))??
            .ok_or_else(|| format!("{}: se cerró la conexión", self.nombre))?;
        if paquete.id == paquete::FUERA {
            let motivo = String::from_utf8_lossy(&paquete.payload).into_owned();
            return Err(format!("{}: lo echan: {motivo:?}", self.nombre));
        }
        Ok(paquete)
    }

    async fn conectar(direccion: SocketAddr, nombre: &str, firma: &Firma) -> Result<Self, String> {
        // Para Windows un mensaje demasiado grande es un fallo del puerto entero. Que no cierre el de todos.
        let grande = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(texto)?;
        grande
            .send_to(&vec![0xff; 60_000], direccion)
            .map_err(texto)?;
        let manejador = Arc::new(Manejador(Notify::new()));
        let conexion: Arc<dyn PeerConnection> = Arc::new(
            Box::pin(
                PeerConnectionBuilder::new()
                    .with_udp_addrs(vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))])
                    .with_handler(manejador.clone())
                    .build(),
            )
            .await
            .map_err(texto)?,
        );
        let canal = conexion
            .create_data_channel("ReliableDataChannel", None)
            .await
            .map_err(texto)?;
        let suelto = RTCDataChannelInit {
            ordered: false,
            max_retransmits: Some(0),
            ..RTCDataChannelInit::default()
        };
        let suelto = conexion
            .create_data_channel("UnreliableDataChannel", Some(suelto))
            .await
            .map_err(texto)?;
        let oferta = conexion.create_offer(None).await.map_err(texto)?;
        conexion
            .set_local_description(oferta)
            .await
            .map_err(texto)?;
        let _ = timeout(Duration::from_secs(2), manejador.0.notified()).await;
        let oferta = conexion
            .local_description()
            .await
            .ok_or("WebRTC no da la oferta")?;
        let respuesta = preguntar(direccion, &firma.oferta(&oferta.sdp)?).await?;
        let respuesta = RTCSessionDescription::answer(respuesta).map_err(texto)?;
        conexion
            .set_remote_description(respuesta)
            .await
            .map_err(texto)?;
        timeout(Duration::from_secs(20), async {
            for canal in [&canal, &suelto] {
                loop {
                    match canal.poll().await {
                        Some(DataChannelEvent::OnOpen) => break,
                        Some(_) => {}
                        None => return Err(format!("{nombre}: el canal no se abre")),
                    }
                }
            }
            Ok(())
        })
        .await
        .map_err(|_| format!("{nombre}: WebRTC no conecta"))??;
        Ok(Self {
            nombre: nombre.into(),
            conexion,
            _suelto: suelto,
            entrada: Entrada {
                canal: canal.clone(),
                descodificador: BedrockBatchDecoder::new(),
                a_medias: Vec::new(),
                paquetes: std::collections::VecDeque::new(),
            },
            salida: Salida {
                canal,
                codificador: BedrockBatchEncoder::new(),
            },
            yo: 0,
            sitio: Vector3::new(0.0, 0.0, 0.0),
            chunks: 0,
            con_cache: false,
        })
    }

    pub async fn entrar(
        direccion: SocketAddr,
        nombre: &str,
        vista: u8,
        con_cache: bool,
    ) -> Result<Self, String> {
        let firma = Firma::nueva(nombre)?;
        let mut bot = Self::conectar(direccion, nombre, &firma).await?;
        bot.con_cache = con_cache;
        let version = (CURRENT_BEDROCK_MC_PROTOCOL as i32).to_be_bytes();
        bot.salida.mandar(paquete::PIDE_AJUSTES, &version).await?;
        let ajustes = bot.leer().await?;
        if ajustes.id != paquete::AJUSTES_DE_RED {
            return Err(format!(
                "esperaba los ajustes de red y llega {}",
                ajustes.id
            ));
        }
        let umbral = u16::read(&mut &ajustes.payload[..]).map_err(texto)?;
        bot.entrada
            .descodificador
            .set_compression(usize::from(umbral));
        bot.salida
            .codificador
            .set_compression((usize::from(umbral), 1));
        bot.salida
            .mandar(paquete::ENTRAR, &entrar(&firma, nombre, vista)?)
            .await?;
        loop {
            let llega = bot.leer().await?;
            match llega.id {
                paquete::RECURSOS => {
                    bot.salida
                        .mandar(paquete::CACHE, &[u8::from(con_cache)])
                        .await?;
                    bot.salida
                        .mandar(paquete::RESPUESTA_RECURSOS, &recursos(3)?)
                        .await?;
                }
                paquete::PILA_DE_RECURSOS => {
                    bot.salida
                        .mandar(paquete::RESPUESTA_RECURSOS, &recursos(4)?)
                        .await?;
                }
                paquete::EMPIEZA => {
                    let datos = &mut &llega.payload[..];
                    VarLong::read(datos).map_err(texto)?;
                    bot.yo = VarULong::read(datos).map_err(texto)?.0;
                    VarInt::read(datos).map_err(texto)?;
                    bot.sitio = Vector3::<f32>::read(datos).map_err(texto)?;
                    let mut radio = Vec::new();
                    poner(&mut radio, &VarInt(i32::from(vista)))?;
                    poner(&mut radio, &vista)?;
                    bot.salida.mandar(paquete::RADIO, &radio).await?;
                }
                paquete::CHUNK => bot.chunk(&llega).await?,
                // 3: ya puede aparecer.
                paquete::ESTADO if llega.payload[..] == [0, 0, 0, 3] => {
                    let mut listo = Vec::new();
                    poner(&mut listo, &VarULong(bot.yo))?;
                    bot.salida.mandar(paquete::LISTO, &listo).await?;
                    return Ok(bot);
                }
                _ => {}
            }
        }
    }

    async fn chunk(&mut self, llega: &RawPacket) -> Result<(), String> {
        self.chunks += 1;
        pedir_trozos(&self.salida, llega, self.con_cache).await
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
            let (nombre, conexion) = (self.nombre.clone(), self.conexion.clone());
            if let Err(e) = self.vivir(rumbo, velocidad, &cuentas, &vivo).await
                && vivo.load(Relaxed)
            {
                eprintln!("  ! {nombre} se cayó: {e}");
                cuentas.caidos.fetch_add(1, Relaxed);
            }
            let _ = conexion.close().await;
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
            yo,
            sitio: mut inicio,
            chunks,
            con_cache,
            _suelto,
            ..
        } = self;
        cuentas.chunks.fetch_add(chunks, Relaxed);
        inicio.y = inicio.y.max(200.0 + OJOS);
        // Dónde está y si acaban de moverlo, que hay que decirlo en el paso siguiente.
        let aqui = Mutex::new((inicio, true));
        let contestar = async {
            while let Some(llega) = entrada.leer().await? {
                match llega.id {
                    paquete::CHUNK => {
                        cuentas.chunks.fetch_add(1, Relaxed);
                        pedir_trozos(&salida, &llega, con_cache).await?;
                    }
                    paquete::MUEVE => {
                        let (quien, sitio, modo) = mueve(&llega)?;
                        // 0 es el paseo de otro; lo demás es que nos mueven.
                        if quien == yo && modo != 0 {
                            *aqui.lock().unwrap_or_else(PoisonError::into_inner) = (sitio, true);
                        }
                    }
                    paquete::FUERA => {
                        let motivo = String::from_utf8_lossy(&llega.payload).into_owned();
                        return Err(format!("lo echan: {motivo:?}"));
                    }
                    _ => {}
                }
            }
            Err("se cerró la conexión".into())
        };
        let volar = async {
            let (dz, dx) = (rumbo * std::f64::consts::TAU).sin_cos();
            let mut antes = tokio::time::Instant::now();
            let mut reloj = tokio::time::interval(Duration::from_millis(50));
            reloj.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut tick = 0;
            while vivo.load(Relaxed) {
                let ahora = reloj.tick().await;
                let metros = velocidad * ahora.duration_since(antes).as_secs_f64();
                antes = ahora;
                tick += 1;
                let mut avance = Vector3::new((dx * metros) as f32, 0.0, (dz * metros) as f32);
                let (sitio, movido) = {
                    let mut aqui = aqui.lock().unwrap_or_else(PoisonError::into_inner);
                    let movido = std::mem::take(&mut aqui.1);
                    if movido {
                        // Primero se confirma el sitio, sin avanzar.
                        avance = Vector3::new(0.0, 0.0, 0.0);
                    }
                    aqui.0.x += avance.x;
                    aqui.0.z += avance.z;
                    (aqui.0, movido)
                };
                let mut marcas = Vec::new();
                if movido {
                    marcas.push(HandledTeleport as i32);
                }
                if tick == 1 {
                    marcas.push(StartFlying as i32);
                }
                salida
                    .mandar(paquete::PASO, &paso(sitio, avance, tick, &marcas)?)
                    .await?;
            }
            Ok(())
        };
        tokio::select! {
            fin = contestar => fin,
            fin = volar => fin,
        }
    }
}

/// Con caché, el chunk trae solo las huellas y hay que pedir lo que no se tiene: aquí, todo.
async fn pedir_trozos(salida: &Salida, llega: &RawPacket, con_cache: bool) -> Result<(), String> {
    if !con_cache {
        return Ok(());
    }
    let faltan = huellas(llega)?;
    let mut datos = Vec::new();
    poner(&mut datos, &VarUInt(faltan.len() as u32))?;
    for huella in faltan {
        poner(&mut datos, &huella)?;
    }
    poner(&mut datos, &VarUInt(0))?;
    salida.mandar(paquete::TROZOS_QUE_FALTAN, &datos).await
}
