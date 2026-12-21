//! A paired workspace reached over HTTPS (`@althar/transport-node`'s `https/webSocket.ts`): the device's challenge
//! answered and its proof sent as the WebSocket's `Authorization`, the workspace taken only by the key its pairing pinned,
//! the socket's binary messages read as the stream of frames they carry, its ping answered, and who the workspace took
//! the connection for checked. The workspace is played here, over TLS with a certificate made for these tests alone
//! (fixtures/workspace.*.der, whose key pins to `PIN`).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::mpsc;

use althar_contract::transport::device::{ClientChallenge, DeviceKey, verify};
use althar_contract::transport::https::{self, HttpsTarget, decode_pairing_code, relay_nodes};
use althar_contract::transport::tls::Dial;
use althar_contract::transport::tls::key_pin;
use althar_contract::{API_VERSION, ClientRole, wire};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use futures_lite::future::block_on;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

const CERTIFICATE: &[u8] = include_bytes!("fixtures/workspace.crt.der");
const KEY: &[u8] = include_bytes!("fixtures/workspace.key.der");
const PIN: &str = "5723aedfb5dfc380423a62202a3a87f7dd5347aa1d0b69b6e49e2403083de23d";
const HOME: &str = "home_11111111111111111111111111111111";
const DEVICE: &str = "dev_22222222222222222222222222222222";

type Tls = rustls::StreamOwned<rustls::ServerConnection, TcpStream>;

fn accept(listener: &TcpListener) -> Tls {
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(CERTIFICATE.to_vec())],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(KEY.to_vec())),
        )
        .unwrap();
    let (tcp, _) = listener.accept().unwrap();
    rustls::StreamOwned::new(
        rustls::ServerConnection::new(Arc::new(config)).unwrap(),
        tcp,
    )
}

/// A request's head, by its lines, and its body.
fn request(tls: &mut Tls) -> (Vec<String>, Vec<u8>) {
    let mut reader = BufReader::new(tls);
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let line = line.trim_end().to_owned();
        if line.is_empty() {
            break;
        }
        lines.push(line);
    }
    let length = lines
        .iter()
        .find_map(|line| {
            line.to_ascii_lowercase()
                .strip_prefix("content-length: ")
                .map(|length| length.parse().unwrap())
        })
        .unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    (lines, body)
}

fn header<'a>(lines: &'a [String], name: &str) -> Option<&'a str> {
    lines.iter().find_map(|line| {
        let (key, value) = line.split_once(": ")?;
        key.eq_ignore_ascii_case(name).then_some(value)
    })
}

