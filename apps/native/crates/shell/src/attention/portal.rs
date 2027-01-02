//! Notifications in a Flatpak, through the desktop's Notification portal, as libnotify shows Electron's there: the
//! sandbox reaches no notification server. The portal names each by the app's own id for it and says when one is
//! clicked; it never says that one closed.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::thread;

use futures_lite::StreamExt as _;
use zbus::message::Type;
use zbus::{Connection, MatchRule, MessageStream, OwnedVariant, Variant};

use super::bus::{Command, launcher_count};
use super::notify::Sound;
use super::{Notice, NoticeEvent};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const NOTIFICATION: &str = "org.freedesktop.portal.Notification";
/// What a click on one does, as the portal hands it back.
const CLICKED: &str = "default";

/// The id the portal has one by; and Althar's own, of one of its.
fn id_of(id: u64) -> String {
    format!("althar-{id}")
}

fn own_id(id: &str) -> Option<u64> {
    id.strip_prefix("althar-")?.parse().ok()
}

/// The token by which Althar's window may come forward for a click, among what the portal says with it.
fn token_among(with: Vec<OwnedVariant>) -> Option<String> {
    with.into_iter().find_map(|one| {
        let mut said = HashMap::<String, OwnedVariant>::try_from(one).ok()?;
        String::try_from(said.remove("activation-token")?).ok()
    })
}

/// Does what is asked until nothing asks any more.
pub(super) fn serve(commands: Receiver<Command>, heard: Arc<dyn Fn(NoticeEvent) + Send + Sync>) {
    let mut portal: Option<Connection> = None;
    while let Ok(command) = commands.recv() {
        if portal.is_none() {
            portal = zbus::block_on(connect(heard.clone())).ok();
        }
        match (command, &portal) {
            (Command::Show(id, notice), Some(bus)) => {
                heard(match zbus::block_on(show(bus, id, &notice)) {
                    Ok(()) => NoticeEvent::Shown(id),
                    Err(why) => NoticeEvent::Failed(id, why.to_string()),
                });
            }
            (Command::Show(id, _), None) => {
                heard(NoticeEvent::Failed(
                    id,
                    "No session bus to connect to".into(),
                ));
            }
            (Command::Close(id), Some(bus)) => {
                let _ = zbus::block_on(call(bus, "RemoveNotification", &(id_of(id),)));
            }
            (Command::Count(count), Some(bus)) => {
                let _ = zbus::block_on(launcher_count(bus, count));
            }
            (_, None) => {}
        }
    }
}

/// Connects, and hears the clicks on Althar's notifications.
async fn connect(heard: Arc<dyn Fn(NoticeEvent) + Send + Sync>) -> zbus::Result<Connection> {
    let bus = Connection::session().await?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(PORTAL)
        .interface(NOTIFICATION)
        .member("ActionInvoked")
        .path(PORTAL_PATH)
        .build()?;
    let mut clicks = MessageStream::for_match_rule(rule, &bus, None).await?;
    let _ = thread::Builder::new()
        .name("althar-notifications".into())
        .spawn(move || {
            zbus::block_on(async move {
                while let Some(Ok(click)) = clicks.next().await {
                    let body = click.body();
                    let said = body.deserialize::<(String, String, Vec<OwnedVariant>)>();
                    if let Ok((id, action, with)) = said
                        && action == CLICKED
                        && let Some(id) = own_id(&id)
                    {
                        if let Some(token) = token_among(with) {
                            crate::activation::give(&token);
                        }
                        // The portal takes it away as it is clicked.
                        heard(NoticeEvent::Clicked(id));
                        heard(NoticeEvent::Closed(id));
                    }
                }
            });
        });
    Ok(bus)
}

async fn call<B>(bus: &Connection, method: &str, body: &B) -> zbus::Result<zbus::Message>
where
    B: serde::Serialize + zbus::DynamicType,
{
    bus.call_method(Some(PORTAL), PORTAL_PATH, Some(NOTIFICATION), method, body)
        .await
}

async fn show(bus: &Connection, id: u64, notice: &Notice) -> zbus::Result<()> {
    let mut said: HashMap<&str, Variant<'_>> = HashMap::from([
        ("title", Variant::from(notice.title.as_str())),
        ("body", Variant::from(notice.body.as_str())),
        ("default-action", Variant::from(CLICKED)),
    ]);
    // Only the portal's second version knows of sound, and refuses nothing it doesn't know.
    if notice.sound == Sound::Silent {
        said.insert("sound", Variant::from("silent"));
    }
    call(bus, "AddNotification", &(id_of(id), said)).await?;
    Ok(())
}

