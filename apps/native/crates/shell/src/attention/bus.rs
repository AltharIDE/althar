//! Attention on Linux, over the session bus, as Electron's Chromium does it there: notifications through the desktop's
//! notification server (org.freedesktop.Notifications, as libnotify asks it), the launcher's count as Unity's
//! LauncherEntry signal (which GNOME's docks and KDE's task manager hear too), and this computer held awake by the
//! session's inhibitors: GNOME's session manager, then org.freedesktop.PowerManagement, as Chromium's blocker asks
//! outside a Flatpak, and the desktop's Inhibit portal, which a Flatpak reaches where it can't reach those
//! (apps/desktop/src/main/attention/inhibit.ts). Each hold is a connection of its own, open while it holds.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use futures_lite::{StreamExt, future};
use zbus::message::{Flags, Type};
use zbus::{Connection, MatchRule, Message, MessageStream};
use zbus::{OwnedObjectPath, OwnedVariant, Variant};

use super::awake::{LetGo, Power, Said};
use super::notify::Sound;
use super::{Desktop, Notice, NoticeEvent};

/// The app's name as the notification server and the session's inhibitors read it.
const APP: &str = "Althar";

const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const REQUEST: &str = "org.freedesktop.portal.Request";
/// Inhibit's flag for the session's suspending: going to sleep when idle, or asked to.
const SUSPEND: u32 = 4;

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

// ---- notifications and the launcher's count ------------------------------------------------------------------------

pub(super) enum Command {
    Show(u64, Notice),
    Close(u64),
    Count(u64),
}

/// The notification server and the launcher, through a thread of their own: nothing here waits for the bus.
pub struct BusDesktop {
    commands: Mutex<Sender<Command>>,
}

impl BusDesktop {
    /// Starts the thread; `heard` hears what becomes of each notification, from the bus's threads. A Flatpak's go
    /// through the desktop's portal ([`super::portal`]).
    pub fn start(flatpak: bool, heard: Arc<dyn Fn(NoticeEvent) + Send + Sync>) -> BusDesktop {
        let (commands, taken) = mpsc::channel();
        let _ = thread::Builder::new()
            .name("althar-desktop-bus".into())
            .spawn(move || match flatpak {
                true => super::portal::serve(taken, heard),
                false => serve(taken, heard),
            });
        BusDesktop {
            commands: Mutex::new(commands),
        }
    }

    fn send(&self, command: Command) {
        if let Ok(commands) = self.commands.lock() {
            let _ = commands.send(command);
        }
    }
}

impl Desktop for BusDesktop {
    fn supported(&self) -> bool {
        true
    }
    fn show(&self, id: u64, notice: Notice) {
        self.send(Command::Show(id, notice));
    }
    fn close(&self, id: u64) {
        self.send(Command::Close(id));
    }
    fn count(&self, count: u64) {
        self.send(Command::Count(count));
    }
}

/// The session's bus as the notifications thread holds it: what the server can do, and its ids for Althar's.
struct Server {
    bus: Connection,
    /// None where nothing answered yet, as before a desktop's own notification server is up: asked again as one shows.
    capabilities: Option<Vec<String>>,
    ids: Arc<Mutex<HashMap<u32, u64>>>,
}

