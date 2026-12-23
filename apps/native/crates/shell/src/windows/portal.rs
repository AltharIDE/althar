//! The desktop's colour scheme as the Settings portal says it, read and followed over the session bus: what Electron's
//! main reads by running `gdbus call` and `gdbus monitor` (apps/desktop/src/main/windows/colorScheme.ts,
//! `watchColorScheme`), read here with zbus as the shell's notifications are. It decides whether the tray's panel is
//! dark ([`dark_panel`](super::scheme::dark_panel)), so the mark is drawn light on it, and follows the person switching.
//!
//! `ReadOne` where the portal has it (version 2), else `Read`, whose answer older portals wrap in a second variant.
//! Where there is no portal (no desktop, or one that keeps none) the scheme is unknown, as Electron's is.

use super::scheme::Scheme;

/// The portal's name, path and interface, and the setting.
pub const PORTAL: &str = "org.freedesktop.portal.Desktop";
pub const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
pub const SETTINGS: &str = "org.freedesktop.portal.Settings";
pub const NAMESPACE: &str = "org.freedesktop.appearance";
pub const KEY: &str = "color-scheme";

/// The scheme in what the portal answered: a number, perhaps in a variant or two.
#[cfg(target_os = "linux")]
pub fn scheme_in(value: &zbus::Variant<'_>) -> Option<Scheme> {
    use zbus::Variant as Value;
    match value {
        Value::Variant(inner) => scheme_in(inner),
        Value::U32(number) => Scheme::from_number(u64::from(*number)),
        Value::U8(number) => Scheme::from_number(u64::from(*number)),
        Value::I32(number) => u64::try_from(*number).ok().and_then(Scheme::from_number),
        Value::U64(number) => Scheme::from_number(*number),
        _ => None,
    }
}

/// Reads the scheme now, then calls `changed` with each change, on a thread of its own for as long as the app runs;
/// `changed` hears the first reading too (none where there is no portal).
#[cfg(target_os = "linux")]
pub fn follow_scheme(changed: impl Fn(Option<Scheme>) + Send + 'static) {
    follow_settings("althar-color-scheme", &[(NAMESPACE, KEY)], move |_, value| {
        changed(value.and_then(scheme_in));
    });
}

/// A setting of the portal's, by its namespace and key.
pub type Setting = (&'static str, &'static str);

/// Reads `settings` now, then hears each change of them, on a thread of its own named `name` for as long as the app runs:
/// `changed` is told which it is, and what it is now; nothing where the portal hasn't it, or there is no portal.
#[cfg(target_os = "linux")]
pub fn follow_settings(
    name: &str,
    settings: &'static [Setting],
    changed: impl Fn(Setting, Option<&zbus::Variant<'_>>) + Send + 'static,
) {
    let _ = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let mut failures = 0;
            // The bus, or the portal's, may go and come back: followed again, each wait longer than the last, as
            // Electron starts its monitor again.
            loop {
                let started = std::time::Instant::now();
                if zbus::block_on(follow(settings, &changed)).is_err() && failures == 0 {
                    for setting in settings {
                        changed(*setting, None);
                    }
                }
                if started.elapsed() > std::time::Duration::from_secs(30) {
                    failures = 0;
                }
                std::thread::sleep(super::scheme::restart_after(failures));
                failures += 1;
            }
        });
}

/// The scheme the portal says now, waited for no longer than `within`: for the first window of a first launch.
#[cfg(target_os = "linux")]
pub fn first_scheme(within: std::time::Duration) -> Option<Scheme> {
    let (say, said) = std::sync::mpsc::channel();
    let asked = std::thread::Builder::new()
        .name("althar-first-scheme".into())
        .spawn(move || {
            let read = async {
                let bus = zbus::Connection::session().await?;
                let scheme = read_setting(&bus, (NAMESPACE, KEY)).await?;
                zbus::Result::Ok(scheme_in(&scheme))
            };
            let _ = say.send(zbus::block_on(read).ok().flatten());
        });
    asked.ok()?;
    said.recv_timeout(within).ok().flatten()
}

/// A setting as the portal says it: `ReadOne`, else the older `Read`.
#[cfg(target_os = "linux")]
async fn read_setting(
    bus: &zbus::Connection,
    setting: Setting,
) -> zbus::Result<zbus::OwnedVariant> {
    let read = |method: &'static str| async move {
        let answer = bus
            .call_method(
                Some(PORTAL),
                PORTAL_PATH,
                Some(SETTINGS),
                method,
                &setting,
            )
            .await?;
        answer.body().deserialize::<zbus::OwnedVariant>()
    };
    match read("ReadOne").await {
        Ok(value) => Ok(value),
        Err(_) => read("Read").await,
    }
}