fn answer_json(tls: &mut Tls, value: &serde_json::Value) {
    let body = value.to_string();
    write!(tls, "HTTP/1.1 200 OK\r\ncontent-type: application/json; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
    tls.flush().unwrap();
}

/// A binary message carrying one frame of the stream: its JSON, as the wire has it, after its length.
fn message(value: &serde_json::Value) -> Vec<u8> {
    let body = wire::encode_json(value).unwrap();
    let mut payload = (body.len() as u32).to_be_bytes().to_vec();
    payload.extend(body);
    let mut frame = vec![0x82];
    if payload.len() < 126 {
        frame.push(payload.len() as u8);
    } else {
        frame.push(126);
        frame.extend((payload.len() as u16).to_be_bytes());
    }
    frame.extend(payload);
    frame
}

/// A client's frame read: its opcode and payload, unmasked.
fn client_frame(tls: &mut Tls) -> (u8, Vec<u8>) {
    let mut head = [0; 2];
    tls.read_exact(&mut head).unwrap();
    let length = match head[1] & 0x7f {
        126 => {
            let mut bytes = [0; 2];
            tls.read_exact(&mut bytes).unwrap();
            u16::from_be_bytes(bytes) as usize
        }
        length => length as usize,
    };
    let mut mask = [0; 4];
    tls.read_exact(&mut mask).unwrap();
    let mut payload = vec![0; length];
    tls.read_exact(&mut payload).unwrap();
    for (at, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask[at % 4];
    }
    (head[0] & 0x0f, payload)
}

fn target(port: u16, key: &DeviceKey) -> HttpsTarget {
    let _ = key;
    HttpsTarget {
        origin: format!("https://127.0.0.1:{port}"),
        workspace_id: HOME.into(),
        device_id: DEVICE.into(),
        tls_key_pin: PIN.into(),
        tls_certificate: Some(URL_SAFE_NO_PAD.encode(CERTIFICATE)),
        relays: None,
    }
}

/// The workspace: it answers the device's challenge, takes its proof as the WebSocket's, says who it took the
/// connection for and that it's ready, pings, and tells the test what it heard.
fn challenged(listener: &TcpListener) -> serde_json::Value {
    let mut tls = accept(listener);
    let (lines, body) = request(&mut tls);
    assert_eq!(lines[0], "POST /v1/connections/challenge HTTP/1.1");
    let challenge = serde_json::json!({
        "protocol": 1, "homeId": HOME, "deviceId": DEVICE, "apiVersion": API_VERSION,
        "nonce": "n".repeat(43), "expiresAt": 1_900_000_000_000_i64,
    });
    answer_json(&mut tls, &challenge);
    tls.conn.send_close_notify();
    tls.flush().unwrap();
    serde_json::from_slice(&body).unwrap()
}

/// Answers one request, as it was asked: what it was sent, and its Authorization.
fn answers(
    listener: &TcpListener,
    asked: &str,
    answer: &serde_json::Value,
) -> (serde_json::Value, Option<String>) {
    let mut tls = accept(listener);
    let (lines, body) = request(&mut tls);
    assert_eq!(lines[0], asked);
    answer_json(&mut tls, answer);
    tls.conn.send_close_notify();
    tls.flush().unwrap();
    (
        serde_json::from_slice(&body).unwrap_or_default(),
        header(&lines, "authorization").map(str::to_owned),
    )
}

fn workspace(listener: TcpListener, heard: mpsc::Sender<(serde_json::Value, String, Vec<u8>)>) {
    let asked = challenged(&listener);
    let mut tls = accept(&listener);
    let (lines, _) = request(&mut tls);
    assert_eq!(lines[0], "GET /v1/api HTTP/1.1");
    let authorization = header(&lines, "authorization").unwrap().to_owned();
    let key = header(&lines, "sec-websocket-key").unwrap();
    let accept = STANDARD.encode(
        ring::digest::digest(
            &ring::digest::SHA1_FOR_LEGACY_USE_ONLY,
            format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
        )
        .as_ref(),
    );
    write!(tls, "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n").unwrap();
    let identity = serde_json::json!({
        "workspaceId": HOME, "actorId": format!("act_{}", "3".repeat(32)), "deviceId": DEVICE, "role": "socket",
    });
    tls.write_all(&message(&serde_json::json!({ "type": "Authenticated", "identity": identity, "apiVersion": API_VERSION }))).unwrap();
    tls.write_all(&message(&serde_json::json!([0]))).unwrap();
    // A ping, which the client answers.
    tls.write_all(&[0x89, 4, b'b', b'e', b'a', b't']).unwrap();
    tls.flush().unwrap();
    let (opcode, pong) = client_frame(&mut tls);
    assert_eq!(opcode, 10);
    heard.send((asked, authorization, pong)).unwrap();
}

#[test]
fn signs_in_as_the_device_over_pinned_tls_and_reads_the_sockets_messages_as_the_stream() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (heard, hearing) = mpsc::channel();
    let serving = std::thread::spawn(move || workspace(listener, heard));
    let key = DeviceKey::create().unwrap();
    let (_connection, driver, identity) = block_on(https::open(&target(port, &key), &key)).unwrap();
    let driving = std::thread::spawn(move || block_on(driver));
    assert_eq!(identity.workspace_id, HOME);
    assert_eq!(identity.device_id, DEVICE);
    assert_eq!(identity.role, ClientRole::Socket);
    let (asked, authorization, pong) = hearing.recv().unwrap();
    assert_eq!(
        asked,
        serde_json::json!({ "homeId": HOME, "deviceId": DEVICE })
    );
    assert_eq!(pong, b"beat");
    let proof = authorization.strip_prefix("Althar-Device ").unwrap();
    let proof: serde_json::Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(proof).unwrap()).unwrap();
    let challenge = ClientChallenge::read(proof["challenge"].clone()).unwrap();
    assert!(verify(
        &key.public_key,
        &challenge.message(),
        proof["signature"].as_str().unwrap()
    ));
    serving.join().unwrap();
    drop(_connection);
    let _ = driving.join();
}

#[test]
fn refuses_a_workspace_whose_key_isnt_the_one_its_pairing_pinned() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        // It may never get as far as a request: the client refuses the handshake.
        let tcp = listener.accept();
        drop(tcp);
    });
    let key = DeviceKey::create().unwrap();
    let mut pinned_elsewhere = target(port, &key);
    pinned_elsewhere.tls_key_pin = "00".repeat(32);
    let refused = block_on(https::open(&pinned_elsewhere, &key))
        .err()
        .expect("refused");
    assert_eq!(
        refused.reason, "InvalidConnection",
        "the certificate kept doesn't match the pin: pair again"
    );
    let mut certificate_elsewhere = target(port, &key);
    certificate_elsewhere.tls_certificate = None;
    let refused = block_on(https::open(&certificate_elsewhere, &key))
        .err()
        .expect("refused");
    assert_eq!(refused.reason, "InvalidConnection");
}

