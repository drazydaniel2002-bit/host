//! La red: la dirección para tus amigos, el puerto en el router y si el servidor contesta.
use igd_next::{PortMappingProtocol, SearchOptions};
use serde_json::Value;
use std::{
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket},
    time::{Duration, Instant},
};

/// Lo que dura el permiso en el router. Se renueva a la mitad; si el PC se apaga de golpe, el router lo quita solo.
pub const PERMISO: Duration = Duration::from_secs(3600);

/// La IP de este PC en la red de casa. No manda nada: solo pregunta al sistema por dónde saldría.
pub fn ip_local() -> Option<Ipv4Addr> {
    let sonda = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    sonda.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match sonda.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() && !ip.is_loopback() => Some(ip),
        _ => None,
    }
}

/// Una IP a la que se puede llegar desde internet.
pub fn es_publica(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_documentation()
                || ip.is_multicast()
                || ip.is_broadcast()
                // La operadora comparte una IP entre varias casas (CG-NAT).
                || (a == 100 && (64..128).contains(&b)))
        }
        IpAddr::V6(ip) => {
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || (ip.segments()[0] & 0xfe00) == 0xfc00
                || (ip.segments()[0] & 0xffc0) == 0xfe80)
        }
    }
}

/// Abre (o renueva) el puerto en el router. Devuelve la IP de fuera si el router la dice.
pub fn abrir_en_router(puerto: u16, udp: bool) -> Result<Option<IpAddr>, String> {
    let local = ip_local().ok_or("Este PC no tiene una IP de red local.")?;
    let router = igd_next::search_gateway(SearchOptions {
        bind_addr: SocketAddr::new(local.into(), 0),
        timeout: Some(Duration::from_secs(5)),
        ..SearchOptions::default()
    })
    .map_err(|_| {
        "El router no contesta a UPnP: actívalo en su página de configuración o abre el puerto a mano.".to_string()
    })?;
    let protocolo = if udp { PortMappingProtocol::UDP } else { PortMappingProtocol::TCP };
    router
        .add_port(protocolo, puerto, SocketAddr::new(local.into(), puerto), PERMISO.as_secs() as u32, "Majestic Host")
        .map_err(|e| format!("El router no quiso abrir el puerto {puerto}: {e}"))?;
    Ok(router.get_external_ip().ok())
}

pub fn cerrar_en_router(puerto: u16, udp: bool) {
    let Some(local) = ip_local() else { return };
    let opciones = SearchOptions {
        bind_addr: SocketAddr::new(local.into(), 0),
        timeout: Some(Duration::from_secs(3)),
        ..SearchOptions::default()
    };
    if let Ok(router) = igd_next::search_gateway(opciones) {
        let protocolo = if udp { PortMappingProtocol::UDP } else { PortMappingProtocol::TCP };
        let _ = router.remove_port(protocolo, puerto);
    }
}

/// Si nadie está usando ya ese puerto en este PC.
pub fn puerto_libre(direccion: SocketAddr) -> bool {
    TcpListener::bind(direccion).is_ok()
}

pub fn puerto_udp_libre(direccion: SocketAddr) -> bool {
    UdpSocket::bind(direccion).is_ok()
}

/// Lo que dice el servidor en la lista de servidores de Minecraft.
#[derive(Clone, Debug, PartialEq)]
pub struct Respuesta {
    pub version: String,
    pub conectados: u32,
    pub maximo: u32,
    pub tarda: Duration,
}

/// Pregunta al servidor como lo hace la lista de servidores de Minecraft.
pub fn preguntar(direccion: SocketAddr, espera: Duration) -> io::Result<Respuesta> {
    let mut conexion = TcpStream::connect_timeout(&direccion, espera)?;
    conexion.set_read_timeout(Some(espera))?;
    conexion.set_write_timeout(Some(espera))?;
    conexion.set_nodelay(true)?;
    let desde = Instant::now();
    let mut saludo = vec![0x00];
    // La versión no importa para preguntar: -1 es «solo quiero saber cómo estás».
    varint(&mut saludo, -1);
    let host = direccion.ip().to_string();
    varint(&mut saludo, host.len() as i32);
    saludo.extend_from_slice(host.as_bytes());
    saludo.extend_from_slice(&direccion.port().to_be_bytes());
    varint(&mut saludo, 1);
    let mut todo = Vec::new();
    varint(&mut todo, saludo.len() as i32);
    todo.extend_from_slice(&saludo);
    todo.extend_from_slice(&[1, 0]);
    conexion.write_all(&todo)?;

    let malo = |que: &str| io::Error::new(io::ErrorKind::InvalidData, que.to_string());
    let largo = leer_varint(&mut conexion)?;
    if !(3..=1 << 20).contains(&largo) {
        return Err(malo("respuesta de otro tamaño"));
    }
    let mut cuerpo = vec![0; largo as usize];
    conexion.read_exact(&mut cuerpo)?;
    let tarda = desde.elapsed();
    let mut resto = cuerpo.as_slice();
    if leer_varint(&mut resto)? != 0 {
        return Err(malo("respuesta de otro tipo"));
    }
    let texto = leer_varint(&mut resto)?;
    let json = resto
        .get(..usize::try_from(texto).unwrap_or(usize::MAX).min(resto.len()))
        .ok_or_else(|| malo("respuesta cortada"))?;
    let json: Value = serde_json::from_slice(json)?;
    let numero = |v: &Value| v.as_u64().unwrap_or(0).min(u64::from(u32::MAX)) as u32;
    Ok(Respuesta {
        version: json["version"]["name"].as_str().unwrap_or_default().to_string(),
        conectados: numero(&json["players"]["online"]),
        maximo: numero(&json["players"]["max"]),
        tarda,
    })
}

