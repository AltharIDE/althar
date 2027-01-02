//! Making a computer a worker (apps/host/src/setup/workerSetup.ts): its release, a key of its own which never leaves it, what
//! its workspace gave it once it signed that key, and its services; and a code's way to the same, asking the workspace itself.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use althar_kit::clock::{Clock as _, SystemClock};
use althar_kit::files::create_private;
use althar_rt_reach::certificates::{Served, der_of, issued_by, new_key, public_key_of};
use althar_rt_reach::encoded::{base64url, bytes, is_id};
use althar_rt_workers::authority::SERVER_NAME;
use althar_rt_workers::codes::Code;
use bytes::Bytes;
use http_body_util::{BodyExt as _, Full, Limited};
use hyper_util::rt::TokioIo;
use regex::Regex;
use serde_json::{Value, json};

use super::reach::{
    Gone, Identity, Reached, Tried, joined_words, own_network, parts, reach_workspace, secure,
    trusting, unreachable_words,
};
use super::units::SERVICE;
use super::{Failed, Line, Worker, invalid, is_worker};
use crate::config::error::HostError;

/// The most addresses an enrollment keeps.
const MOST_ADDRESSES: usize = 16;
/// How long an address a code names has to answer.
const ENROLLS_WITHIN: Duration = Duration::from_secs(8);
/// The most a workspace answers an enrollment with.
const MOST_ANSWER: usize = 1024 * 1024;

fn is_address(text: &str) -> bool {
    let plain = |byte: u8| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b':' | b'[' | b']' | b'_' | b'-')
    };
    (1..=270).contains(&text.len()) && text.bytes().all(plain)
}

/// A workspace's name for its workers at a relay: `w-<32 hex>.<region>.<domain>`.
fn is_relay_name(text: &str) -> bool {
    static NAME: LazyLock<Option<Regex>> = LazyLock::new(|| {
        let label = "[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?";
        let name = format!(r"^w-[0-9a-f]{{32}}\.[a-z]{{2,8}}\.{label}(?:\.{label})+$");
        Regex::new(&name).ok()
    });
    text.len() <= 253 && NAME.as_ref().is_some_and(|name| name.is_match(text))
}

/// What a workspace gives a worker. As a desktop of any release hands it: its workspace's id under the key it had before,
/// `homeId`.
struct Grant {
    workspace_id: String,
    worker_id: String,
    authority: String,
    certificate: String,
    server_name: String,
    addresses: Vec<String>,
    /// The workspace's names for its workers at Althar's relay, where its relay was on as it signed this worker.
    relays: Vec<String>,
}

impl Grant {
    fn of(value: &Value) -> Option<Self> {
        let text = |name: &str| value[name].as_str().map(str::to_owned);
        let texts = |value: &Value| -> Option<Vec<String>> {
            let all = value.as_array()?.iter();
            all.map(|one| one.as_str().map(str::to_owned)).collect()
        };
        let is_name = |text: &String| {
            (1..=253).contains(&text.len())
                && (text.bytes())
                    .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-'))
        };
        let relays = match value.get("relays") {
            None => Vec::new(),
            Some(relays) => texts(relays)?,
        };
        let relays =
            Some(relays).filter(|all| all.len() <= 8 && all.iter().all(|one| is_relay_name(one)));
        Some(Self {
            workspace_id: text("homeId").filter(|id| is_id(id, "home"))?,
            worker_id: text("workerId").filter(|id| is_worker(id))?,
            authority: text("authority")?,
            certificate: text("certificate")?,
            server_name: text("serverName").filter(is_name)?,
            addresses: texts(&value["addresses"])
                .filter(|all| !all.is_empty() && all.iter().all(|one| is_address(one)))?,
            relays: relays?,
        })
    }

    /// Whether its authority signed its certificate, for this key.
    fn is_for(&self, key: &str) -> bool {
        let signed = || {
            let certificate = der_of(self.certificate.as_bytes()).ok()?;
            let authority = der_of(self.authority.as_bytes()).ok()?;
            issued_by(&certificate, &authority).ok()
        };
        let served = Served {
            certificate: self.certificate.clone().into_bytes(),
            key: key.to_owned().into_bytes(),
            authority: None,
        };
        signed() == Some(true) && served.is_whole()
    }
}