/// A session bus of its own, whose portal the test is: `dbus-run-session -- cargo test -p althar-shell --lib
/// attention::portal -- --ignored`.
#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn an_id_is_read_back_only_where_it_is_althars() {
        assert_eq!(own_id(&id_of(7)), Some(7));
        assert_eq!(own_id("7"), None);
        assert_eq!(own_id("althar-x"), None);
    }

    #[test]
    fn a_clicks_token_is_among_what_the_portal_says_with_it() {
        let owned = |value: Variant<'_>| OwnedVariant::try_from(value).unwrap();
        let said = HashMap::from([("activation-token", Variant::from("token-1"))]);
        let with = vec![owned(Variant::from("a target")), owned(Variant::from(said))];
        assert_eq!(token_among(with).as_deref(), Some("token-1"));
        assert_eq!(token_among(vec![owned(Variant::from(1u32))]), None);
        assert_eq!(token_among(Vec::new()), None);
    }

    #[test]
    #[ignore = "needs a session bus of its own, whose portal it is"]
    fn shows_through_the_portal_hears_a_click_and_takes_one_away() {
        let (say, said) = mpsc::channel();
        let desktop = zbus::block_on(async {
            let bus = Connection::session().await.unwrap();
            bus.request_name(PORTAL).await.unwrap();
            bus
        });
        let mut calls = MessageStream::from(&desktop);
        let portal = desktop.clone();
        thread::spawn(move || {
            zbus::block_on(async {
                while let Some(Ok(call)) = calls.next().await {
                    let header = call.header();
                    let member = header.member().map(|name| name.to_string());
                    match member.as_deref() {
                        Some("AddNotification") => {
                            let body = call.body();
                            let (id, about): (String, HashMap<String, OwnedVariant>) =
                                body.deserialize().unwrap();
                            let of = |key: &str| {
                                let value = about.get(key).cloned();
                                value.and_then(|value| String::try_from(value).ok())
                            };
                            let shown = ["title", "body", "sound"].map(of);
                            say.send((id.clone(), shown)).unwrap();
                            portal.reply(&header, &()).await.unwrap();
                            let to = header.sender().unwrap().to_string();
                            let nothing: Vec<OwnedVariant> = Vec::new();
                            portal
                                .emit_signal(
                                    Some(to.as_str()),
                                    PORTAL_PATH,
                                    NOTIFICATION,
                                    "ActionInvoked",
                                    &(id, of("default-action").unwrap(), nothing),
                                )
                                .await
                                .unwrap();
                        }
                        Some("RemoveNotification") => {
                            let body = call.body();
                            let (id,): (String,) = body.deserialize().unwrap();
                            portal.reply(&header, &()).await.unwrap();
                            say.send((id, [None, None, None])).unwrap();
                        }
                        _ => {}
                    }
                }
            });
        });
        let (tell, events) = mpsc::channel();
        let (ask, asked) = mpsc::channel();
        thread::spawn(move || {
            serve(
                asked,
                Arc::new(move |event| {
                    let _ = tell.send(event);
                }),
            );
        });
        let notice = Notice {
            title: "Kestrel".into(),
            body: "Refunds <needs> you".into(),
            sound: Sound::Silent,
        };
        ask.send(Command::Show(4, notice)).unwrap();
        ask.send(Command::Close(4)).unwrap();
        let next = || said.recv_timeout(Duration::from_secs(10)).unwrap();
        let word = |word: &str| Some(word.to_owned());
        assert_eq!(
            next(),
            (
                "althar-4".into(),
                [word("Kestrel"), word("Refunds <needs> you"), word("silent")]
            )
        );
        assert_eq!(next(), ("althar-4".into(), [None, None, None]));
        // Which of the two is said first isn't promised: the click comes on a thread of its own.
        let mut heard: Vec<String> = (0..3)
            .map(|_| events.recv_timeout(Duration::from_secs(10)).unwrap())
            .map(|event| format!("{event:?}"))
            .collect();
        heard.sort();
        assert_eq!(heard, ["Clicked(4)", "Closed(4)", "Shown(4)"]);
        // For the next test to be the portal.
        zbus::block_on(desktop.release_name(PORTAL)).unwrap();
    }
}
