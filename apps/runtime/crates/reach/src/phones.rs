//! Letting phones in to this computer's workspace (apps/desktop/src/runtime/phones.ts; Settings › Computers): its HTTPS
//! listener on its own name on the local network, with a certificate it makes itself. A phone checks its key's pin, so the
//! key is made once and kept. At a name that isn't .local the computer is its own certificate authority, made once and kept
//! beside the key, and the certificate it signs is short-lived, as iOS asks there, and made again months before it ends.
//! Whether phones are let in is kept too, so it holds across restarts.
//!
//! Both are kept as the TypeScript runtime keeps them, so a phone paired with either comes back to the other.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::Scope;
use althar_kit::errors::{ErrorCode, PhonesRefusedWhy};
use althar_kit::files::{read_private, write_private};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::certificates::{
    CertificateError, Certified, Lasting, Served, authority_signed, der_of, holds, issued_by,
    new_authority, self_signed,
};
use crate::network::{Listens, NetworkListener, NetworkOptions, NotListening};
use crate::relay::here::RelayHere;
use crate::{ReachError, refused};

/// The port phones reach this computer on, unless it is named.
pub const PHONE_PORT: u16 = 6769;
const SETTING: &str = "phones.json";
const TLS: &str = "phones-tls.json";
/// The most either file holds.
const MOST_KEPT: usize = 64 * 1024;

const DAY: i64 = 24 * 60 * 60_000;
/// A certificate is made again once it ends within this: months ahead, so one a phone last saw is still good meanwhile.
const RENEW_WITHIN: i64 = 120 * DAY;
/// How long iOS lets any server's certificate last, at a name that isn't .local.
const IOS_MOST: i64 = 825 * DAY;
/// How often it is looked whether the certificate is due.
const LOOKS_EVERY: Duration = Duration::from_secs(12 * 60 * 60);
/// How many earlier names a certificate keeps naming.
const NAMES_KEPT: usize = 8;

fn failed(why: PhonesRefusedWhy) -> ReachError {
    refused("PhonesCantReach", ErrorCode::PhonesRefused { why })
}

/// Where phones reach this computer, as its environment names it: a test names its own, as a .local name may not resolve
/// where it runs, and the port may be taken.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PhonesGiven {
    /// `ALTHAR_PHONE_HOST`.
    pub host: Option<String>,
    /// `ALTHAR_PHONE_PORT`.
    pub port: Option<u16>,
}

/// The name this computer has on the local network, from what it calls itself: `studio-mac.local`.
pub fn local_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let bare = [".local.", ".local"]
        .iter()
        .find_map(|ending| lower.strip_suffix(ending));
    let bare: String = (bare.unwrap_or(&lower).encode_utf16())
        .map(|unit| {
            char::from_u32(unit.into())
                .filter(char::is_ascii_alphanumeric)
                .unwrap_or('-')
        })
        .collect();
    let bare = bare.trim_matches('-');
    format!("{}.local", if bare.is_empty() { "althar" } else { bare })
}

/// The name Bonjour publishes for this Mac, which is what a phone on the Wi-Fi resolves: the configured hostname may be
/// another name entirely. Elsewhere, or where it can't be read, the hostname.
async fn own_name() -> String {
    #[cfg(target_os = "macos")]
    {
        let asked = tokio::process::Command::new("/usr/sbin/scutil")
            .args(["--get", "LocalHostName"])
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output();
        if let Ok(Ok(said)) = tokio::time::timeout(Duration::from_secs(2), asked).await {
            let name = String::from_utf8_lossy(&said.stdout).trim().to_owned();
            if said.status.success() && !name.is_empty() {
                return name;
            }
        }
    }
    althar_kit::machine::name::name()
}

/// Whether a name is one iOS asks nothing of a certificate's length at.
fn local_only(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".local")
}

