//! A port of the workspace's for its workers, as Node opens one: an IPv6 wildcard takes IPv4 too, on every system.

use std::io;
use std::net::{Ipv4Addr, SocketAddr};

use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use tokio::net::TcpListener;

/// How many wait to be let in.
const BACKLOG: i32 = 511;

/// Listens there; on IPv4 alone where every address of a computer without IPv6 is asked for.
pub(crate) fn bind(address: SocketAddr) -> io::Result<TcpListener> {
    let listening = match socket(Domain::for_address(address)) {
        Ok(socket) => listen(&socket, address).map(|()| socket),
        Err(_) if address.is_ipv6() && address.ip().is_unspecified() => {
            let every = SocketAddr::from((Ipv4Addr::UNSPECIFIED, address.port()));
            let socket = socket(Domain::IPV4)?;
            listen(&socket, every).map(|()| socket)
        }
        Err(error) => Err(error),
    }?;
    TcpListener::from_std(listening.into())
}

fn socket(domain: Domain) -> io::Result<Socket> {
    let socket = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;
    if domain == Domain::IPV6 {
        socket.set_only_v6(false)?;
    }
    // On Windows it would let another program take the port from under this one.
    #[cfg(not(windows))]
    socket.set_reuse_address(true)?;
    socket.set_nonblocking(true)?;
    Ok(socket)
}

fn listen(socket: &Socket, address: SocketAddr) -> io::Result<()> {
    socket.bind(&SockAddr::from(address))?;
    socket.listen(BACKLOG)
}