/// What an enrollment keeps, line by line: its workspace, the worker it is, the name its workspace's certificate carries, then
/// each address it is reached at.
struct Enrolled {
    lines: Vec<String>,
    addresses: Vec<String>,
    identity: Option<Identity>,
}

fn each_once(addresses: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut once: Vec<String> = Vec::new();
    for address in addresses {
        if !once.contains(&address) {
            once.push(address);
        }
    }
    once
}

fn lines(all: &[String]) -> String {
    all.join("\n") + "\n"
}

impl Worker {
    fn key(&self) -> Result<Option<String>, Failed> {
        self.kept("worker.key", 4096)
    }

    /// Points the worker at a release it was just given, makes its key where it has none, and says its public key.
    pub(super) fn install(&self, release: &str) -> Result<(), Failed> {
        let release = std::path::absolute(release).unwrap_or_default();
        let name = release.file_name().unwrap_or_default().to_string_lossy();
        if release.parent() != Some(&*self.program) || !name.starts_with("bundle-") {
            return Err(invalid("Not a worker release."));
        }
        let worker = release.join("althar-worker");
        if !althar_agents::programs::installs::is_executable(&worker.to_string_lossy()) {
            let words = "This release carries no worker.";
            return Err(Failed::new("NoWorker", words));
        }
        self.private(&self.folder)?;
        self.point_at(&release)?;
        self.keep("release", &format!("{}\n", self.version))?;
        let unmade = |error: althar_rt_reach::certificates::CertificateError| {
            Failed::new("Failed", error.to_string())
        };
        if self.key()?.is_none() {
            let made = new_key().map_err(unmade)?;
            // Where another made one at once, that one stands.
            create_private(&self.folder.join("worker.key"), made.as_bytes())
                .map_err(HostError::from)?;
        }
        let public = public_key_of(&self.key()?.unwrap_or_default()).map_err(unmade)?;
        let line = Line::state("key", "done").with("publicKey", base64url(&public));
        self.out.line(line.with("release", &self.version));
        Ok(())
    }

    /// What the workspace gave, written to the worker's folder; its agents and services set up and started.
    pub(super) async fn enroll(&self, grant: &Value, first: &[String]) -> Result<(), Failed> {
        let grant = Grant::of(grant);
        let grant = grant.ok_or_else(|| invalid("That isn’t what a workspace gives a worker."))?;
        let none = || Failed::new("NoKey", "Set the worker up again: it has no key yet.");
        let key = self.key()?.ok_or_else(none)?;
        if !grant.is_for(&key) {
            let words = "The workspace signed another key than this worker’s.";
            return Err(Failed::new("WrongKey", words));
        }
        self.is_setting_up("start");
        // Enrolled before, with another workspace or as another worker: what it kept of that one's runs stays apart, under its
        // name.
        if let Some(before) = self.kept("enrollment", 16_384)? {
            let mut before = before.split('\n');
            let (workspace, worker) = (before.next(), before.next());
            if workspace != Some(&grant.workspace_id) || worker != Some(&grant.worker_id) {
                let apart = format!("journal-{}", worker.unwrap_or("before"));
                let (journal, apart) = (self.folder.join("journal"), self.folder.join(apart));
                let _ = std::fs::rename(journal, apart);
            }
        }
        self.keep("home-ca.pem", &grant.authority)?;
        self.keep("worker.pem", &grant.certificate)?;
        let who = [
            grant.workspace_id,
            grant.worker_id.clone(),
            grant.server_name,
        ];
        let addresses = each_once(first.iter().cloned().chain(grant.addresses));
        self.keep("enrollment", &lines(&[&who[..], &addresses].concat()))?;
        // Its workspace's names at the relay, as its heartbeats would say them: where none of its addresses answers, its first
        // connection goes there.
        if !grant.relays.is_empty() {
            self.keep("relays", &lines(&grant.relays))?;
        }
        self.private(&self.folder.join("journal"))?;
        self.private(&self.folder.join("workspaces"))?;
        self.write_agents()?;
        self.link_shipped()?;
        let agents = self.check_agents().await?;
        self.write_units()?;
        self.drop_timer().await;
        self.systemctl(&["daemon-reload"]).await?;
        self.systemctl(&["enable", SERVICE]).await?;
        self.systemctl(&["restart", SERVICE]).await?;
        let line = Line::state("start", "done").with("workerId", grant.worker_id);
        self.out.line(line.with("agents", agents));
        // A test run, so what would fail a task fails here: the sandbox started, and each signed-in agent started once.
        if let Err(error) = self.check(&[]).await {
            let line = Line::state("check", "failed").with("code", "Failed");
            self.out.line(line.with("message", error.message));
        }
        Ok(())
    }