fn varint(en: &mut Vec<u8>, valor: i32) {
    let mut valor = valor as u32;
    loop {
        if valor & !0x7f == 0 {
            en.push(valor as u8);
            return;
        }
        en.push((valor & 0x7f | 0x80) as u8);
        valor >>= 7;
    }
}

fn leer_varint(de: &mut impl Read) -> io::Result<i32> {
    let mut valor = 0u32;
    for i in 0..5 {
        let mut b = [0];
        de.read_exact(&mut b)?;
        valor |= u32::from(b[0] & 0x7f) << (7 * i);
        if b[0] & 0x80 == 0 {
            return Ok(valor as i32);
        }
    }
    Err(io::Error::new(io::ErrorKind::InvalidData, "varint demasiado largo"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_como_en_el_protocolo() {
        // Los ejemplos de la documentación del protocolo.
        for (valor, bytes) in [
            (0, &[0x00][..]),
            (127, &[0x7f]),
            (128, &[0x80, 0x01]),
            (25565, &[0xdd, 0xc7, 0x01]),
            (-1, &[0xff, 0xff, 0xff, 0xff, 0x0f]),
        ] {
            let mut en = Vec::new();
            varint(&mut en, valor);
            assert_eq!(en, bytes);
            assert_eq!(leer_varint(&mut &bytes[..]).unwrap(), valor);
        }
        assert!(leer_varint(&mut &[0xff; 6][..]).is_err());
    }

    #[test]
    fn se_distingue_la_ip_de_verdad_de_la_compartida() {
        for (ip, publica) in [
            ("8.8.8.8", true),
            ("192.168.1.5", false),
            ("10.0.0.1", false),
            ("100.72.3.4", false),
            ("100.128.0.1", true),
            ("127.0.0.1", false),
            ("2a00:1450::1", true),
            ("fd00::1", false),
            ("fe80::1", false),
        ] {
            assert_eq!(es_publica(ip.parse().unwrap()), publica, "{ip}");
        }
    }

    #[test]
    fn se_entiende_la_respuesta_de_un_servidor() {
        let escucha = TcpListener::bind("127.0.0.1:0").unwrap();
        let direccion = escucha.local_addr().unwrap();
        let servidor = std::thread::spawn(move || {
            let (mut c, _) = escucha.accept().unwrap();
            let largo = leer_varint(&mut c).unwrap();
            let mut saludo = vec![0; largo as usize];
            c.read_exact(&mut saludo).unwrap();
            let mut pregunta = [0; 2];
            c.read_exact(&mut pregunta).unwrap();
            assert_eq!(pregunta, [1, 0]);
            let json = r#"{"version":{"name":"26.4.1","protocol":779},"players":{"online":3,"max":20}}"#;
            let mut cuerpo = vec![0];
            varint(&mut cuerpo, json.len() as i32);
            cuerpo.extend_from_slice(json.as_bytes());
            let mut todo = Vec::new();
            varint(&mut todo, cuerpo.len() as i32);
            todo.extend_from_slice(&cuerpo);
            c.write_all(&todo).unwrap();
        });
        let r = preguntar(direccion, Duration::from_secs(5)).unwrap();
        servidor.join().unwrap();
        assert_eq!((r.version.as_str(), r.conectados, r.maximo), ("26.4.1", 3, 20));
    }

    #[test]
    fn un_puerto_ocupado_se_nota() {
        let ocupado = TcpListener::bind("127.0.0.1:0").unwrap();
        assert!(!puerto_libre(ocupado.local_addr().unwrap()));
    }
}
