//! The key a Flatpak's secrets are sealed with (`v12`): made from the secret the desktop's Secret portal keeps for the app
//! alone, as Chromium makes it (components/os_crypt/async/browser/secret_portal_key_provider.cc). The portal may ask the
//! person to unlock their keyring, so it is waited for as long as they take; but a keyring's service that is there and
//! doesn't answer a question no person is asked is given up on, as it would never answer the portal either.

use std::collections::HashMap;
use std::fs::File;
use std::os::fd::OwnedFd;
use std::time::Duration;

use futures_lite::{AsyncReadExt as _, StreamExt as _, future};
use zbus::message::Type;
use zbus::{Connection, Fd, MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Variant};

use super::oscrypt;
use super::sealing::Failure;
use crate::attention::bus::request_path;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const SECRET: &str = "org.freedesktop.portal.Secret";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SERVICE: &str = "org.freedesktop.secrets";
const SERVICE_PATH: &str = "/org/freedesktop/secrets";
/// How long the keyring's service has to say what it holds.
const PROBE: Duration = Duration::from_secs(3);

/// The app's key, or why there is none. Blocking, while the person may be asked to unlock their keyring.
pub fn key() -> Result<[u8; 32], Failure> {
    let secret = zbus::block_on(secret()).map_err(Failure::NoPortalKey)?;
    if secret.is_empty() {
        return Err(Failure::NoPortalKey("the portal's secret is empty".into()));
    }
    Ok(oscrypt::portal_key(&secret))
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

async fn secret() -> Result<Vec<u8>, String> {
    let bus = Connection::session().await.map_err(text)?;
    answers(&bus).await?;
    let (reads, writes) = std::io::pipe().map_err(text)?;
    let name = bus.unique_name().map(|name| name.as_str().to_owned());
    let token = format!("althar_{}", uuid::Uuid::new_v4().simple());
    let handle = request_path(&name.unwrap_or_default(), &token);
    // Its answer is listened for before it is asked, as the portal advises.
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(PORTAL)
        .interface(REQUEST)
        .member("Response")
        .build()
        .map_err(text)?;
    let mut responses = MessageStream::for_match_rule(rule, &bus, None)
        .await
        .map_err(text)?;
    let options = HashMap::from([("handle_token", Variant::from(token.as_str()))]);
    let asked = bus
        .call_method(
            Some(PORTAL),
            PORTAL_PATH,
            Some(SECRET),
            "RetrieveSecret",
            &(Fd::from(OwnedFd::from(writes)), options),
        )
        .await
        .map_err(text)?;
    let request = (asked.body().deserialize::<OwnedObjectPath>())
        .map_or_else(|_| handle.clone(), |path| path.to_string());
    let code = loop {
        let Some(Ok(signal)) = responses.next().await else {
            return Err("the session bus closed the connection".into());
        };
        let at = signal.header().path().map(|path| path.to_string());
        if at.is_none_or(|at| at != request && at != handle) {
            continue;
        }
        let body = signal.body();
        let said = body.deserialize::<(u32, HashMap<String, OwnedVariant>)>();
        break said.map_err(text)?.0;
    };
    if code != 0 {
        return Err(format!("the portal gave no secret ({code})"));
    }
    let mut secret = Vec::new();
    let mut reads = async_io::Async::new(File::from(OwnedFd::from(reads))).map_err(text)?;
    reads.read_to_end(&mut secret).await.map_err(text)?;
    Ok(secret)
}

/// Whether the keyring's service answers, where one is running: the portal starts one where none is.
async fn answers(bus: &Connection) -> Result<(), String> {
    let there = bus
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "NameHasOwner",
            &SERVICE,
        )
        .await
        .ok()
        .and_then(|said| said.body().deserialize::<bool>().ok());
    if there != Some(true) {
        return Ok(());
    }
    let asked = async {
        // Refused, it answered all the same.
        let _ = bus
            .call_method(
                Some(SERVICE),
                SERVICE_PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &("org.freedesktop.Secret.Service", "Collections"),
            )
            .await;
        Ok(())
    };
    future::or(asked, async {
        async_io::Timer::after(PROBE).await;
        Err("the keyring's service doesn't answer".into())
    })
    .await
}

