//! One public UDP socket for every Bedrock player that joins by address.
//!
//! Each peer connection reads from and writes to the shared socket itself, so a datagram costs one
//! system call, and with UDP segmentation offload a burst of chunks costs one for many datagrams.
use std::{
    io::{self, IoSliceMut},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, Weak},
    task::{Context, Poll, ready},
};

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::trace;
use webrtc::{
    peer_connection::{
        crypto,
        transport::udp_mux::{UDPMux, UDPMuxDefault},
    },
    runtime::{AsyncUdpSocket, RecvMeta, TokioRuntime, Transmit},
};

use super::discovery::{
    Packet as DiscoveryPacket, decode_packet, encode_acknowledgement, encode_discovery_response,
    encode_message, encode_reliable_message,
};
use super::ice_socket::IceSocket;
use crate::server::Server;

/// Discovery packets waiting for an answer. Past this they are dropped, and the client asks again.
const DISCOVERY_QUEUE: usize = 64;

/// The public socket as the peer connections see it.
///
/// They only know it by its loopback name: the address a player actually reached is written in the
/// answer it gets, and the system picks the interface the replies leave from.
#[derive(Debug)]
struct SharedSocket {
    public: Arc<dyn AsyncUdpSocket>,
    name: SocketAddr,
    discovery: mpsc::Sender<(DiscoveryPacket, SocketAddr)>,
}

impl AsyncUdpSocket for SharedSocket {
    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.name)
    }

    fn poll_send(&self, cx: &mut Context<'_>, transmit: &Transmit<'_>) -> Poll<io::Result<usize>> {
        let transmit = Transmit {
            destination: transmit.destination,
            ecn: transmit.ecn,
            contents: transmit.contents,
            segment_size: transmit.segment_size,
            src_ip: None,
        };
        self.public.poll_send(cx, &transmit)
    }

    fn poll_recv(
        &self,
        cx: &mut Context<'_>,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        // One at a time, so that a discovery packet leaves nothing behind in the buffers.
        let (bufs, meta) = (&mut bufs[..1], &mut meta[..1]);
        loop {
            let received = match ready!(self.public.poll_recv(cx, bufs, meta)) {
                Err(error) if is_about_one_datagram(&error) => continue,
                received => received?,
            };
            let Some(first) = meta.first_mut().filter(|_| received > 0) else {
                return Poll::Ready(Ok(0));
            };
            first.dst_ip = None;
            // Datagrams the system joined come from one sender, and only bursts of data get joined.
            let packet = &bufs[0][..first.len.min(first.stride)];
            if is_peer_traffic(packet) {
                return Poll::Ready(Ok(received));
            }
            let Some(packet) = decode_packet(packet) else {
                return Poll::Ready(Ok(received));
            };
            let _ = self.discovery.try_send((packet, first.addr));
        }
    }

    fn max_gso_segments(&self) -> usize {
        self.public.max_gso_segments()
    }

    fn max_gro_segments(&self) -> usize {
        self.public.max_gro_segments()
    }
}

/// Windows reports as an error of the socket what is only wrong with one datagram: that it does not
/// fit, or that an earlier one did not arrive. Reading goes on: the mux closes for everybody at any
/// error it does not know.
fn is_about_one_datagram(error: &io::Error) -> bool {
    const WSAEMSGSIZE: i32 = 10040;
    const WSAENETRESET: i32 = 10052;
    const WSAECONNRESET: i32 = 10054;
    cfg!(windows)
        && matches!(
            error.raw_os_error(),
            Some(WSAEMSGSIZE | WSAENETRESET | WSAECONNRESET)
        )
}

/// STUN or DTLS 1.2: everything a connected peer sends, and nothing discovery does.
fn is_peer_traffic(packet: &[u8]) -> bool {
    matches!(packet, [20..=63, 0xfe, ..])
        || packet.get(4..8) == Some(&[0x21, 0x12, 0xa4, 0x42]) && packet[0] < 4
}

