//! What a page's tunnel to a run on a worker goes through (`althar_web::tunnels`; Electron's `workerPreview.ts` and
//! `workerPreviewTransport.ts`): a connection to this computer's runtime of its own, opened as the first run is reached,
//! and on it a socket for each the tunnel opens, its bytes read as a stream and written a piece at a time. Everything
//! here is asked on the tunnels' own threads.

use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_client::error_words;
use althar_contract::transport::{Connection, Handshake};
use althar_contract::{
    ApiError, Client, CloseLaunchPreviewSocketPayload, ErrorCode, ErrorCodeLaunchRefusedWhy,
    OpenLaunchPreviewSocketPayload, ReadLaunchPreviewPayload, ReadLaunchPreviewPayloadMethod,
    ReadLaunchPreviewSocketPayload, Subscription, WriteLaunchPreviewSocketPayload, calls,
};
use althar_shell::runtime::{Role, Runtime};
use althar_web::tunnels::loopback::{OpenFailed, Whole, Worker, WorkerSocket};
use althar_web::tunnels::{Target, Tunnels};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_lite::future::or;

/// The most of a socket's bytes written at once (the contract's `MAX_PREVIEW_SOCKET_CHUNK`).
const PIECE: usize = 32 * 1024;
/// How long a tunnel waits for a runtime to be running.
const WAIT: Duration = Duration::from_secs(10);

/// Opens a connection to the workspace.
type Connect = Box<dyn Fn() -> io::Result<Client> + Send + Sync>;

/// The workspace the runs are of, over a connection kept while it lasts.
struct Workspace {
    connect: Connect,
    client: Mutex<Option<Client>>,
}

impl Workspace {
    /// The connection kept, or a new one; `again` where the one kept has ended.
    fn client(&self, again: bool) -> io::Result<Client> {
        let mut kept = self
            .client
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(client) = kept.as_ref().filter(|_| !again) {
            return Ok(client.clone());
        }
        let client = (self.connect)()?;
        *kept = Some(client.clone());
        Ok(client)
    }
}

/// The tunnels pages reach runs on workers through, over `runtime`.
pub fn tunnels(runtime: Arc<Runtime>) -> Tunnels {
    over(Box::new(move || {
        let stream = runtime.connect(Role::Window, WAIT)?;
        async_io::block_on(async {
            let (reader, writer) = futures_lite::io::split(async_io::Async::new(stream)?);
            let (connection, driver, _) = Connection::open(reader, writer, Handshake::Trusted)
                .await
                .map_err(|error| io::Error::other(error.message.clone()))?;
            driver.run_on_thread("althar-tunnel-connection")?;
            Ok(Client::unchecked(connection))
        })
    }))
}

/// The tunnels to the runs of a workspace elsewhere, through its window's own connection, which `client` gives as it stands.
pub fn elsewhere(client: impl Fn() -> io::Result<Client> + Send + Sync + 'static) -> Tunnels {
    of(Box::new(client), true)
}

fn over(connect: Connect) -> Tunnels {
    of(connect, false)
}

fn of(connect: Connect, away: bool) -> Tunnels {
    let workspace = Arc::new(Workspace {
        connect,
        client: Mutex::new(None),
    });
    Tunnels::new(move |target| {
        Arc::new(Run {
            workspace: workspace.clone(),
            target: target.clone(),
            away,
        })
    })
}

/// A run on a worker, as the workspace reaches it.
struct Run {
    workspace: Arc<Workspace>,
    target: Target,
    /// The workspace is elsewhere, and may be of an older release, with no sockets to a run.
    away: bool,
}

fn failed(error: &ApiError) -> OpenFailed {
    OpenFailed {
        line: Some(error_words(error)),
        unreached: matches!(
            &error.code,
            Some(ErrorCode::LaunchRefused(code)) if code.why == ErrorCodeLaunchRefusedWhy::PreviewUnreached
        ),
        // What a workspace of a release with the sockets says is the run's answer: this computer's own always is one.
        answered: error.code_name().as_deref() != Some("WorkspaceLacks"),
    }
}

impl Worker for Run {
    fn open(&self) -> Result<WorkerSocket, OpenFailed> {
        let mut again = false;
        loop {
            let client = (self.workspace.client(again)).map_err(|_| OpenFailed::default())?;
            let asked =
                client.call::<calls::OpenLaunchPreviewSocket>(OpenLaunchPreviewSocketPayload {
                    id: self.target.launch_id.clone(),
                    project_id: self.target.project_id.clone(),
                    ..Default::default()
                });
            match async_io::block_on(asked) {
                Ok(socket) => return Ok(joined(client, socket)),
                // The connection kept ended since, as a runtime restarted: made again, once.
                Err(error)
                    if !again && error.code_name().as_deref() == Some("ConnectionClosed") =>
                {
                    again = true;
                }
                Err(error) => return Err(failed(&error)),
            }
        }
    }

