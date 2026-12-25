use std::{
    io::Error,
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    sync::Arc,
};

use webrtc::runtime::{AsyncUdpSocket, Runtime, TokioRuntime};

/// All the players share the socket, and a joining one gets several megabytes at once.
const BUFFER_SIZE: usize = 2 * 1024 * 1024;

/// Public UDP socket used by Bedrock's `NetherNet` ICE agent.
pub struct IceSocket {
    socket: Arc<dyn AsyncUdpSocket>,
}

impl IceSocket {
    /// Has to be called inside the tokio runtime.
    pub fn bind(address: SocketAddr) -> Result<Self, Error> {
        let ip = match address.ip() {
            IpAddr::V4(ip) => ip,
            IpAddr::V6(_) => Ipv4Addr::UNSPECIFIED,
        };
        let socket = UdpSocket::bind((ip, address.port()))?;
        // Bigger is better, but the system has the last word.
        let options = socket2::SockRef::from(&socket);
        let _ = options.set_recv_buffer_size(BUFFER_SIZE);
        let _ = options.set_send_buffer_size(BUFFER_SIZE);
        Ok(Self {
            socket: TokioRuntime.wrap_udp_socket(socket)?,
        })
    }

    pub fn local_addr(&self) -> Result<SocketAddr, Error> {
        self.socket.local_addr()
    }

    pub(super) fn into_shared(self) -> Arc<dyn AsyncUdpSocket> {
        self.socket
    }
}