/// The certificate and key phones reach the workspace with, as they are kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptTls {
    /// The name it was made for.
    pub name: String,
    pub own: Certified,
    /// The workspace's own authority for phones, once a name that isn't .local asked for it: kept from then on, whatever the
    /// name, so a client that took it as its root still connects.
    pub authority: Option<Certified>,
    /// Names it was made for before, at names that aren't .local, newest first: the authority's certificate still names them.
    pub names: Vec<String>,
}

impl KeptTls {
    fn read(kept: &Value) -> Option<Self> {
        let text = |of: &Value, name: &str| of[name].as_str().map(str::to_owned);
        let certified = |of: &Value| {
            Some(Certified {
                certificate: text(of, "certificate")?,
                key: text(of, "key")?,
            })
        };
        let names = kept["names"].as_array().map(|names| {
            let names: Option<Vec<_>> = names.iter().map(|name| name.as_str()).collect();
            let names = names.unwrap_or_default().into_iter().take(NAMES_KEPT);
            names.map(str::to_owned).collect()
        });
        Some(Self {
            name: text(kept, "name")?,
            own: certified(kept)?,
            authority: certified(&kept["authority"]),
            names: names.unwrap_or_default(),
        })
    }

    fn text(&self) -> String {
        let mut kept = json!({
            "name": self.name,
            "certificate": self.own.certificate,
            "key": self.own.key,
        });
        if let Some(authority) = &self.authority {
            kept["authority"] =
                json!({ "certificate": authority.certificate, "key": authority.key });
        }
        if !self.names.is_empty() {
            kept["names"] = self.names.clone().into();
        }
        kept.to_string()
    }

    /// Whether the authority kept signed the certificate.
    fn by_its_authority(&self) -> bool {
        self.authority.as_ref().is_some_and(|authority| {
            let own = der_of(self.own.certificate.as_bytes());
            let authority = der_of(authority.certificate.as_bytes());
            own.and_then(|own| issued_by(&own, &authority?))
                .unwrap_or(false)
        })
    }

    /// Whether it is made again: for another name; once it ends within [`RENEW_WITHIN`]; or, at a name that isn't .local, where
    /// it lasts longer than iOS lets one there, or isn't the kept authority's.
    ///
    /// At a .local name it lasts into 2049: iOS asks nothing of its length there, and a client released before the workspace's
    /// authority trusts the certificate it paired with by its bytes, so one made again would turn it away.
    pub fn is_due(&self, name: &str, now: i64) -> bool {
        if self.name != name {
            return true;
        }
        let own = der_of(self.own.certificate.as_bytes());
        let Ok((from, to)) = own.and_then(|own| holds(&own)) else {
            return true;
        };
        to - now <= RENEW_WITHIN
            || (!local_only(name) && (to - from > IOS_MOST || !self.by_its_authority()))
    }

    /// The certificate for `name`, made of what was kept, or anew: the key always the one there was.
    fn made(was: Option<Self>, name: &str, now: i64) -> Result<Self, CertificateError> {
        let title = format!("Althar on {name}");
        let mut names: Vec<String> = Vec::new();
        for earlier in was
            .iter()
            .flat_map(|was| std::iter::once(&was.name).chain(&was.names))
        {
            if earlier != name && !local_only(earlier) && !names.contains(earlier) {
                names.push(earlier.clone());
            }
        }
        names.truncate(NAMES_KEPT);
        let key = was.as_ref().map(|was| was.own.key.as_str());
        let mut authority = was.as_ref().and_then(|was| was.authority.clone());
        let mut hosts = vec![name.to_owned()];
        let own = if local_only(name) && authority.is_none() {
            hosts.push("localhost".to_owned());
            self_signed(&title, &hosts, now, key)?
        } else {
            hosts.extend(names.iter().cloned());
            hosts.push("localhost".to_owned());
            let lasting = if local_only(name) {
                Lasting::Long
            } else {
                Lasting::Short
            };
            let by = match authority.take() {
                Some(kept) => kept,
                None => new_authority("Althar workspace clients", now)?,
            };
            let own = authority_signed(&title, &hosts, now, &by, key, lasting)?;
            authority = Some(by);
            own
        };
        Ok(Self {
            name: name.to_owned(),
            own,
            authority,
            names,
        })
    }

