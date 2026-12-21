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
    let _ = std::thread::Builder::new()
        .name("althar-color-scheme".into())
        .spawn(move || {
            if zbus::block_on(follow(&changed)).is_err() {
                changed(None);
            }
        });
}

#[cfg(target_os = "linux")]
async fn follow(changed: &(impl Fn(Option<Scheme>) + Send)) -> zbus::Result<()> {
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
    let read = |method: &'static str| {
        let bus = bus.clone();
        async move {
            let answer = bus
                .call_method(
                    Some(PORTAL),
                    PORTAL_PATH,
                    Some(SETTINGS),
                    method,
                    &(NAMESPACE, KEY),
                )
                .await?;
            let value = answer.body().deserialize::<OwnedValue>()?;
            zbus::Result::Ok(scheme_in(&value))
        }
    };
    let first = match read("ReadOne").await {
        Ok(scheme) => scheme,
        Err(_) => read("Read").await.unwrap_or(None),
    };
    changed(first);
    while let Some(Ok(signal)) = signals.next().await {
        let Ok((namespace, key, value)) =
            signal.body().deserialize::<(String, String, OwnedValue)>()
        else {
            continue;
        };
        if namespace == NAMESPACE && key == KEY {
            changed(scheme_in(&value));
        }
    }
    Ok(())
}

/// Elsewhere there is no portal: the system's appearance is GPUI's to say.
#[cfg(not(target_os = "linux"))]
pub fn follow_scheme(changed: impl Fn(Option<Scheme>) + Send + 'static) {
    changed(None);
}

/// Whether Windows' taskbar is light (`SystemUsesLightTheme`): it follows the system's theme, not the apps', as
/// Electron's main reads it (`readSystemUsesLightTheme`); none where it can't be read.
#[cfg(windows)]
pub fn taskbar_light() -> Option<bool> {
    let key = windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .ok()?;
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
}