/// A session bus of its own, whose portal the tests are: `dbus-run-session -- cargo test -p althar-shell --lib
/// secret_portal -- --ignored --test-threads=1`.
#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::sync::mpsc;
    use std::time::Instant;

    use zbus::Message;

    use super::*;
    use crate::system::sealing::{Keyring as _, PortalKeyring};

    /// The portal, for as long as the connection given is held: it writes `secret` and answers each ask with `code`.
    fn portal(secret: &'static [u8], code: u32) -> Connection {
        let (ready, up) = mpsc::channel();
        std::thread::spawn(move || {
            zbus::block_on(async {
                let bus = Connection::session().await.unwrap();
                let mut calls = MessageStream::from(&bus);
                bus.request_name(PORTAL).await.unwrap();
                ready.send(bus.clone()).unwrap();
                while let Some(Ok(call)) = calls.next().await {
                    let asks = |member: &str| {
                        call.header()
                            .member()
                            .is_some_and(|said| said.as_str() == member)
                    };
                    if !asks("RetrieveSecret") {
                        continue;
                    }
                    answer(&bus, &call, secret, code).await;
                }
            });
        });
        up.recv().unwrap()
    }

    async fn answer(bus: &Connection, call: &Message, secret: &[u8], code: u32) {
        let (path, to) = {
            let body = call.body();
            let (into, options): (zbus::OwnedFd, HashMap<String, OwnedVariant>) =
                body.deserialize().unwrap();
            let token = String::try_from(options["handle_token"].clone()).unwrap();
            let to = call.header().sender().unwrap().to_owned();
            File::from(OwnedFd::from(into)).write_all(secret).unwrap();
            (request_path(to.as_str(), &token), to)
        };
        let path = OwnedObjectPath::try_from(path).unwrap();
        bus.reply(&call.header(), &path).await.unwrap();
        let nothing: HashMap<String, OwnedVariant> = HashMap::new();
        bus.emit_signal(
            Some(to.as_str()),
            path.as_str(),
            REQUEST,
            "Response",
            &(code, nothing),
        )
        .await
        .unwrap();
    }

    fn close(bus: Connection) {
        zbus::block_on(async {
            bus.release_name(PORTAL).await.unwrap();
            let _ = bus.close().await;
        });
    }

    #[test]
    #[ignore = "needs a session bus of its own, whose portal it is"]
    fn seals_with_the_portals_secret_and_says_what_is_missing_without_one() {
        // No portal and no keyring: said in the Flatpak's own words, and nothing is sealed in plain text.
        let mut without = PortalKeyring::new();
        assert!(matches!(without.seal("x"), Err(Failure::NoPortalKey(_))));

        let desktop = portal(b"the desktop's secret for this app", 0);
        let mut keyring = PortalKeyring::new();
        let sealed = keyring.seal("the token").unwrap();
        assert_eq!(&sealed[..3], b"v12");
        // Another start of the app asks again, and opens it.
        let again = PortalKeyring::new().open(&sealed);
        assert_eq!(again.as_deref(), Ok("the token"));
        close(desktop);
        // With the portal gone it can't be opened, and the sign-in is made again; one that has its key goes on.
        assert_eq!(PortalKeyring::new().open(&sealed), Err(Failure::Unreadable));
        assert_eq!(keyring.open(&sealed).as_deref(), Ok("the token"));

        // The person closed the ask to unlock their keyring.
        let desktop = portal(b"", 1);
        assert!(matches!(key(), Err(Failure::NoPortalKey(why)) if why.contains("(1)")));
        close(desktop);
    }

    #[test]
    #[ignore = "needs a session bus of its own, whose keyring it is"]
    fn a_keyring_that_hangs_isnt_waited_for() {
        let bus = zbus::block_on(async {
            let bus = Connection::session().await.unwrap();
            bus.request_name(SERVICE).await.unwrap();
            bus
        });
        let started = Instant::now();
        assert!(matches!(key(), Err(Failure::NoPortalKey(why)) if why.contains("answer")));
        assert!(started.elapsed() < PROBE * 2);
        zbus::block_on(bus.release_name(SERVICE)).unwrap();
    }
}
