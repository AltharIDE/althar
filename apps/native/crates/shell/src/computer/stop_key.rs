//! Ctrl+Shift+Esc on a Wayland session, where no program may take a key from the others: asked of the desktop's
//! GlobalShortcuts portal, which GNOME, KDE and Hyprland have. The desktop may ask the person first, so it is asked for
//! only once an agent uses the computer. Electron has none there.

use std::collections::HashMap;

use futures_lite::StreamExt as _;
use zbus::message::Type;
use zbus::{Connection, MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Variant};

use crate::attention::bus::request_path;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";
/// The shortcut's name between Althar and the desktop, which remembers the person's answer by it.
const STOP: &str = "stop-computer-use";
/// The keys Althar would like, as the shortcuts specification writes them; the person may give it others.
const KEYS: &str = "CTRL+SHIFT+Escape";

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Whether the session is Wayland's, where a grab of X's hears the keys of X's own windows alone.
pub fn is_the_desktops() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty())
}

/// Holds the shortcut for as long as the desktop does, `said` being what it is for, in its settings: `pressed` at each
/// press. Blocking, on a thread of its own; it returns only to say why there is none, or none any more.
pub fn hold(said: &str, pressed: impl Fn()) -> String {
    match zbus::block_on(held(said, pressed)) {
        Ok(()) => "the desktop ended it".into(),
        Err(why) => why,
    }
}

async fn held(said: &str, pressed: impl Fn()) -> Result<(), String> {
    let bus = Connection::session().await.map_err(text)?;
    if std::env::var_os("FLATPAK_ID").is_none() {
        // By this a desktop knows whose shortcut it is, outside a Flatpak. An older portal has no such call.
        let nothing: HashMap<&str, Variant<'_>> = HashMap::new();
        let _ = bus
            .call_method(
                Some(PORTAL),
                PORTAL_PATH,
                Some("org.freedesktop.host.portal.Registry"),
                "Register",
                &(crate::desktop_id(), nothing),
            )
            .await;
    }
    // Everything the portal says is listened for before it is asked, as it advises.
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(PORTAL)
        .build()
        .map_err(text)?;
    let mut signals = MessageStream::for_match_rule(rule, &bus, None)
        .await
        .map_err(text)?;

    let ours = format!("althar_{}", uuid::Uuid::new_v4().simple());
    let mut made = ask(&bus, &mut signals, "CreateSession", |options| {
        let mut options = options.clone();
        options.insert("session_handle_token", Variant::from(ours.as_str()));
        (options,)
    })
    .await?;
    let session = (made.remove("session_handle"))
        .and_then(|path| String::try_from(path).ok())
        .and_then(|path| OwnedObjectPath::try_from(path).ok())
        .ok_or("the portal gave no session")?;
    ask(&bus, &mut signals, "BindShortcuts", |options| {
        let about = HashMap::from([
            ("description", Variant::from(said)),
            ("preferred_trigger", Variant::from(KEYS)),
        ]);
        (session.clone(), vec![(STOP, about)], "", options.clone())
    })
    .await?;

    while let Some(Ok(signal)) = signals.next().await {
        let header = signal.header();
        let member = header.member().map(|member| member.as_str().to_owned());
        match member.as_deref() {
            Some("Activated") => {
                let body = signal.body();
                let one = body
                    .deserialize::<(OwnedObjectPath, String, u64, HashMap<String, OwnedVariant>)>();
                if one.is_ok_and(|(of, which, ..)| of == session && which == STOP) {
                    pressed();
                }
            }
            Some("Closed")
                if header.interface().is_some_and(|name| *name == SESSION)
                    && header.path().is_some_and(|path| *path == *session) =>
            {
                return Ok(());
            }
            _ => {}
        }
    }
    Err("the session bus closed the connection".into())
}

/// Asks the portal for one thing, given its options, and waits for what it answers, for as long as the person takes.
async fn ask<'a, B>(
    bus: &Connection,
    signals: &mut MessageStream,
    method: &str,
    with: impl FnOnce(&HashMap<&'a str, Variant<'a>>) -> B,
) -> Result<HashMap<String, OwnedVariant>, String>
where
    B: serde::Serialize + zbus::DynamicType,
{
    let token = format!("althar_{}", uuid::Uuid::new_v4().simple());
    let name = bus.unique_name().map(|name| name.as_str().to_owned());
    let expected = request_path(&name.unwrap_or_default(), &token);
    let options = HashMap::from([("handle_token", Variant::from(token))]);
    let asked = bus
        .call_method(
            Some(PORTAL),
            PORTAL_PATH,
            Some(SHORTCUTS),
            method,
            &with(&options),
        )
        .await
        .map_err(text)?;
    let request = (asked.body().deserialize::<OwnedObjectPath>())
        .map_or_else(|_| expected.clone(), |path| path.to_string());
    while let Some(Ok(signal)) = signals.next().await {
        let header = signal.header();
        let answers = header.interface().is_some_and(|name| *name == REQUEST)
            && (header.path()).is_some_and(|at| *at == *request || *at == *expected);
        if !answers {
            continue;
        }
        let body = signal.body();
        let (code, said) = body
            .deserialize::<(u32, HashMap<String, OwnedVariant>)>()
            .map_err(text)?;
        return match code {
            0 => Ok(said),
            code => Err(format!("the desktop gave none ({method}: {code})")),
        };
    }
    Err("the session bus closed the connection".into())
}