#[test]
fn pins_a_certificates_key_as_the_workspace_does_and_reads_a_pairing_code() {
    assert_eq!(key_pin(CERTIFICATE).as_deref(), Some(PIN));
    let code = serde_json::json!({
        "protocol": 1, "homeId": HOME, "apiVersion": API_VERSION, "origin": "https://my-vps.test:6769",
        "tlsKeyPin": PIN, "tlsCertificate": URL_SAFE_NO_PAD.encode(CERTIFICATE), "token": "t".repeat(43),
        "expiresAt": 1_900_000_000_000_i64, "relays": ["h-1.eu.relay.althar.ai"],
    });
    let encoded = URL_SAFE_NO_PAD.encode(code.to_string());
    let read = decode_pairing_code(&format!("  althar-pairing1.{encoded}\n")).unwrap();
    assert_eq!(read.workspace_id, HOME);
    // As a link, the code after its #.
    let linked = decode_pairing_code(&format!("https://althar.ai/pair#1.{encoded}")).unwrap();
    assert_eq!(linked, read);
    let mut other = code.clone();
    other["tlsKeyPin"] = serde_json::json!("00".repeat(32));
    let refused = decode_pairing_code(&format!(
        "althar-pairing1.{}",
        URL_SAFE_NO_PAD.encode(other.to_string())
    ));
    assert_eq!(refused.err().unwrap().reason, "InvalidConnection");
    let mut newer = code.clone();
    newer["apiVersion"] = serde_json::json!(API_VERSION + 1);
    let refused = decode_pairing_code(&format!(
        "althar-pairing1.{}",
        URL_SAFE_NO_PAD.encode(newer.to_string())
    ));
    assert_eq!(refused.err().unwrap().reason, "ApiVersionMismatch");
    assert!(decode_pairing_code("not a code").is_err());
    assert_eq!(
        relay_nodes("h-1.eu.relay.althar.ai").host,
        "eu.relay.althar.ai"
    );
}

#[test]
fn prepares_a_security_keys_enrollment_with_the_devices_proof() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let serving = std::thread::spawn(move || {
        challenged(&listener);
        let path = format!("/enroll-approval-key#{}", "k".repeat(43));
        answers(
            &listener,
            "POST /v1/approval-keys HTTP/1.1",
            &serde_json::json!({ "path": path }),
        )
    });
    let key = DeviceKey::create().unwrap();
    let url = block_on(https::prepare_approval_key_enrollment(
        &target(port, &key),
        &key,
    ))
    .unwrap();
    assert_eq!(
        url,
        format!(
            "https://127.0.0.1:{port}/enroll-approval-key#{}",
            "k".repeat(43)
        )
    );
    let (_, authorization) = serving.join().unwrap();
    assert!(authorization.unwrap().starts_with("Althar-Device "));
}

#[test]
fn prepares_a_permissions_confirmation_and_waits_for_the_persons_answer() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let code = "c".repeat(43);
    let path = format!("/approve-permission#{code}");
    let serving = std::thread::spawn(move || {
        challenged(&listener);
        let (action, _) = answers(
            &listener,
            "POST /v1/permission-approvals HTTP/1.1",
            &serde_json::json!({ "path": path }),
        );
        let result = "POST /v1/permission-approvals/result HTTP/1.1";
        let (first, _) = answers(
            &listener,
            result,
            &serde_json::json!({ "state": "pending" }),
        );
        answers(
            &listener,
            result,
            &serde_json::json!({ "state": "accepted" }),
        );
        (action, first)
    });
    let key = DeviceKey::create().unwrap();
    let action = serde_json::json!({ "requestId": "req_1", "decision": "allow" });
    let workspace = target(port, &key);
    let (url, given) = block_on(https::prepare_permission_approval(
        &workspace, &key, &action,
    ))
    .unwrap();
    assert!(url.ends_with(&format!("/approve-permission#{code}")));
    assert_eq!(given, code);
    block_on(https::approval_answered(&workspace, &given)).unwrap();
    let (sent, asked) = serving.join().unwrap();
    assert_eq!(sent, action);
    assert_eq!(asked, serde_json::json!({ "code": code }));
}

#[test]
fn dials_through_a_relay_name_where_the_workspaces_own_address_doesnt_answer() {
    // Its own address refuses at once; its relay name's nodes are this test's workspace.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let own = closed.local_addr().unwrap().port();
    drop(closed);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let relay = listener.local_addr().unwrap().port();
    let (heard, hearing) = mpsc::channel();
    let serving = std::thread::spawn(move || workspace(listener, heard));
    let key = DeviceKey::create().unwrap();
    let mut relayed = target(own, &key);
    relayed.relays = Some(vec!["w-1.test.relay.example".into()]);
    let nodes = |name: &str| {
        assert_eq!(name, "w-1.test.relay.example");
        Dial {
            host: "127.0.0.1".into(),
            port: relay,
        }
    };
    let (connection, driver, identity) =
        block_on(https::open_with(&relayed, &key, &nodes)).unwrap();
    let driving = std::thread::spawn(move || block_on(driver));
    assert_eq!(identity.device_id, DEVICE);
    hearing.recv().unwrap();
    serving.join().unwrap();
    drop(connection);
    let _ = driving.join();
}
