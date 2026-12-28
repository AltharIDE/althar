//! The way out, with servers of the tests' own at the other end (signInProxy.test.ts).

use std::sync::{Arc, Mutex};

use althar_kit::clock::SystemClock;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::*;
use crate::registry::{Adapters, Registry, Sandbox};
use crate::system::Computer;

fn finds(address: Option<IpAddr>) -> (Resolve, Arc<Mutex<Vec<String>>>) {
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let kept = Arc::clone(&asked);
    let resolve: Resolve = Arc::new(move |host| {
        kept.lock().expect("no panic").push(host);
        Box::pin(async move { address.into_iter().collect() })
    });
    (resolve, asked)
}

const HERE: Option<IpAddr> = Some(IpAddr::V4(Ipv4Addr::LOCALHOST));

async fn open(resolve: Resolve) -> (SignInProxy, String) {
    let background = Background::new(SystemClock::shared());
    let proxy = opened(&background, resolve).await.expect("a proxy");
    let url = proxy.env().get("HTTPS_PROXY").expect("its address");
    let at = url.strip_prefix("http://").expect("plain").to_owned();
    (proxy, at)
}

/// A server that says hello, then what it heard, to each that comes.
async fn echo() -> (u16, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .expect("a port");
    let port = listener.local_addr().expect("its port").port();
    #[expect(clippy::disallowed_methods, reason = "a test's own server")]
    let serving = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            socket.write_all(b"hello\n").await.expect("written");
            let mut said = vec![0; 512];
            let count = socket.read(&mut said).await.expect("read");
            socket.write_all(b"heard ").await.expect("written");
            socket.write_all(&said[..count]).await.expect("written");
        }
    });
    (port, serving)
}

/// What a proxy answers a request, read to its end.
async fn asked(at: &str, request: &str) -> String {
    let mut socket = TcpStream::connect(at).await.expect("connected");
    socket.write_all(request.as_bytes()).await.expect("sent");
    let mut heard = Vec::new();
    socket.read_to_end(&mut heard).await.expect("an answer");
    String::from_utf8(heard).expect("text")
}

#[tokio::test]
async fn tunnels_to_the_address_it_found() {
    let (port, serving) = echo().await;
    let (resolve, hosts) = finds(HERE);
    let (proxy, at) = open(resolve).await;
    let mut socket = TcpStream::connect(&at).await.expect("connected");
    // What it says at once after its request goes on too.
    let request = format!("CONNECT a.example:{port} HTTP/1.1\r\nHost: a.example\r\n\r\nping\n");
    socket.write_all(request.as_bytes()).await.expect("sent");
    let mut heard = String::new();
    socket.read_to_string(&mut heard).await.expect("an answer");
    assert!(heard.starts_with("HTTP/1.1 200 "), "{heard}");
    assert!(heard.ends_with("\r\n\r\nhello\nheard ping\n"), "{heard}");
    assert_eq!(*hosts.lock().expect("no panic"), ["a.example"]);
    // Closed, it takes no more, and cuts off what went through it.
    let mut open = TcpStream::connect(&at).await.expect("connected");
    drop(proxy);
    let mut rest = Vec::new();
    let cut = tokio::time::timeout(Duration::from_secs(20), open.read_to_end(&mut rest));
    let _ = cut.await.expect("it is cut off");
    serving.abort();
}

#[tokio::test]
async fn forwards_plain_http_by_its_path() {
    let (_proxy, at) = open(finds(HERE).0).await;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .expect("a port");
    let host = format!(
        "a.example:{}",
        listener.local_addr().expect("a port").port()
    );
    let serving = async {
        let (mut socket, _) = listener.accept().await.expect("a request");
        let mut said = vec![0; 1024];
        let count = socket.read(&mut said).await.expect("read");
        let answer = b"HTTP/1.1 201 Made\r\nX-Theirs: 2\r\nContent-Length: 6\r\n\r\ngot it";
        socket.write_all(answer).await.expect("written");
        String::from_utf8(said[..count].to_vec()).expect("text")
    };
    let request = format!(
        "GET http://{host}/a?b=1 HTTP/1.1\r\nHost: {host}\r\nX-Own: 1\r\nConnection: close\r\n\r\n"
    );
    let (heard, sent) = tokio::join!(asked(&at, &request), serving);
    let own = format!("GET /a?b=1 HTTP/1.1\r\nHost: {host}\r\nX-Own: 1\r\n");
    assert!(sent.starts_with(&own), "{sent}");
    assert!(heard.starts_with("HTTP/1.1 201 "), "{heard}");
    assert!(
        heard.contains("X-Theirs: 2") && heard.ends_with("\r\n\r\ngot it"),
        "{heard}"
    );
}

