//! A window's stream in the app: the app holds one end and the shell the other, and nothing else can reach either.
//!
//! - **Unix**: a socket pair, with no name anywhere.
//! - **Windows** has no socket pair. The two ends are a loopback TCP connection made here: a listener on a port the
//!   system picks, on 127.0.0.1 alone, open only until the one connection is taken, and the connection taken only where
//!   it comes from the very socket this function connected with, so another process that reaches the port first is
//!   dropped and never becomes a window's end. Once made, the connection has no name to find: only the two sockets
//!   carry it. (A named pipe would need overlapped I/O at every reader, where the API's client reads a socket as it
//!   reads a workspace's.)
//!
//! The host reads and writes it as it does on either: [`Stream`] is the platform's type, cloned, shut down and read
//! with a timeout by the same calls.

use std::io;

/// One end of a window's stream.
#[cfg(unix)]
pub type Stream = std::os::unix::net::UnixStream;
/// One end of a window's stream.
#[cfg(windows)]
pub type Stream = std::net::TcpStream;

/// Ends a stream, by whichever copy of an end: both ways are shut, so the other end reads its end, and a read that
/// waits on any copy of this end stops. A socket pair's shutdown does both. Windows' shuts the connection and leaves a
/// read already waiting where it is (CI's Windows said so: the read sat out its thirty seconds), so there what waits on
/// the socket is called off besides, and that read ends in an error, which its reader takes for the end.
pub fn end(stream: &Stream) -> io::Result<()> {
    let shut = stream.shutdown(std::net::Shutdown::Both);
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawSocket as _;
        use windows_sys::Win32::Foundation::HANDLE;
        use windows_sys::Win32::System::IO::CancelIoEx;

        // SAFETY: a socket this process owns, alive for the call; no OVERLAPPED names every operation on it. Nothing
        // waiting is no failure.
        unsafe { CancelIoEx(stream.as_raw_socket() as HANDLE, std::ptr::null()) };
    }
    shut
}

/// A stream's two ends, connected to each other.
#[cfg(unix)]
pub fn pair() -> io::Result<(Stream, Stream)> {
    Stream::pair()
}

/// A stream's two ends, connected to each other.
#[cfg(windows)]
pub fn pair() -> io::Result<(Stream, Stream)> {
    use std::net::{Ipv4Addr, TcpListener, TcpStream};

    /// How many connections from elsewhere are dropped before giving up: none comes, unless something aims at the port.
    const STRANGERS: usize = 16;

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let one = TcpStream::connect(listener.local_addr()?)?;
    let from = one.local_addr()?;
    for _ in 0..STRANGERS {
        let (other, peer) = listener.accept()?;
        if peer != from {
            continue;
        }
        // Each frame goes as it is written, as on a socket pair.
        one.set_nodelay(true)?;
        other.set_nodelay(true)?;
        // Neither crosses into a process the app starts: std opens its sockets so, and the one accepted is made so
        // here, as it may take after nothing std set.
        keep(&one);
        keep(&other);
        return Ok((one, other));
    }
    Err(io::Error::other(
        "a window's stream couldn't be made: something else kept connecting to its port",
    ))
}

/// Marks a socket as not inherited by what the app starts. Left as it is where the system refuses, as for a socket a
/// layered provider stands in front of: the runtime is given its handles by name, and never this one.
#[cfg(windows)]
fn keep(socket: &Stream) {
    use std::os::windows::io::AsRawSocket as _;
    use windows_sys::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};

    // SAFETY: a socket this process owns, alive for the call.
    unsafe { SetHandleInformation(socket.as_raw_socket() as HANDLE, HANDLE_FLAG_INHERIT, 0) };
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};

    use super::*;

    #[test]
    fn carries_bytes_each_way_and_ends_at_the_other_end_as_one_is_shut() {
        let (mut one, mut other) = pair().unwrap();
        one.write_all(b"to the shell").unwrap();
        let mut heard = [0u8; 12];
        other.read_exact(&mut heard).unwrap();
        assert_eq!(&heard, b"to the shell");
        other.write_all(b"to the app").unwrap();
        let mut heard = [0u8; 10];
        one.read_exact(&mut heard).unwrap();
        assert_eq!(&heard, b"to the app");
        // A copy shut ends the stream for every copy, as the host ends a window's: a read that waits on another of
        // the shell's copies ends, and so does the app's end.
        let copy = other.try_clone().unwrap();
        let (ended, waiting) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let read = other.read(&mut [0u8; 1]);
            let _ = ended.send(matches!(read, Ok(0) | Err(_)));
        });
        std::thread::sleep(std::time::Duration::from_millis(100));
        end(&copy).unwrap();
        assert_eq!(
            waiting.recv_timeout(std::time::Duration::from_secs(30)),
            Ok(true),
            "a read that waits ends as a copy is shut"
        );
        assert_eq!(one.read(&mut heard).unwrap(), 0);
    }
}