fn serve(commands: Receiver<Command>, heard: Arc<dyn Fn(NoticeEvent) + Send + Sync>) {
    let mut server: Option<Server> = None;
    while let Ok(command) = commands.recv() {
        if server.is_none() {
            server = zbus::block_on(connect(heard.clone())).ok();
        }
        match command {
            Command::Show(id, notice) => match server.as_mut() {
                Some(server) => match zbus::block_on(notify(server, &notice)) {
                    Ok(at) => {
                        lock(&server.ids).insert(at, id);
                        heard(NoticeEvent::Shown(id));
                    }
                    Err(why) => heard(NoticeEvent::Failed(id, why)),
                },
                None => heard(NoticeEvent::Failed(
                    id,
                    "No session bus to connect to".to_owned(),
                )),
            },
            Command::Close(id) => {
                if let Some(server) = server.as_ref() {
                    let at = lock(&server.ids)
                        .iter()
                        .find(|(_, ours)| **ours == id)
                        .map(|(at, _)| *at);
                    if let Some(at) = at {
                        let _ = zbus::block_on(server.bus.call_method(
                            Some(NOTIFICATIONS),
                            NOTIFICATIONS_PATH,
                            Some(NOTIFICATIONS),
                            "CloseNotification",
                            &(at,),
                        ));
                    }
                }
            }
            Command::Count(count) => {
                if let Some(server) = server.as_ref() {
                    let _ = zbus::block_on(launcher_count(&server.bus, count));
                }
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What the server says it can do; none where none answers.
async fn capabilities(bus: &Connection) -> Option<Vec<String>> {
    let answer = bus
        .call_method(
            Some(NOTIFICATIONS),
            NOTIFICATIONS_PATH,
            Some(NOTIFICATIONS),
            "GetCapabilities",
            &(),
        )
        .await
        .ok()?;
    Some(answer.body().deserialize().unwrap_or_default())
}

/// Connects, asks the server what it can do, and listens for what the person does with Althar's notifications.
async fn connect(heard: Arc<dyn Fn(NoticeEvent) + Send + Sync>) -> zbus::Result<Server> {
    let bus = Connection::session().await?;
    let capabilities = capabilities(&bus).await;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(NOTIFICATIONS)
        .path(NOTIFICATIONS_PATH)
        .build()?;
    let mut signals = MessageStream::for_match_rule(rule, &bus, None).await?;
    let ids: Arc<Mutex<HashMap<u32, u64>>> = Arc::default();
    let theirs = ids.clone();
    let _ = thread::Builder::new()
        .name("althar-notifications".into())
        .spawn(move || {
            zbus::block_on(async move {
                while let Some(Ok(signal)) = signals.next().await {
                    let header = signal.header();
                    let member = header.member().map(|member| member.as_str().to_owned());
                    match member.as_deref() {
                        // Said just before the click it is for.
                        Some("ActivationToken") => {
                            let Ok((at, token)) = signal.body().deserialize::<(u32, String)>()
                            else {
                                continue;
                            };
                            if lock(&theirs).contains_key(&at) {
                                crate::activation::give(&token);
                            }
                        }
                        Some("ActionInvoked") => {
                            let Ok((at, action)) = signal.body().deserialize::<(u32, String)>()
                            else {
                                continue;
                            };
                            let id = lock(&theirs).get(&at).copied();
                            if let (Some(id), "default") = (id, action.as_str()) {
                                heard(NoticeEvent::Clicked(id));
                            }
                        }
                        Some("NotificationClosed") => {
                            let Ok((at, _reason)) = signal.body().deserialize::<(u32, u32)>()
                            else {
                                continue;
                            };
                            if let Some(id) = lock(&theirs).remove(&at) {
                                heard(NoticeEvent::Closed(id));
                            }
                        }
                        _ => {}
                    }
                }
            });
        });
    Ok(Server {
        bus,
        capabilities,
        ids,
    })
}

/// Text for a server that reads its body as markup: what would be read as a tag shown as written.
fn escaped(body: &str) -> String {
    body.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Asks the server to show one, as Electron's libnotify does: the app's name, its desktop entry, a default action
/// where the server has actions, and silent where it should be. Its id on the server.
async fn notify(server: &mut Server, notice: &Notice) -> Result<u32, String> {
    if server.capabilities.is_none() {
        server.capabilities = capabilities(&server.bus).await;
    }
    let server = &*server;
    let can = |what: &str| {
        server
            .capabilities
            .iter()
            .flatten()
            .any(|capability| capability == what)
    };
    let body = if can("body-markup") {
        escaped(&notice.body)
    } else {
        notice.body.clone()
    };
    let actions: Vec<&str> = if can("actions") {
        vec!["default", "View"]
    } else {
        Vec::new()
    };
    let mut hints: HashMap<&str, Variant<'_>> = HashMap::new();
    hints.insert("desktop-entry", Variant::from(crate::desktop_id()));
    if notice.sound == Sound::Silent {
        hints.insert("suppress-sound", Variant::from(true));
    }
    if can("append") {
        hints.insert("append", Variant::from("true"));
    } else if can("x-canonical-append") {
        hints.insert("x-canonical-append", Variant::from("true"));
    }
    let answer = server
        .bus
        .call_method(
            Some(NOTIFICATIONS),
            NOTIFICATIONS_PATH,
            Some(NOTIFICATIONS),
            "Notify",
            &(
                APP,
                0u32,
                "",
                notice.title.as_str(),
                body.as_str(),
                actions,
                hints,
                -1i32,
            ),
        )
        .await
        .map_err(text)?;
    answer.body().deserialize::<u32>().map_err(text)
}

/// The launcher's count, as libunity says it: shown only while there is something to count.
pub(super) async fn launcher_count(bus: &Connection, count: u64) -> zbus::Result<()> {
    let mut properties: HashMap<&str, Variant<'_>> = HashMap::new();
    properties.insert("count", Variant::from(count as i64));
    properties.insert("count-visible", Variant::from(count > 0));
    bus.emit_signal(
        None::<&str>,
        "/com/canonical/unity/launcherentry/althar",
        "com.canonical.Unity.LauncherEntry",
        "Update",
        &(
            format!("application://{}.desktop", crate::desktop_id()),
            properties,
        ),
    )
    .await
}

// ---- keeping this computer awake -----------------------------------------------------------------------------------

/// Holds this computer awake through the session's bus.
pub struct BusPower {
    /// Althar runs in a Flatpak: the portal alone.
    pub flatpak: bool,
    /// What the desktop says the hold is for, where it lists what keeps it awake: read as each hold starts.
    pub reason: fn() -> String,
    /// Where the system lists its power sources.
    pub supplies: &'static str,
}

/// A hold as it stands: what lets it go on the bus.
enum Held {
    Session(u32),
    PowerManagement(u32),
    Portal {
        request: OwnedObjectPath,
        handle: String,
        responses: Option<MessageStream>,
    },
}

enum Ended {
    LetGo,
    Refused(u32),
    Closed,
}

impl Power for BusPower {
    fn hold(&self, said: Said) -> LetGo {
        let over = Arc::new(AtomicBool::new(false));
        let (let_go, letting_go) = async_channel::bounded::<()>(1);
        let (flatpak, reason, watching) = (self.flatpak, (self.reason)(), over.clone());
        let started = thread::Builder::new()
            .name("althar-awake".into())
            .spawn(move || {
                let refused = |why: String| {
                    if !watching.swap(true, Ordering::SeqCst) {
                        said(false, Some(why));
                    }
                };
                let holding = async {
                    let bus = Connection::session().await.map_err(text)?;
                    if watching.load(Ordering::SeqCst) {
                        return Ok(());
                    }
                    let held = if flatpak {
                        portal(&bus, &reason).await?
                    } else {
                        match session_manager(&bus, &reason).await {
                            Ok(held) => held,
                            Err(_) => match power_management(&bus, &reason).await {
                                Ok(held) => held,
                                Err(_) => portal(&bus, &reason).await?,
                            },
                        }
                    };
                    if !watching.load(Ordering::SeqCst) {
                        said(true, None);
                    }
                    let mut held = held;
                    let ended = wait(&bus, responses_of(&mut held), letting_go).await;
                    match ended {
                        Ended::LetGo => {
                            release(&bus, held).await;
                            let _ = bus.close().await;
                            Ok(())
                        }
                        Ended::Refused(code) => {
                            Err(format!("The desktop refused to hold it awake ({code})"))
                        }
                        Ended::Closed => Err("The session bus closed the connection".to_owned()),
                    }
                };
                if let Err(why) = zbus::block_on(holding) {
                    refused(why);
                }
            });
        if started.is_err() {
            // No thread, no hold: nothing more is said of it.
            over.store(true, Ordering::SeqCst);
        }
        Box::new(move || {
            over.store(true, Ordering::SeqCst);
            let _ = let_go.try_send(());
        })
    }

    fn on_battery(&self) -> bool {
        on_battery(Path::new(self.supplies))
    }
}

/// The portal's answers to a hold through it, with the paths its request may have.
fn responses_of(held: &mut Held) -> Option<(MessageStream, String, String)> {
    match held {
        Held::Portal {
            request,
            handle,
            responses,
        } => responses
            .take()
            .map(|responses| (responses, request.to_string(), handle.clone())),
        _ => None,
    }
}

/// Waits for the hold to end: let go, failed by the portal (which answers only where the desktop fails it), or its
/// connection gone.
async fn wait(
    bus: &Connection,
    responses: Option<(MessageStream, String, String)>,
    letting_go: async_channel::Receiver<()>,
) -> Ended {
    let let_go = async {
        let _ = letting_go.recv().await;
        Ended::LetGo
    };
    let closed = async {
        bus.closed().await;
        Ended::Closed
    };
    let refused = async {
        let Some((mut responses, request, handle)) = responses else {
            return future::pending().await;
        };
        while let Some(Ok(signal)) = responses.next().await {
            let header = signal.header();
            let path = header
                .path()
                .map(|path| path.as_str().to_owned())
                .unwrap_or_default();
            if path != request && path != handle {
                continue;
            }
            if let Ok((code, _)) = signal
                .body()
                .deserialize::<(u32, HashMap<String, OwnedVariant>)>()
                && code != 0
            {
                return Ended::Refused(code);
            }
        }
        future::pending().await
    };
    future::or(let_go, future::or(refused, closed)).await
}

async fn session_manager(bus: &Connection, reason: &str) -> Result<Held, String> {
    let answer = bus
        .call_method(
            Some("org.gnome.SessionManager"),
            "/org/gnome/SessionManager",
            Some("org.gnome.SessionManager"),
            "Inhibit",
            // No window of its own: the hold is the app's, not a window's.
            &(APP, 0u32, reason, SUSPEND),
        )
        .await
        .map_err(text)?;
    answer
        .body()
        .deserialize::<u32>()
        .map(Held::Session)
        .map_err(text)
}

async fn power_management(bus: &Connection, reason: &str) -> Result<Held, String> {
    let answer = bus
        .call_method(
            Some("org.freedesktop.PowerManagement"),
            "/org/freedesktop/PowerManagement/Inhibit",
            Some("org.freedesktop.PowerManagement.Inhibit"),
            "Inhibit",
            &(APP, reason),
        )
        .await
        .map_err(text)?;
    answer
        .body()
        .deserialize::<u32>()
        .map(Held::PowerManagement)
        .map_err(text)
}

/// The portal's request path for `token` on this connection, as the portal makes it.
pub fn request_path(unique_name: &str, token: &str) -> String {
    format!(
        "/org/freedesktop/portal/desktop/request/{}/{token}",
        unique_name.trim_start_matches(':').replace('.', "_")
    )
}

async fn portal(bus: &Connection, reason: &str) -> Result<Held, String> {
    let name = bus
        .unique_name()
        .map(|name| name.as_str().to_owned())
        .unwrap_or_default();
    let token = format!(
        "althar_{}",
        &uuid::Uuid::new_v4().simple().to_string()[..16]
    );
    let handle = request_path(&name, &token);
    // Its answer is listened for before it is asked, as the portal advises.
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(PORTAL)
        .interface(REQUEST)
        .member("Response")
        .build()
        .map_err(text)?;
    let responses = MessageStream::for_match_rule(rule, bus, None)
        .await
        .map_err(text)?;
    let mut options: HashMap<&str, Variant<'_>> = HashMap::new();
    options.insert("handle_token", Variant::from(token.as_str()));
    options.insert("reason", Variant::from(reason));
    let answer = bus
        .call_method(
            Some(PORTAL),
            PORTAL_PATH,
            Some("org.freedesktop.portal.Inhibit"),
            "Inhibit",
            &("", SUSPEND, options),
        )
        .await
        .map_err(text)?;
    let request = answer
        .body()
        .deserialize::<OwnedObjectPath>()
        .ok()
        .or_else(|| OwnedObjectPath::try_from(handle.clone()).ok())
        .ok_or_else(|| "The portal gave no request".to_owned())?;
    Ok(Held::Portal {
        request,
        handle,
        responses: Some(responses),
    })
}

/// Lets the hold go on the bus; the connection ending, right after, lets go of it too.
async fn release(bus: &Connection, held: Held) {
    match held {
        Held::Session(cookie) => {
            let _ = bus
                .call_method(
                    Some("org.gnome.SessionManager"),
                    "/org/gnome/SessionManager",
                    Some("org.gnome.SessionManager"),
                    "Uninhibit",
                    &(cookie,),
                )
                .await;
        }
        Held::PowerManagement(cookie) => {
            let _ = bus
                .call_method(
                    Some("org.freedesktop.PowerManagement"),
                    "/org/freedesktop/PowerManagement/Inhibit",
                    Some("org.freedesktop.PowerManagement.Inhibit"),
                    "UnInhibit",
                    &(cookie,),
                )
                .await;
        }
        Held::Portal { request, .. } => {
            let close = Message::method_call(request.as_str(), "Close")
                .destination(PORTAL)
                .interface(REQUEST)
                .with_flags(Flags::NO_REPLY_EXPECTED)
                .build(&());
            if let Ok(close) = close {
                let _ = bus.send(&close).await;
            }
        }
    }
}

/// Whether this computer runs on its battery: no mains or USB supply online, and a battery of its own discharging.
pub fn on_battery(supplies: &Path) -> bool {
    let read = |supply: &Path, what: &str| {
        std::fs::read_to_string(supply.join(what)).map(|text| text.trim().to_owned())
    };
    let Ok(entries) = std::fs::read_dir(supplies) else {
        return false;
    };
    let (mut plugged, mut discharging) = (false, false);
    for entry in entries.flatten() {
        let supply = entry.path();
        match read(&supply, "type").as_deref() {
            Ok("Battery") => {
                // A mouse's or a headset's battery says nothing of this computer's.
                let device = read(&supply, "scope").is_ok_and(|scope| scope == "Device");
                if !device && read(&supply, "status").is_ok_and(|status| status == "Discharging") {
                    discharging = true;
                }
            }
            Ok(_) => {
                if read(&supply, "online").is_ok_and(|online| online == "1") {
                    plugged = true;
                }
            }
            Err(_) => {}
        }
    }
    discharging && !plugged
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a notification server is asked to show.
    type Asked = (
        String,
        u32,
        String,
        String,
        String,
        Vec<String>,
        HashMap<String, OwnedVariant>,
        i32,
    );

    /// On a session bus of its own, whose notification server it is, as the portal's own test is its portal.
    #[test]
    #[ignore = "needs a session bus of its own, whose notification server it is"]
    fn without_the_portal_shows_one_and_hears_a_click_with_the_token_it_came_with() {
        let (say, said) = mpsc::channel();
        let desktop = zbus::block_on(async {
            let bus = Connection::session().await.unwrap();
            bus.request_name(NOTIFICATIONS).await.unwrap();
            bus
        });
        let mut calls = MessageStream::from(&desktop);
        let server = desktop.clone();
        // Clicked only once Althar knows it by the server's number.
        let (click, clicks) = mpsc::channel::<()>();
        thread::spawn(move || {
            zbus::block_on(async {
                let mut up = false;
                while let Some(Ok(call)) = calls.next().await {
                    let header = call.header();
                    let member = header.member().map(|name| name.to_string());
                    match member.as_deref() {
                        // As where nothing serves it yet, the first time.
                        Some("GetCapabilities") if !up => {
                            up = true;
                            let none = "org.freedesktop.DBus.Error.ServiceUnknown";
                            server.reply_error(&header, none, &("none",)).await.unwrap();
                        }
                        Some("GetCapabilities") => {
                            let can = vec!["actions", "body", "body-markup"];
                            server.reply(&header, &can).await.unwrap();
                        }
                        Some("Notify") => {
                            let body = call.body();
                            let (app, _, _, title, text, actions, hints, _) =
                                body.deserialize::<Asked>().unwrap();
                            let entry = String::try_from(hints["desktop-entry"].clone()).unwrap();
                            say.send([app, title, text, actions[0].clone(), entry])
                                .unwrap();
                            server.reply(&header, &7u32).await.unwrap();
                            clicks.recv().unwrap();
                            let signal = |member: &'static str, with: &'static str| {
                                let server = server.clone();
                                async move {
                                    server
                                        .emit_signal(
                                            None::<&str>,
                                            NOTIFICATIONS_PATH,
                                            NOTIFICATIONS,
                                            member,
                                            &(7u32, with),
                                        )
                                        .await
                                        .unwrap();
                                }
                            };
                            signal("ActivationToken", "token-7").await;
                            signal("ActionInvoked", "default").await;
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
                    // The token is there before the click is heard: the window comes forward by it.
                    let token = match event {
                        NoticeEvent::Clicked(_) => crate::activation::take(),
                        _ => None,
                    };
                    let _ = tell.send((format!("{event:?}"), token));
                }),
            );
        });
        let notice = Notice {
            title: "Kestrel".into(),
            body: "Refunds <needs> you".into(),
            sound: Sound::Silent,
        };
        ask.send(Command::Show(4, notice)).unwrap();
        let within = std::time::Duration::from_secs(10);
        assert_eq!(
            said.recv_timeout(within).unwrap(),
            [
                APP,
                "Kestrel",
                "Refunds &lt;needs&gt; you",
                "default",
                crate::desktop_id()
            ]
        );
        let next = || events.recv_timeout(within).unwrap();
        assert_eq!(next(), ("Shown(4)".into(), None));
        click.send(()).unwrap();
        assert_eq!(next(), ("Clicked(4)".into(), Some("token-7".into())));
        zbus::block_on(desktop.release_name(NOTIFICATIONS)).unwrap();
    }

    fn supply(root: &Path, name: &str, files: &[(&str, &str)]) {
        let folder = root.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        for (file, text) in files {
            std::fs::write(folder.join(file), format!("{text}\n")).unwrap();
        }
    }

    #[test]
    fn is_on_battery_only_with_its_own_battery_discharging_and_nothing_plugged_in() {
        let root = tempfile::tempdir().unwrap();
        assert!(!on_battery(root.path()));
        supply(
            root.path(),
            "BAT0",
            &[("type", "Battery"), ("status", "Discharging")],
        );
        supply(
            root.path(),
            "hidpp_battery_0",
            &[
                ("type", "Battery"),
                ("scope", "Device"),
                ("status", "Discharging"),
            ],
        );
        assert!(on_battery(root.path()));
        supply(root.path(), "AC", &[("type", "Mains"), ("online", "1")]);
        assert!(!on_battery(root.path()));
        supply(root.path(), "AC", &[("type", "Mains"), ("online", "0")]);
        assert!(on_battery(root.path()));
        let desktop = tempfile::tempdir().unwrap();
        supply(
            desktop.path(),
            "hidpp_battery_0",
            &[
                ("type", "Battery"),
                ("scope", "Device"),
                ("status", "Discharging"),
            ],
        );
        assert!(!on_battery(desktop.path()));
    }

    #[test]
    fn finds_the_portal_s_request_where_the_portal_puts_it() {
        assert_eq!(
            request_path(":1.42", "althar_00ff"),
            "/org/freedesktop/portal/desktop/request/1_42/althar_00ff"
        );
        assert_eq!(escaped("a <b> & c"), "a &lt;b&gt; &amp; c");
    }
}