/// The shared socket and the table that tells which peer each datagram is for.
pub(super) struct IceMux {
    mux: Arc<UDPMuxDefault>,
    public_addr: SocketAddr,
}

impl IceMux {
    pub(super) fn new(
        public: IceSocket,
        server: Weak<Server>,
        server_guid: u64,
        stop: CancellationToken,
    ) -> io::Result<Self> {
        let public_addr = public.local_addr()?;
        let public = public.into_shared();
        let (discovery, queue) = mpsc::channel(DISCOVERY_QUEUE);
        let socket = Arc::new(SharedSocket {
            public: public.clone(),
            name: SocketAddr::from((Ipv4Addr::LOCALHOST, public_addr.port())),
            discovery,
        });
        let crypto = crypto::default_provider().map_err(io::Error::other)?;
        let mux = UDPMuxDefault::from_socket(Arc::new(TokioRuntime), socket, crypto)?;
        tokio::spawn(answer_discovery(public, queue, server, server_guid, stop));
        Ok(Self { mux, public_addr })
    }

    pub(super) const fn public_addr(&self) -> SocketAddr {
        self.public_addr
    }

    pub(super) fn handle(&self) -> Arc<dyn UDPMux> {
        self.mux.clone()
    }
}

impl Drop for IceMux {
    fn drop(&mut self) {
        self.mux.close();
    }
}

/// Answers who asks on the ICE port whether there is a server here.
async fn answer_discovery(
    public: Arc<dyn AsyncUdpSocket>,
    mut queue: mpsc::Receiver<(DiscoveryPacket, SocketAddr)>,
    server: Weak<Server>,
    server_guid: u64,
    stop: CancellationToken,
) {
    let advertisement_id = rand::random();
    while let Some(Some((packet, remote))) = stop.run_until_cancelled(queue.recv()).await {
        for answer in discovery_answers(packet, &server, server_guid, advertisement_id) {
            if let Err(error) = public.send_to(&answer, remote).await {
                trace!(%remote, %error, "Failed to answer a NetherNet discovery packet");
            }
        }
    }
}

fn discovery_answers(
    packet: DiscoveryPacket,
    server: &Weak<Server>,
    server_guid: u64,
    advertisement_id: u64,
) -> Vec<Vec<u8>> {
    let answers = match packet {
        DiscoveryPacket::Request => vec![server.upgrade().and_then(|server| {
            encode_discovery_response(&server, server_guid, advertisement_id).ok()
        })],
        DiscoveryPacket::Message {
            sender_id,
            recipient_id,
            data,
        } if recipient_id == server_guid && data.eq_ignore_ascii_case("ping") => {
            vec![encode_message(server_guid, sender_id, "Pong").ok()]
        }
        DiscoveryPacket::Reliable {
            sender_id,
            recipient_id,
            nonce,
            sequence,
            data,
        } if recipient_id == server_guid => {
            let pong = data.eq_ignore_ascii_case("ping").then(|| {
                encode_reliable_message(server_guid, sender_id, nonce, sequence, "Pong").ok()
            });
            vec![
                encode_acknowledgement(server_guid, sender_id, nonce, sequence).ok(),
                pong.flatten(),
            ]
        }
        DiscoveryPacket::Message { .. }
        | DiscoveryPacket::Reliable { .. }
        | DiscoveryPacket::Acknowledgement { .. } => Vec::new(),
    };
    answers.into_iter().flatten().collect()
}

/// Leaves in the offer only the candidates an IPv4 socket can send to.
pub(super) fn usable_offer(sdp: &str) -> String {
    rewrite_sdp_candidates(sdp, |fields| {
        !is_component_one_udp(fields)
            || candidate_address(fields).is_none_or(|address| address.is_ipv4())
    })
}

/// Writes in the answer the address the player reached us at, instead of our own name for the socket.
pub(super) fn public_answer(sdp: &str, public_ip: Option<IpAddr>) -> String {
    rewrite_sdp_candidates(sdp, |fields| {
        if is_component_one_udp(fields)
            && let Some(public_ip) = public_ip
        {
            fields[4] = public_ip.to_string();
        }
        true
    })
}

