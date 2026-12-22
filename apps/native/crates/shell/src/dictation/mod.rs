//! Dictation (ADR-017; `main/system/dictation.ts` and the window's `recorder.ts`): the microphone, asked of the system
//! and heard while the person speaks ([`microphone`], [`recording`]), and the speech process that brings the model down
//! and turns speech into text ([`speech`]). Nothing goes over the network but the model's download, nothing said is
//! written to disk, and there is one model for every window.

pub mod microphone;
pub mod recording;
pub mod speech;

use std::io;
use std::path::PathBuf;

use microphone::{Microphone, Permission};
use recording::{Frame, Recording, Refused};
pub use speech::{Going, Presence, Stopped};
use speech::{Speech, SpeechOptions};

use crate::system::open::open_external;

/// Which of the system's settings to open: its microphone privacy, or its sound input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPane {
    Privacy,
    Sound,
}

/// The system's own settings, where it has a way to open them.
fn settings_url(platform: &str, pane: SettingsPane) -> Option<&'static str> {
    Some(match (platform, pane) {
        ("macos", SettingsPane::Privacy) => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
        }
        ("macos", SettingsPane::Sound) => {
            "x-apple.systempreferences:com.apple.preference.sound?input"
        }
        ("windows", SettingsPane::Privacy) => "ms-settings:privacy-microphone",
        ("windows", SettingsPane::Sound) => "ms-settings:sound",
        _ => return None,
    })
}

/// How dictation stands: the window's `DictationState`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub microphone: Permission,
    pub model: Presence,
    pub model_name: &'static str,
    pub downloading: bool,
    /// Whether the system has settings Althar can open.
    pub settings: bool,
}

pub struct DictationOptions {
    pub node: PathBuf,
    /// `speech/speech.js`.
    pub script: PathBuf,
    /// The folder models are kept in: `speech` in the profile.
    pub models: PathBuf,
    /// The end-to-end tests' stand-in model: it comes down at once and hears the same words every time.
    pub fake_model: bool,
    /// The end-to-end tests' microphone, a tone: the system is never asked about it.
    pub fake_microphone: bool,
}

/// Dictation, for every window: clones are the same. All but `standing`'s callers may wait on the speech process or the
/// system, so nothing here is called on a thread that answers the person.
#[derive(Clone)]
pub struct Dictation {
    speech: Speech,
    fake_microphone: bool,
}

impl Dictation {
    /// `told` hears how the model's download goes, for every window to say.
    pub fn new(options: DictationOptions, told: impl Fn(Going) + Send + Sync + 'static) -> Self {
        Dictation {
            speech: Speech::new(
                SpeechOptions {
                    node: options.node,
                    script: options.script,
                    models: options.models,
                    fake: options.fake_model,
                },
                told,
            ),
            fake_microphone: options.fake_microphone,
        }
    }

    pub fn speech(&self) -> &Speech {
        &self.speech
    }

    pub fn standing(&self) -> Standing {
        let (model, downloading) = self.speech.standing();
        Standing {
            microphone: self.permission(),
            model,
            model_name: speech::MODEL.name,
            downloading,
            settings: settings_url(std::env::consts::OS, SettingsPane::Privacy).is_some(),
        }
    }

    fn permission(&self) -> Permission {
        if self.fake_microphone {
            Permission::Granted
        } else {
            microphone::permission()
        }
    }

    /// Asks the system for the microphone where it asks (macOS, once), and waits for the person; elsewhere, what it
    /// allows.
    pub fn allow(&self) -> bool {
        match self.permission() {
            Permission::Granted => true,
            Permission::Denied => false,
            Permission::Ask => microphone::ask(),
        }
    }

    /// The microphones there are, by the names the system gives them; none before Althar may use one.
    pub fn microphones(&self) -> Vec<Microphone> {
        if self.fake_microphone || self.permission() != Permission::Granted {
            return Vec::new();
        }
        microphone::microphones()
    }

    /// Hears the microphone chosen, or the system's default where none is chosen or it is gone. `on_frame` hears each
    /// moment, about fifteen times a second, on the audio's own thread: it hands it on, and does nothing else there.
    pub fn record(
        &self,
        chosen: Option<&str>,
        on_frame: impl Fn(Frame) + Send + Sync + 'static,
    ) -> Result<Recording, Refused> {
        let open = if self.fake_microphone {
            microphone::tone
        } else {
            microphone::open
        };
        Recording::start(open, chosen, on_frame)
    }

    /// Opens the system's microphone privacy or sound settings; false where there are none to open.
    pub fn open_settings(&self, pane: SettingsPane) -> io::Result<bool> {
        let Some(url) = settings_url(std::env::consts::OS, pane) else {
            return Ok(false);
        };
        open_external(url)?;
        Ok(true)
    }

    /// Stops the speech process, as the app quits.
    pub fn stop(&self) {
        self.speech.stop();
    }
}