#[cfg(target_os = "linux")]
async fn follow(
    settings: &'static [Setting],
    changed: &(impl Fn(Setting, Option<&zbus::Variant<'_>>) + Send),
) -> zbus::Result<()> {
    use futures_lite::StreamExt;
    use zbus::OwnedVariant as OwnedValue;
    use zbus::message::Type;
    use zbus::{Connection, MatchRule, MessageStream};

    let bus = Connection::session().await?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(SETTINGS)
        .member("SettingChanged")
        .path(PORTAL_PATH)
        .build()?;
    // Listening before the first reading, so a switch between the two isn't lost.
    let mut signals = MessageStream::for_match_rule(rule, &bus, None).await?;
    for setting in settings {
        let first = read_setting(&bus, *setting).await.ok();
        changed(*setting, first.as_deref());
    }
    while let Some(Ok(signal)) = signals.next().await {
        let Ok((namespace, key, value)) =
            signal.body().deserialize::<(String, String, OwnedValue)>()
        else {
            continue;
        };
        let of = (settings.iter()).find(|(space, name)| *space == namespace && *name == key);
        if let Some(setting) = of {
            changed(*setting, Some(&value));
        }
    }
    Ok(())
}

/// Elsewhere there is no portal: the system's appearance is GPUI's to say.
#[cfg(not(any(target_os = "linux", windows)))]
pub fn follow_scheme(changed: impl Fn(Option<Scheme>) + Send + 'static) {
    changed(None);
}

/// Where Windows keeps what the person chose of its look.
#[cfg(windows)]
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// On Windows there is no portal either, and the taskbar's shade is its own ([`taskbar_light`]): `changed` hears nothing
/// of a scheme, now and as the person changes the system's look, so what sits on the taskbar is drawn again.
#[cfg(windows)]
pub fn follow_scheme(changed: impl Fn(Option<Scheme>) + Send + 'static) {
    use windows_sys::Win32::System::Registry::{
        REG_NOTIFY_CHANGE_LAST_SET, RegNotifyChangeKeyValue,
    };

    changed(None);
    let _ = std::thread::Builder::new()
        .name("althar-taskbar-theme".into())
        .spawn(move || {
            let Ok(key) = windows_registry::CURRENT_USER.open(PERSONALIZE) else {
                return;
            };
            let mut light = taskbar_light();
            // SAFETY: the key is open for as long as the thread runs; without an event, the call returns once one of its
            // values changed.
            while unsafe {
                RegNotifyChangeKeyValue(
                    key.as_raw().cast(),
                    0,
                    REG_NOTIFY_CHANGE_LAST_SET,
                    std::ptr::null_mut(),
                    0,
                )
            } == 0
            {
                let now = taskbar_light();
                if std::mem::replace(&mut light, now) != now {
                    changed(None);
                }
            }
        });
}

/// Whether Windows' taskbar is light (`SystemUsesLightTheme`): it follows the system's theme, not the apps', as
/// Electron's main reads it (`readSystemUsesLightTheme`); none where it can't be read.
#[cfg(windows)]
pub fn taskbar_light() -> Option<bool> {
    let key = windows_registry::CURRENT_USER.open(PERSONALIZE).ok()?;
    key.get_u32("SystemUsesLightTheme")
        .ok()
        .map(|light| light != 0)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use zbus::Variant as Value;

    #[test]
    fn reads_the_scheme_however_many_variants_the_portal_wraps_it_in() {
        assert_eq!(scheme_in(&Value::U32(1)), Some(Scheme::Dark));
        assert_eq!(
            scheme_in(&Value::Variant(Box::new(Value::U32(2)))),
            Some(Scheme::Light)
        );
        assert_eq!(
            scheme_in(&Value::Variant(Box::new(Value::Variant(Box::new(
                Value::U32(0)
            ))))),
            Some(Scheme::NoPreference)
        );
        assert_eq!(scheme_in(&Value::U32(7)), None);
        assert_eq!(scheme_in(&Value::from("dark")), None);
    }

    /// On a session bus of its own: `dbus-run-session -- cargo test -p althar-shell --lib a_portal -- --ignored`.
    #[test]
    #[ignore = "needs a session bus of its own, whose portal it is"]
    fn a_portal_is_heard_within_the_wait_and_one_that_says_nothing_holds_no_window() {
        use futures_lite::StreamExt;
        let within = std::time::Duration::from_millis(1500);
        assert_eq!(first_scheme(within), None, "no portal");

        let (ready, up) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            zbus::block_on(async {
                let bus = zbus::Connection::session().await.unwrap();
                let mut calls = zbus::MessageStream::from(&bus);
                bus.request_name(PORTAL).await.unwrap();
                ready.send(()).unwrap();
                let mut asked = 0;
                while let Some(Ok(call)) = calls.next().await {
                    if call
                        .header()
                        .member()
                        .is_none_or(|member| member != "ReadOne")
                    {
                        continue;
                    }
                    asked += 1;
                    // The first is answered; the second never is.
                    if asked == 1 {
                        bus.reply(&call.header(), &Value::U32(1)).await.unwrap();
                    }
                }
            });
        });
        up.recv().unwrap();
        assert_eq!(first_scheme(within), Some(Scheme::Dark));
        let started = std::time::Instant::now();
        assert_eq!(first_scheme(within), None);
        assert!(started.elapsed() < within * 2);
    }
}