    fn enrolled(&self) -> Result<Enrolled, Failed> {
        let kept = self.kept("enrollment", 16_384)?.unwrap_or_default();
        let lines: Vec<String> = kept.split('\n').map(str::to_owned).collect();
        let of =
            |name| -> Result<_, Failed> { Ok(self.kept(name, 65_536)?.map(String::into_bytes)) };
        let (authority, certificate, key) =
            (of("home-ca.pem")?, of("worker.pem")?, of("worker.key")?);
        let server_name = lines.get(2).filter(|name| !name.is_empty()).cloned();
        let identity = || {
            Some(Identity {
                authority: authority?,
                certificate: certificate?,
                key: key?,
                server_name: server_name?,
            })
        };
        let addresses = lines.iter().skip(3).filter(|line| !line.is_empty());
        Ok(Enrolled {
            addresses: addresses.cloned().collect(),
            identity: identity(),
            lines,
        })
    }

    /// Whether its workspace takes it at each address its enrollment names, and its own network. `add`: the addresses its
    /// workspace has now, put first where it lacks them; the worker tries them as it tries its workspace next, and its service is
    /// started where it isn't running. One running isn't started again: it may hold runs it kept going.
    pub(super) async fn reach(&self, add: &[String], expected: Option<&str>) -> Result<(), Failed> {
        let enrolled = self.enrolled()?;
        if enrolled.addresses.is_empty() {
            let words = "This worker isn’t enrolled with a workspace yet.";
            return Err(Failed::new("NotEnrolled", words).at("reach"));
        }
        // Asked about one worker, and enrolled as another since: nothing tried, written or started.
        if expected
            .is_some_and(|expected| enrolled.lines.get(1).map(String::as_str) != Some(expected))
        {
            let words =
                "This computer is enrolled as another worker now, as with another workspace.";
            return Err(Failed::new("OtherEnrollment", words).at("reach"));
        }
        let given = add.iter().filter(|one| is_address(one)).cloned();
        let mut addresses = each_once(given.chain(enrolled.addresses.iter().cloned()));
        addresses.truncate(MOST_ADDRESSES);
        let refreshed = addresses
            .iter()
            .any(|one| !enrolled.addresses.contains(one));
        if refreshed {
            let who = &enrolled.lines[..3];
            self.keep("enrollment", &lines(&[who, &addresses].concat()))?;
            let _ = self.systemctl(&["start", SERVICE]).await;
        }
        let tried = reach_workspace(&addresses, enrolled.identity.as_ref()).await;
        let line = Line::state("reach", "done").with("tried", tried);
        let line = line.with("own", own_network());
        self.out
            .line(line.maybe("refreshed", refreshed.then_some(true)));
        Ok(())
    }

    /// Asks the workspace, at one of its addresses, to sign this worker's key: what it answers.
    async fn ask(
        &self,
        address: &str,
        authority: &[u8],
        body: &Value,
    ) -> Result<(u16, Value), Gone> {
        let other = || Gone(Reached::Failed, None);
        let at = parts(address).ok_or_else(other)?;
        let config = Arc::new(trusting(authority, None).ok_or_else(other)?);
        let stream = secure(at, (&config, SERVER_NAME), ENROLLS_WITHIN).await?;
        let asked = async {
            let (mut sender, connection) =
                hyper::client::conn::http1::handshake(TokioIo::new(stream))
                    .await
                    .ok()?;
            let host = address.trim_end_matches(":443");
            let request = hyper::Request::post("/v1/workers/enroll")
                .header("host", host)
                .header("content-type", "application/json");
            let request = request
                .body(Full::new(Bytes::from(body.to_string())))
                .ok()?;
            let answer = async {
                let answer = sender.send_request(request).await.ok()?;
                let status = answer.status().as_u16();
                let body = Limited::new(answer.into_body(), MOST_ANSWER)
                    .collect()
                    .await;
                let body = serde_json::from_slice(&body.ok()?.to_bytes()).ok()?;
                Some((status, body))
            };
            let connection = async {
                let _ = connection.await;
                std::future::pending().await
            };
            tokio::select! {
                answer = answer => answer,
                never = connection => never,
            }
        };
        match tokio::time::timeout(ENROLLS_WITHIN, asked).await {
            Ok(answer) => answer.ok_or_else(other),
            Err(_) => Err(Gone(Reached::NoAnswer, None)),
        }
    }