    /// A page read whole, from a workspace elsewhere of an older release; this computer's always has the sockets.
    fn whole(&self, path: &str, method: &str) -> Option<Result<Whole, OpenFailed>> {
        if !self.away {
            return None;
        }
        let asks = ReadLaunchPreviewPayload {
            id: self.target.launch_id.clone(),
            project_id: self.target.project_id.clone(),
            path: path.to_owned(),
            method: match method {
                "HEAD" => ReadLaunchPreviewPayloadMethod::Head,
                _ => ReadLaunchPreviewPayloadMethod::Get,
            },
            extra: Default::default(),
        };
        let Ok(client) = self.workspace.client(false) else {
            return Some(Err(OpenFailed::default()));
        };
        let read = async_io::block_on(client.call::<calls::ReadLaunchPreview>(asks));
        Some(read.map_err(|error| failed(&error)).and_then(|page| {
            Ok(Whole {
                status: u16::try_from(page.status).map_err(|_| OpenFailed::default())?,
                content_type: page.content_type,
                location: page.location,
                body: (STANDARD.decode(page.body_base64)).map_err(|_| OpenFailed::default())?,
            })
        }))
    }
}

/// A socket the workspace opened: closed at either end, both its ways end.
fn joined(client: Client, socket: String) -> WorkerSocket {
    let (closing, closed) = async_channel::bounded::<()>(1);
    let chunks =
        client.subscribe::<calls::ReadLaunchPreviewSocket>(ReadLaunchPreviewSocketPayload {
            socket: socket.clone(),
            ..Default::default()
        });
    let (at_the_end, asked) = (client.clone(), socket.clone());
    WorkerSocket {
        read: Box::new(Reading {
            chunks,
            closed: closed.clone(),
            held: Vec::new(),
            at: 0,
        }),
        write: Box::new(Writing {
            client,
            socket,
            closed,
        }),
        close: Arc::new(move || {
            // Once, however many times it is closed.
            if closing.close() {
                drop(at_the_end.call::<calls::CloseLaunchPreviewSocket>(
                    CloseLaunchPreviewSocketPayload {
                        socket: asked.clone(),
                        ..Default::default()
                    },
                ));
            }
        }),
    }
}

/// What comes from the run.
struct Reading {
    chunks: Subscription<String>,
    closed: async_channel::Receiver<()>,
    held: Vec<u8>,
    at: usize,
}

impl Read for Reading {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        while self.at == self.held.len() {
            let (chunks, closed) = (&mut self.chunks, &self.closed);
            let next = async_io::block_on(or(chunks.next_chunk(), async {
                let _ = closed.recv().await;
                None
            }));
            let Some(next) = next else { return Ok(0) };
            let next = next.map_err(|error| io::Error::other(error.message.clone()))?;
            (self.held, self.at) = (Vec::new(), 0);
            for data in next {
                let data = STANDARD
                    .decode(data)
                    .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
                self.held.extend(data);
            }
        }
        let count = into.len().min(self.held.len() - self.at);
        into[..count].copy_from_slice(&self.held[self.at..self.at + count]);
        self.at += count;
        Ok(count)
    }
}

/// What goes to it.
struct Writing {
    client: Client,
    socket: String,
    closed: async_channel::Receiver<()>,
}