#[tokio::test]
async fn refuses_what_names_no_host_and_says_where_one_isnt_found() {
    let (resolve, hosts) = finds(None);
    let (_proxy, at) = open(resolve).await;
    let asks =
        |line: &str| format!("{line} HTTP/1.1\r\nHost: a.example\r\nConnection: close\r\n\r\n");
    for odd in [
        "GET /only-a-path",
        "CONNECT a.example:65536",
        "CONNECT a.example",
        "CONNECT a.example:0",
    ] {
        let heard = asked(&at, &asks(odd)).await;
        assert!(heard.starts_with("HTTP/1.1 400 "), "{odd}: {heard}");
    }
    assert!(hosts.lock().expect("no panic").is_empty());
    for unknown in ["CONNECT a.example:443", "GET http://a.example/"] {
        let heard = asked(&at, &asks(unknown)).await;
        assert!(heard.starts_with("HTTP/1.1 502 "), "{unknown}: {heard}");
    }
}

#[test]
fn only_codexs_login_on_a_mac_with_no_proxy_of_the_persons_needs_one() {
    let needs = |id: &str, system: System, env: Variables| {
        let computer = Computer {
            system,
            arch: "arm64".to_owned(),
            musl: false,
            env,
            home: "/home".to_owned(),
        };
        let adapters = Adapters::new("node", std::path::Path::new("/nowhere"));
        let registry = Registry::with_sandbox(computer, adapters, Sandbox::found(false));
        may_need_one(registry.expect("the registry").get(id).expect("an agent"))
    };
    let proxied = || Variables::from_iter([("https_proxy", "http://corp:3128")]);
    assert!(needs("codex", System::MacOs, Variables::none()));
    assert!(needs(
        "codex",
        System::MacOs,
        Variables::from_iter([("HTTP_PROXY", " ")])
    ));
    assert!(!needs("codex", System::MacOs, proxied()));
    assert!(!needs("codex", System::Linux, Variables::none()));
    assert!(!needs("claude-code", System::MacOs, Variables::none()));
    let settings = |said: &str| BY_SETTINGS.test(said);
    assert!(!settings("<dictionary> {\n  FTPPassive : 1\n}"));
    assert!(settings(
        "<dictionary> {\n  HTTPSEnable : 1\n  HTTPSProxy : corp\n}"
    ));
    assert!(settings(
        "{\n  HTTPSEnable : 0\n  ProxyAutoConfigEnable : 1\n}"
    ));
}

#[cfg(unix)]
#[tokio::test]
async fn a_sign_in_goes_out_by_it_over_the_persons_own_and_it_closes_once_that_is_over() {
    use crate::processes::Processes;
    use crate::programs::installs::{Located, Whose};
    use crate::registry::{LaunchSpec, OutOnDevice, SignInWay};
    use crate::sign_in::{SignInEvent, SignInOptions, SignIns};

    const SAYS: &str = r#"echo "{\"id\":1,\"error\":{\"message\":\"$HTTPS_PROXY $NO_PROXY $CODEX_HOME\"}}"; read more"#;
    let env = Variables::from_iter([("PATH", "/usr/bin:/bin"), ("NO_PROXY", "auth.example")]);
    let computer = Computer {
        env: env.clone(),
        ..Computer::here()
    };
    let adapters = Adapters::new("node", std::path::Path::new("/nowhere"));
    let registry = Registry::with_sandbox(computer, adapters, Sandbox::found(false));
    let registry = registry.expect("the registry");
    let codex = registry.get("codex").expect("Codex").located(Arc::new(|| {
        Some(Located {
            command: "codex".to_owned(),
            whose: Whose::Theirs,
            out: Some(Arc::new(|_| {
                OutOnDevice::new(|_| LaunchSpec::new("sh", ["-c", SAYS]))
            })),
        })
    }));
    let background = Background::new(SystemClock::shared());
    let processes = Processes::new(&background, env);
    let sign_ins = SignIns::new(
        &processes,
        Arc::new(althar_kit::machine::spawner::Lanes::new()),
    );
    let (proxy, at) = open(finds(HERE).0).await;
    let options = SignInOptions {
        home: Variables::from_iter([("CODEX_HOME", "/accounts/work")]),
        ..SignInOptions::new(SignInWay::Browser)
    };
    let started = sign_ins.start(&codex, options, Some(proxy));
    let (_flow, mut says) = started.expect("it starts").expect("a sign-in");
    let Some(SignInEvent::Failed { detail, .. }) = says.recv().await else {
        panic!("it was refused");
    };
    let given = format!("http://{at} localhost,127.0.0.1,::1 /accounts/work");
    assert_eq!(detail, Some(given));
    let closed = async {
        while TcpStream::connect(&at).await.is_ok() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let closed = tokio::time::timeout(Duration::from_secs(20), closed).await;
    assert!(closed.is_ok(), "it is still open");
}