/// A session bus of its own, whose portal the test is: `dbus-run-session -- cargo test -p althar-shell --lib
/// portal -- --ignored --test-threads=1`.
#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    #[ignore = "needs a session bus of its own, whose portal it is"]
    fn asks_the_portal_for_the_keys_and_hears_each_press_until_the_desktop_ends_it() {
        let (say, said) = mpsc::channel();
        let desktop = zbus::block_on(async {
            let bus = Connection::session().await.unwrap();
            bus.request_name(PORTAL).await.unwrap();
            bus
        });
        let mut calls = MessageStream::from(&desktop);
        let portal = desktop.clone();
        std::thread::spawn(move || {
            zbus::block_on(async {
                while let Some(Ok(call)) = calls.next().await {
                    let header = call.header();
                    let Some(to) = header.sender().map(|name| name.to_string()) else {
                        continue;
                    };
                    let member = header.member().map(|name| name.to_string());
                    let body = call.body();
                    let nothing: HashMap<String, OwnedVariant> = HashMap::new();
                    let session = format!("{PORTAL_PATH}/session/one");
                    let (token, answer) = match member.as_deref() {
                        Some("CreateSession") => {
                            let (options,): (HashMap<String, OwnedVariant>,) =
                                body.deserialize().unwrap();
                            let handle = Variant::from(session.as_str());
                            let handle = OwnedVariant::try_from(handle).unwrap();
                            let made = HashMap::from([("session_handle".to_owned(), handle)]);
                            (options["handle_token"].clone(), made)
                        }
                        Some("BindShortcuts") => {
                            type Bound = Vec<(String, HashMap<String, OwnedVariant>)>;
                            let (of, bound, _, options): (
                                OwnedObjectPath,
                                Bound,
                                String,
                                HashMap<String, OwnedVariant>,
                            ) = body.deserialize().unwrap();
                            assert_eq!(of.as_str(), session);
                            for (name, about) in bound {
                                let of = |key: &str| String::try_from(about[key].clone()).unwrap();
                                say.send([name, of("description"), of("preferred_trigger")])
                                    .unwrap();
                            }
                            (options["handle_token"].clone(), nothing.clone())
                        }
                        // An older portal has no register of apps.
                        Some("Register") => {
                            let unknown = "org.freedesktop.DBus.Error.UnknownMethod";
                            portal.reply_error(&header, unknown, &"").await.unwrap();
                            continue;
                        }
                        _ => continue,
                    };
                    let path = request_path(&to, &String::try_from(token).unwrap());
                    let path = OwnedObjectPath::try_from(path).unwrap();
                    portal.reply(&header, &path).await.unwrap();
                    let to = Some(to.as_str());
                    (portal.emit_signal(to, &path, REQUEST, "Response", &(0u32, answer)))
                        .await
                        .unwrap();
                    if member.as_deref() == Some("BindShortcuts") {
                        let of = OwnedObjectPath::try_from(session.as_str()).unwrap();
                        for which in [STOP, "another", STOP] {
                            let press = (&of, which, 1u64, &nothing);
                            (portal.emit_signal(to, PORTAL_PATH, SHORTCUTS, "Activated", &press))
                                .await
                                .unwrap();
                        }
                        (portal.emit_signal(to, &of, SESSION, "Closed", &(&nothing,)))
                            .await
                            .unwrap();
                    }
                }
            });
        });
        let presses = std::cell::Cell::new(0);
        let ended = hold("Stop computer use", || presses.set(presses.get() + 1));
        assert_eq!(ended, "the desktop ended it");
        assert_eq!(presses.get(), 2);
        assert_eq!(
            said.recv_timeout(Duration::from_secs(10)).unwrap(),
            [STOP, "Stop computer use", KEYS]
        );
        zbus::block_on(desktop.release_name(PORTAL)).unwrap();
    }
}