    /// What is served of it, and the authority a pairing code carries, where it signed the certificate: one kept from a name
    /// that wasn't .local, beside a .local one's own certificate, is no root of it.
    pub fn served(&self) -> Served {
        let authority = self.authority.as_ref().filter(|_| self.by_its_authority());
        Served {
            certificate: self.own.certificate.clone().into_bytes(),
            key: self.own.key.clone().into_bytes(),
            authority: authority.map(|authority| authority.certificate.clone().into_bytes()),
        }
    }
}

/// Does work that waits on the disk off the threads that answer.
pub(crate) async fn on_disk<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    // Not background work: what asks waits for it.
    match tokio::task::spawn_blocking(work).await {
        Ok(done) => Some(done),
        Err(error) => {
            tracing::error!(%error, "What is kept for phones couldn't be looked at");
            None
        }
    }
}

pub(crate) async fn read_json(path: PathBuf) -> Option<Value> {
    on_disk(move || {
        let held = read_private(&path, MOST_KEPT).ok().flatten()?;
        serde_json::from_slice(&held).ok()
    })
    .await
    .flatten()
}

async fn keep(path: PathBuf, text: String, why: PhonesRefusedWhy) -> Result<(), ReachError> {
    let written = on_disk(move || write_private(&path, text.as_bytes())).await;
    match written {
        Some(Ok(())) => Ok(()),
        Some(Err(error)) => {
            tracing::warn!(%error, "What is kept for phones couldn't be written");
            Err(failed(why))
        }
        None => Err(failed(why)),
    }
}

/// The certificate and key phones pinned, at this computer's name now, for the listener and the relay's door alike.
pub struct PhonesTls {
    profile: PathBuf,
    given: PhonesGiven,
    clock: althar_kit::clock::SharedClock,
    /// One made at a time, so a listener that opens as it is looked at doesn't make two. Whether it was ever asked for.
    asked: Mutex<bool>,
}

impl PhonesTls {
    pub fn new(profile: &Path, given: PhonesGiven, clock: althar_kit::clock::SharedClock) -> Self {
        Self {
            profile: profile.to_owned(),
            given,
            clock,
            asked: Mutex::new(false),
        }
    }

    /// The certificate kept for this computer's name now, made where there is none or it is due.
    pub async fn here(&self) -> Result<KeptTls, ReachError> {
        let mut asked = self.asked.lock().await;
        *asked = true;
        let name = match &self.given.host {
            Some(host) => host.clone(),
            None => local_name(&own_name().await),
        };
        let path = self.profile.join(TLS);
        let was = read_json(path.clone())
            .await
            .as_ref()
            .and_then(KeptTls::read);
        let now = self.clock.now_millis();
        if let Some(was) = was.as_ref().filter(|was| !was.is_due(&name, now)) {
            return Ok(was.clone());
        }
        let next = on_disk(move || KeptTls::made(was, &name, now)).await;
        let next = match next {
            Some(Ok(next)) => next,
            Some(Err(error)) => {
                tracing::warn!(%error, "The certificate for phones couldn't be made");
                return Err(failed(PhonesRefusedWhy::Certificate));
            }
            None => return Err(failed(PhonesRefusedWhy::Certificate)),
        };
        keep(path, next.text(), PhonesRefusedWhy::Certificate).await?;
        Ok(next)
    }

    /// Whether anything serves it yet.
    async fn is_asked(&self) -> bool {
        *self.asked.lock().await
    }
}

/// The listener for phones, open, and what it was opened with.
struct Open {
    listener: NetworkListener,
    name: String,
    certificate: String,
}

