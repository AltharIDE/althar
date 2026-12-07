use std::{
    collections::HashSet,
    fs, io,
    io::BufRead,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::mpsc,
    time::{Duration, timeout},
};
use tokio_stream::wrappers::ReceiverStream;
use tonic::transport::Channel;

use crate::{
    agent::{CHUNK_BYTES, Failure},
    althar_relay::PreviewPace,
    grpc::control_client,
    wire::{AgentPreviewRequest, agent_preview_request::Payload},
};

const OPEN_TIMEOUT: Duration = Duration::from_secs(3);

fn refused() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Only a port this command’s process group listens on, on loopback or on every address, can be previewed",
    )
}

/// The sockets listening on `port` at any of `ips`, as `/proc/net/tcp{,6}` writes their local address.
fn listeners(table: &Path, ips: &[&str], port: u16) -> io::Result<HashSet<String>> {
    let addresses = ips
        .iter()
        .map(|ip| format!("{ip}:{port:04X}"))
        .collect::<Vec<_>>();
    let mut owned = HashSet::new();
    for line in io::BufReader::new(fs::File::open(table)?).lines().skip(1) {
        let line = line?;
        let mut columns = line.split_ascii_whitespace();
        if !columns
            .nth(1)
            .is_some_and(|local| addresses.iter().any(|address| address == local))
            || columns.nth(1) != Some("0A")
        {
            continue;
        }
        if let Some(inode) = columns.nth(5).filter(|inode| *inode != "0") {
            owned.insert(format!("socket:[{inode}]"));
        }
    }
    Ok(owned)
}

/// Where to reach the run's server on `port`: loopback, in the family it listens in. A server bound to every address
/// (`0.0.0.0` or `::`, as one reached over a tailnet is) answers there too. Every socket listening there must be the
/// process group's own, so a port something else holds is never previewed.
fn listening_in(group: &Path, port: u16) -> io::Result<SocketAddr> {
    let tables: [(&str, [&str; 2], SocketAddr); 2] = [
        (
            "/proc/net/tcp",
            ["0100007F", "00000000"],
            SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        ),
        (
            "/proc/net/tcp6",
            [
                "00000000000000000000000001000000",
                "00000000000000000000000000000000",
            ],
            SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
        ),
    ];
    let processes = io::BufReader::new(fs::File::open(group.join("cgroup.procs"))?)
        .lines()
        .take(4_096)
        .collect::<Result<Vec<_>, _>>()?;
    for (table, ips, address) in tables {
        let mut sockets = match listeners(Path::new(table), &ips, port) {
            Ok(list) => list,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if sockets.is_empty() {
            continue;
        }
        for pid in processes.iter().filter_map(|pid| pid.parse::<u32>().ok()) {
            let Ok(fds) = fs::read_dir(format!("/proc/{pid}/fd")) else {
                continue;
            };
            for fd in fds.filter_map(Result::ok) {
                if let Ok(link) = fs::read_link(fd.path())
                    && let Some(target) = link.to_str()
                {
                    sockets.remove(target);
                    if sockets.is_empty() {
                        return Ok(address);
                    }
                }
            }
        }
    }
    Err(refused())
}

/// Carries a preview of the run's server on `port` over `channel`, both ways, until either side ends it: at `pace` where it
/// is given, as through Althar's relay, and as fast as it goes otherwise.
pub(crate) async fn forward_preview(
    channel: Channel,
    tunnel_id: String,
    group: PathBuf,
    port: u16,
    pace: Option<Arc<PreviewPace>>,
) -> Result<(), Failure> {
    let first = group.clone();
    let address = timeout(
        OPEN_TIMEOUT,
        tokio::task::spawn_blocking(move || listening_in(&first, port)),
    )
    .await???;
    let connection = timeout(OPEN_TIMEOUT, TcpStream::connect(address)).await??;
    if timeout(
        OPEN_TIMEOUT,
        tokio::task::spawn_blocking(move || listening_in(&group, port)),
    )
    .await???
        != address
    {
        return Err(refused().into());
    }
    let (send, receive) = mpsc::channel(4);
    send.send(AgentPreviewRequest {
        payload: Some(Payload::TunnelId(tunnel_id)),
    })
    .await?;
    let mut peer = timeout(
        OPEN_TIMEOUT,
        control_client(channel).agent_preview(ReceiverStream::new(receive)),
    )
    .await??
    .into_inner();
    let (mut local_input, mut local_output) = connection.into_split();
    let paced = pace.clone();
    let upload = async move {
        let mut bytes = [0; CHUNK_BYTES];
        loop {
            let count = local_input.read(&mut bytes).await?;
            if count == 0 {
                return Ok::<(), Failure>(());
            }
            if let Some(pace) = &paced {
                pace.pace(count).await;
            }
            send.send(AgentPreviewRequest {
                payload: Some(Payload::Data(bytes[..count].to_vec())),
            })
            .await?;
        }
    };
    let download = async {
        while let Some(frame) = peer.message().await? {
            if frame.data.is_empty() || frame.data.len() > CHUNK_BYTES {
                return Err(refused().into());
            }
            // No faster than its pace: what the home sends meanwhile waits in the stream's window, then at the home.
            if let Some(pace) = &pace {
                pace.pace(frame.data.len()).await;
            }
            local_output.write_all(&frame.data).await?;
        }
        local_output.shutdown().await?;
        Ok::<(), Failure>(())
    };
    tokio::try_join!(upload, download)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A group of just this test's process, or of none.
    fn group(own: bool) -> io::Result<tempfile::TempDir> {
        let group = tempfile::tempdir()?;
        let member = if own { std::process::id() } else { 0 };
        fs::write(group.path().join("cgroup.procs"), format!("{member}\n"))?;
        Ok(group)
    }

    #[test]
    fn preview_requires_its_own_loopback_listener() -> io::Result<()> {
        let loopback = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = loopback.local_addr()?;
        assert!(listening_in(group(false)?.path(), address.port()).is_err());
        assert_eq!(listening_in(group(true)?.path(), address.port())?, address);
        Ok(())
    }

    #[test]
    fn preview_opens_a_server_listening_on_every_ipv4_address() -> io::Result<()> {
        let everywhere = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        let port = everywhere.local_addr()?.port();
        assert!(listening_in(group(false)?.path(), port).is_err());
        assert_eq!(
            listening_in(group(true)?.path(), port)?,
            SocketAddr::from((Ipv4Addr::LOCALHOST, port))
        );
        Ok(())
    }

    #[test]
    fn preview_opens_a_server_listening_on_every_ipv6_address() -> io::Result<()> {
        // A kernel without IPv6 has no `::` to listen on, nor its table.
        if !Path::new("/proc/net/tcp6").exists() {
            return Ok(());
        }
        let everywhere = TcpListener::bind((Ipv6Addr::UNSPECIFIED, 0))?;
        let port = everywhere.local_addr()?.port();
        assert!(listening_in(group(false)?.path(), port).is_err());
        assert_eq!(
            listening_in(group(true)?.path(), port)?,
            SocketAddr::from((Ipv6Addr::LOCALHOST, port))
        );
        Ok(())
    }
}
