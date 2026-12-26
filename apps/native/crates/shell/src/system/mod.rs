//! What the window asks of the system around it, and what the runtime asks the system for (apps/desktop/src/main/system/):
//! the runtime's secrets sealed with the keyring ([`sealing`], as Chromium's OSCrypt seals, [`oscrypt`]; KWallet's own calls, `kwallet`); the icon the
//! person gave the app ([`icons`]); the Mac's alert sounds a notification can play ([`sounds`]); a token on the
//! clipboard ([`clipboard`]); the proxies its settings say
//! ([`proxies`]); which graphics drivers a Linux computer needs (`graphics`); whether its connection is counted ([`metered`]); and links and files opened with the system ([`open`]). Electron's hand-written D-Bus
//! client (`sessionBus.ts`) is zbus here, used where each service talks to the session bus. Dictation is [`crate::dictation`].

pub mod clipboard;
#[cfg(target_os = "linux")]
pub mod graphics;
pub mod icons;
pub mod keyring_asks;
#[cfg(target_os = "linux")]
mod kwallet;
pub mod metered;
pub mod open;
pub mod oscrypt;
pub mod proxies;
pub mod sealing;
#[cfg(target_os = "linux")]
mod secret_portal;
pub mod sounds;