#[derive(Default)]
struct State {
    open: Option<Open>,
    /// Whether phones are let in, as the person last set it: while they are, each look opens the listener where it isn't
    /// open, as after it couldn't open again at a new name.
    wanted: bool,
    /// Whether the runtime is ending: nothing opens it any more.
    ended: bool,
}

/// This computer's listener for phones, as the person switches it.
pub struct Phones {
    on: Listens,
    tls: Arc<PhonesTls>,
    version: String,
    scope: Scope,
    /// The switch and the certificate served one at a time, so neither opens a listener the other has just shut.
    state: Mutex<State>,
    /// What else serves the same certificate.
    relay: std::sync::OnceLock<RelayHere>,
}

impl Phones {
    /// Lets a window switch phones in and out of the workspace, and opens the listener at once where the person had let them in
    /// before.
    pub async fn begin(
        on: Listens,
        tls: Arc<PhonesTls>,
        version: String,
        scope: Scope,
    ) -> Arc<Self> {
        let setting = read_json(tls.profile.join(SETTING)).await;
        let was_on = setting.is_some_and(|setting| setting["on"] == true);
        let phones = Arc::new(Self {
            on,
            tls,
            version,
            scope,
            state: Mutex::default(),
            relay: std::sync::OnceLock::new(),
        });
        let switched = Arc::downgrade(&phones);
        let switch = move |on| {
            let phones = switched.upgrade();
            let switching: futures_util::future::BoxFuture<'static, _> = Box::pin(async move {
                match phones {
                    Some(phones) => phones.switch(on).await,
                    None => Err(failed(PhonesRefusedWhy::Unsaved)),
                }
            });
            switching
        };
        phones.on.pairings.switchable(Arc::new(switch), was_on);
        if was_on {
            let mut state = phones.state.lock().await;
            state.wanted = true;
            if let Err(error) = phones.start(&mut state).await {
                tracing::warn!(%error, "Phones couldn't be let in");
            }
        }
        phones
    }

    async fn start(&self, state: &mut State) -> Result<(), ReachError> {
        if state.open.is_some() || state.ended {
            return Ok(());
        }
        let kept = self.tls.here().await?;
        let port = self.tls.given.port.unwrap_or(PHONE_PORT);
        let options = NetworkOptions {
            origin: format!("https://{}:{port}", kept.name),
            address: SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)),
            served: kept.served(),
            version: self.version.clone(),
            // The administrator of a server installs keys, never a desktop's.
            confirmed_by: None,
        };
        let listener = NetworkListener::open(&self.on, &self.scope, options).await;
        let listener = listener.map_err(|error: NotListening| {
            tracing::warn!(%error, "The listener for phones didn't open");
            ReachError::PortTaken(port)
        })?;
        state.open = Some(Open {
            listener,
            name: kept.name,
            certificate: kept.own.certificate,
        });
        Ok(())
    }

    async fn close(state: &mut State) {
        if let Some(open) = state.open.take() {
            open.listener.close().await;
        }
    }

    /// Lets phones in or shuts them out, and keeps which.
    async fn switch(&self, on: bool) -> Result<(), ReachError> {
        let mut state = self.state.lock().await;
        let setting = self.tls.profile.join(SETTING);
        let kept = json!({ "on": on }).to_string();
        if !on {
            // Not wanted at once as they are shut out.
            state.wanted = false;
            Self::close(&mut state).await;
            return keep(setting, kept, PhonesRefusedWhy::ShutUnsaved).await;
        }
        let mut started = self.start(&mut state).await;
        if started.is_ok() {
            started = keep(setting, kept, PhonesRefusedWhy::Unsaved).await;
        }
        if started.is_err() {
            // Wanted only once let in, so one that couldn't open isn't opened later behind the person's back.
            Self::close(&mut state).await;
            return started;
        }
        state.wanted = true;
        Ok(())
    }

    /// Serves the certificate made again: at once where it is for the same name, connections open keeping theirs; one for a new
    /// name opens the listener again at it, while phones are still wanted.
    async fn serves(&self, current: &KeptTls) -> Result<(), ReachError> {
        let mut state = self.state.lock().await;
        if !state.wanted {
            return Ok(());
        }
        match &mut state.open {
            None => {}
            Some(open) if open.name != current.name => Self::close(&mut state).await,
            Some(open) if open.certificate == current.own.certificate => return Ok(()),
            Some(open) => {
                let served = open.listener.use_certificate(&current.served());
                served.map_err(|error| {
                    tracing::warn!(%error, "Phones aren't served the certificate made again");
                    failed(PhonesRefusedWhy::Certificate)
                })?;
                open.certificate.clone_from(&current.own.certificate);
                return Ok(());
            }
        }
        self.start(&mut state).await
    }

    /// Gives the relay's door each certificate made again too.
    pub fn beside(&self, relay: RelayHere) {
        // Once, as the runtime starts.
        let _ = self.relay.set(relay);
    }

    /// Looks whether the certificate is due every so often, and gives it to what serves it.
    pub fn keeps_its_certificate(self: &Arc<Self>) {
        let phones = self.clone();
        let every = self.on.background.clone();
        every.run("Phones.certificate", &self.scope, |looping| async move {
            loop {
                looping.sleep(LOOKS_EVERY).await;
                looping
                    .round(async {
                        // Until something serves it, it is made afresh as that opens.
                        if !phones.tls.is_asked().await {
                            return;
                        }
                        let looked = match phones.tls.here().await {
                            Ok(current) => {
                                let served = phones.serves(&current).await;
                                if let Some(relay) = phones.relay.get() {
                                    relay.serves(&current).await;
                                }
                                served
                            }
                            Err(error) => Err(error),
                        };
                        if let Err(error) = looked {
                            tracing::warn!(%error, "The certificate for phones couldn't be made again");
                        }
                    })
                    .await;
            }
        });
    }

    /// Shuts the listener as the runtime ends, whether phones are let in kept as it is.
    pub async fn end(&self) {
        let mut state = self.state.lock().await;
        state.ended = true;
        Self::close(&mut state).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_796_115_600_000;

    #[test]
    fn a_computers_name_is_one_a_phone_resolves() {
        for (name, local) in [
            ("Studio-Mac.local", "studio-mac.local"),
            ("Studio Mac.LOCAL.", "studio-mac.local"),
            ("studio.example.com", "studio-example-com.local"),
            ("--é--", "althar.local"),
            ("", "althar.local"),
        ] {
            assert_eq!(local_name(name), local, "{name}");
        }
    }

    #[test]
    fn a_certificate_is_made_again_when_it_is_due_and_never_its_key() {
        let local = KeptTls::made(None, "mac.local", NOW).unwrap();
        assert!(local.authority.is_none() && !local.is_due("mac.local", NOW + 5_000 * DAY));
        assert!(local.is_due("mac.example.com", NOW));
        let named = KeptTls::made(Some(local.clone()), "mac.example.com", NOW).unwrap();
        assert_eq!(named.own.key, local.own.key);
        assert!(named.names.is_empty() && named.served().authority.is_some());
        assert!(!named.is_due("mac.example.com", NOW + 275 * DAY));
        assert!(named.is_due("mac.example.com", NOW + 276 * DAY));
        // Back at a .local name, its authority signs it, naming the name before.
        let back = KeptTls::made(Some(named.clone()), "mac.local", NOW).unwrap();
        assert_eq!(back.authority, named.authority);
        assert_eq!(back.names, ["mac.example.com"]);
        assert!(back.served().authority.is_some() && !back.is_due("mac.local", NOW));
        // An authority that signed nothing here is no root of it.
        let beside = KeptTls {
            authority: named.authority.clone(),
            ..local
        };
        assert!(beside.served().authority.is_none());
        assert_eq!(
            KeptTls::read(&serde_json::from_str(&back.text()).unwrap()),
            Some(back)
        );
    }
}