    /// A code's way to a grant: asks the workspace at each address it gave, trusting only the authority it carries.
    pub(super) async fn join(&self, code: &str, name: &str) -> Result<(), Failed> {
        let none = || invalid("That isn’t a worker code. Copy it again from Settings › Computers.");
        let read = Code::read(code).ok_or_else(none)?;
        if read.expires_at <= SystemClock.now_millis() {
            let words = "That code expired. Make a new one in Settings › Computers.";
            return Err(Failed::new("Expired", words));
        }
        let authority = pem_of(&bytes(&read.authority).ok_or_else(none)?);
        let none = || Failed::new("NoKey", "Install the worker first.");
        let key = self.key()?.ok_or_else(none)?;
        let public =
            public_key_of(&key).map_err(|error| Failed::new("Failed", error.to_string()))?;
        let body = json!({ "token": read.token, "publicKey": base64url(&public), "name": name });
        self.is_setting_up("enroll");
        // What each address gave back, for the words where none takes the worker; and one that answered, where any did.
        let mut tried: Vec<Tried> = Vec::new();
        let mut answered = None;
        for address in &read.addresses {
            let asked = self.ask(address, authority.as_bytes(), &body).await;
            let (status, body) = match asked {
                Ok(answer) => answer,
                Err(gone) => {
                    tried.push(Tried {
                        address: address.clone(),
                        result: gone.plainly(),
                        detail: None,
                    });
                    continue;
                }
            };
            if status != 200 {
                let words = body["message"].as_str();
                let words = words.unwrap_or("The workspace refused this worker.");
                return Err(Failed::new("Refused", words));
            }
            self.out.line(Line::state("enroll", "done"));
            // The address that answered goes first: the workspace was there.
            let host = address.rsplit_once(':').map_or("", |(host, _)| host);
            let port = body["port"].as_u64().map(|port| port.to_string());
            let first = format!("{host}:{}", port.unwrap_or_default());
            if self.enroll(&body, &[first]).await.is_err() {
                answered.get_or_insert_with(|| address.clone());
                tried.push(Tried {
                    address: address.clone(),
                    result: Reached::Answered,
                    detail: None,
                });
                continue;
            }
            // Enrolled at its workspace's enrollment port, which isn't the one its worker connects on: that one is tried as its
            // own connection is, so a workspace whose firewall lets one through and not the other is said here.
            let joined = self.enrolled()?;
            let joined = reach_workspace(&joined.addresses, joined.identity.as_ref()).await;
            if !joined.iter().any(|one| one.result == Reached::Answered) {
                let words = joined_words(&joined, &own_network());
                return Err(Failed::new("JoinedUnreachable", words).at("connect"));
            }
            self.out.line(Line::state("connect", "done"));
            return Ok(());
        }
        let words = match answered {
            Some(address) => format!(
                "The workspace answered at {address}, but this worker couldn’t join with what it said. Make a new code in Settings › Computers, then run its line."
            ),
            None => unreachable_words(&tried, &own_network()),
        };
        Err(Failed::new("Unreachable", words))
    }
}

/// A certificate's DER as PEM.
fn pem_of(der: &[u8]) -> String {
    use base64::Engine as _;
    let text = base64::engine::general_purpose::STANDARD.encode(der);
    let lines: Vec<&str> = (0..text.len())
        .step_by(64)
        .map(|at| &text[at..text.len().min(at + 64)])
        .collect();
    format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
        lines.join("\n")
    )
}