/// Passes each candidate through `keep`, which can change it or leave it out.
fn rewrite_sdp_candidates(sdp: &str, mut keep: impl FnMut(&mut Vec<String>) -> bool) -> String {
    let mut rewritten = String::with_capacity(sdp.len());
    for line in sdp.lines() {
        if let Some(candidate) = line.strip_prefix("a=candidate:") {
            let mut fields = candidate
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>();
            if !keep(&mut fields) {
                continue;
            }
            rewritten.push_str("a=candidate:");
            rewritten.push_str(&fields.join(" "));
        } else {
            rewritten.push_str(line);
        }
        rewritten.push_str("\r\n");
    }
    rewritten
}

fn is_component_one_udp(fields: &[String]) -> bool {
    fields.len() >= 8 && fields[1] == "1" && fields[2].eq_ignore_ascii_case("udp")
}

fn candidate_address(fields: &[String]) -> Option<SocketAddr> {
    Some(SocketAddr::new(
        fields.get(4)?.parse().ok()?,
        fields.get(5)?.parse().ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::net::UdpSocket;

    use super::*;

    const GUID: u64 = 7;

    #[test]
    fn tells_a_peer_from_a_discovery_packet() {
        let mut stun = vec![0, 1, 0, 0, 0x21, 0x12, 0xa4, 0x42];
        stun.extend_from_slice(&[0; 12]);
        assert!(is_peer_traffic(&stun));
        assert!(is_peer_traffic(&[22, 0xfe, 0xfd, 0, 0]));
        assert!(!is_peer_traffic(&[22, 3, 3, 0, 0]));
        assert!(!is_peer_traffic(&encode_message(1, GUID, "Ping").unwrap()));
        assert!(!is_peer_traffic(&[]));
    }

    #[test]
    fn the_answer_carries_the_address_the_player_typed() {
        let answer = "v=0\r\na=candidate:2 1 udp 456 127.0.0.1 19132 typ host\r\n";
        let public = public_answer(answer, Some("203.0.113.7".parse().unwrap()));
        assert!(public.contains("a=candidate:2 1 udp 456 203.0.113.7 19132 typ host\r\n"));
        assert_eq!(public_answer(answer, None), answer);
    }

    #[test]
    fn an_offer_loses_the_candidates_we_cannot_send_to() {
        let offer = "v=0\r\na=candidate:1 1 udp 1 192.168.1.7 50000 typ host\r\n\
                     a=candidate:2 1 udp 1 fe80::1 50001 typ host\r\n\
                     a=candidate:3 1 udp 1 0a1b.local 50002 typ host\r\n";
        let usable = usable_offer(offer);
        assert!(usable.contains("192.168.1.7") && usable.contains("0a1b.local"));
        assert!(!usable.contains("fe80::1"));
    }

    #[tokio::test]
    async fn a_ping_on_the_ice_port_is_answered_whatever_came_before() {
        let public = IceSocket::bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let stop = CancellationToken::new();
        let mux = IceMux::new(public, Weak::new(), GUID, stop).unwrap();
        let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        for size in [60_000, 0, 1] {
            let rubbish = vec![0xff; size];
            client.send_to(&rubbish, mux.public_addr()).await.unwrap();
        }
        let ping = encode_message(1, GUID, "Ping").unwrap();
        client.send_to(&ping, mux.public_addr()).await.unwrap();

        let mut buffer = [0; 1500];
        let (length, _) =
            tokio::time::timeout(Duration::from_secs(5), client.recv_from(&mut buffer))
                .await
                .expect("the server answers")
                .unwrap();
        assert!(matches!(
            decode_packet(&buffer[..length]),
            Some(DiscoveryPacket::Message { sender_id: GUID, recipient_id: 1, data }) if data == "Pong"
        ));
    }
}