impl Write for Writing {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let piece = &data[..data.len().min(PIECE)];
        if piece.is_empty() {
            return Ok(0);
        }
        let sent =
            self.client
                .call::<calls::WriteLaunchPreviewSocket>(WriteLaunchPreviewSocketPayload {
                    data: STANDARD.encode(piece),
                    socket: self.socket.clone(),
                    ..Default::default()
                });
        let closed = &self.closed;
        async_io::block_on(or(
            async {
                sent.await
                    .map_err(|error| io::Error::other(error.message.clone()))
            },
            async {
                let _ = closed.recv().await;
                Err(io::ErrorKind::BrokenPipe.into())
            },
        ))?;
        Ok(piece.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::net::UnixStream;
    use std::sync::mpsc;
    use std::time::Instant;

    use althar_web::tunnels::{loopback::PREVIEW_HEADER, target_of};
    use serde_json::{Value, json};

    use super::*;

    const RUN: &str = "althar-preview://proc_0123456789abcdef0123456789abcdef.proj_0123456789abcdef0123456789abcdef/app";
    const SOCKET: &str = "pvs_0123456789abcdef0123456789abcdef";

    fn write(socket: &mut UnixStream, message: &Value) {
        let body = althar_contract::wire::encode_json(message).unwrap();
        socket
            .write_all(&(body.len() as u32).to_be_bytes())
            .unwrap();
        socket.write_all(&body).unwrap();
    }

    fn read(socket: &mut UnixStream) -> Option<Value> {
        let mut length = [0u8; 4];
        socket.read_exact(&mut length).ok()?;
        let mut body = vec![0u8; u32::from_be_bytes(length) as usize];
        socket.read_exact(&mut body).ok()?;
        althar_contract::wire::decode_json(&body).ok()
    }

    /// A workspace whose run answers a request it is written whole, in two chunks; what it is asked is told to `tell`.
    fn workspace(mut socket: UnixStream, tell: mpsc::Sender<(String, Value)>) {
        write(&mut socket, &json!([0]));
        let mut reading = Value::Null;
        let mut request = Vec::new();
        while let Some(frame) = read(&mut socket) {
            let said = &frame[1];
            if said["_tag"] != "Request" {
                continue;
            }
            let (id, tag) = (&said["id"], said["tag"].as_str().unwrap());
            let _ = tell.send((tag.to_owned(), said["payload"].clone()));
            let mut succeed = |value: Value| {
                let exit = json!({ "_tag": "Success", "value": value });
                write(
                    &mut socket,
                    &json!([1, { "_tag": "Exit", "requestId": id, "exit": exit }]),
                );
            };
            match tag {
                "OpenLaunchPreviewSocket" => succeed(json!(SOCKET)),
                "ReadLaunchPreviewSocket" => reading = id.clone(),
                "WriteLaunchPreviewSocket" => {
                    succeed(Value::Null);
                    let data = said["payload"]["data"].as_str().unwrap();
                    request.extend(STANDARD.decode(data).unwrap());
                    if request.ends_with(b"\r\n\r\n") {
                        request.clear();
                        for part in ["HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhe", "llo"] {
                            let values = json!([STANDARD.encode(part)]);
                            write(
                                &mut socket,
                                &json!([1, { "_tag": "Chunk", "requestId": reading, "values": values }]),
                            );
                        }
                    }
                }
                _ => succeed(Value::Null),
            }
        }
    }

    fn joined_to(connections: usize) -> (Tunnels, mpsc::Receiver<(String, Value)>) {
        let (tell, asked) = mpsc::channel();
        let left = Mutex::new(connections);
        let tunnels = over(Box::new(move || {
            let mut left = left.lock().unwrap();
            *left = left
                .checked_sub(1)
                .ok_or_else(|| io::Error::other("no workspace"))?;
            let (client, theirs) = UnixStream::pair()?;
            let tell = tell.clone();
            std::thread::spawn(move || workspace(theirs, tell));
            async_io::block_on(async {
                let (reader, writer) = futures_lite::io::split(async_io::Async::new(client)?);
                let (connection, driver, _) = Connection::open(reader, writer, Handshake::Trusted)
                    .await
                    .map_err(|error| io::Error::other(error.message.clone()))?;
                driver.run_on_thread("test-tunnel")?;
                Ok(Client::unchecked(connection))
            })
        }));
        (tunnels, asked)
    }

    fn get(tunnels: &Tunnels) -> String {
        let address = tunnels.reach("task", &target_of(RUN).unwrap()).unwrap();
        assert!(address.ends_with("/app"));
        let way = tunnels.ways("task").remove(0);
        let mut page = std::net::TcpStream::connect(&way.host).unwrap();
        page.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        write!(
            page,
            "GET /app HTTP/1.1\r\nHost: {}\r\n{PREVIEW_HEADER}: {}\r\n\r\n",
            way.host, way.secret
        )
        .unwrap();
        let mut answer = String::new();
        page.read_to_string(&mut answer).unwrap();
        answer
    }

    #[test]
    fn a_page_reads_a_run_over_the_workspaces_sockets_which_close_with_its_tunnel() {
        let (tunnels, asked) = joined_to(1);
        let answer = get(&tunnels);
        assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
        assert!(answer.ends_with("\r\n\r\nhello"), "{answer}");
        let (tag, payload) = asked.recv().unwrap();
        assert_eq!(tag, "OpenLaunchPreviewSocket");
        assert_eq!(
            payload,
            json!({ "id": "proc_0123456789abcdef0123456789abcdef", "projectId": "proj_0123456789abcdef0123456789abcdef" })
        );
        // The second is passed over the same socket.
        assert!(get(&tunnels).ends_with("hello"));
        tunnels.release("task");
        let by = Instant::now() + Duration::from_secs(10);
        let mut tags = Vec::new();
        while !tags.contains(&"CloseLaunchPreviewSocket".to_owned()) {
            let left = by.saturating_duration_since(Instant::now());
            tags.push(asked.recv_timeout(left).expect("closed").0);
        }
        assert!(!tags.contains(&"OpenLaunchPreviewSocket".to_owned()));
    }

    #[test]
    fn where_the_workspace_isnt_there_the_page_says_the_run_isnt_answering() {
        let (tunnels, _asked) = joined_to(0);
        let answer = get(&tunnels);
        assert!(answer.starts_with("HTTP/1.1 502 "), "{answer}");
        assert!(answer.contains(althar_words::words().main.app.preview.unavailable));
    }
}
