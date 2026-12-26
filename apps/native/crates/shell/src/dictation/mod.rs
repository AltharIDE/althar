//! Dictation (ADR-017; `main/system/dictation.ts` and the window's `recorder.ts`): the microphone, asked of the system
//! and heard while the person speaks ([`microphone`], [`recording`]), and the speech process that brings the model down
//! and turns speech into text ([`speech`]). Nothing goes over the network but the model's download, nothing said is
//! written to disk, and there is one model for every window.

pub mod microphone;
pub mod recording;
pub mod speech;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use althar_client::dictation::{
    Dictates, Frame, Going, Microphone, Permission, RATE, Records, Refused, SettingsPane, Standing,
};
use async_channel::{Receiver, Sender};
use futures_lite::future::BoxedLocal;
use recording::Recording;
use speech::{Speech, SpeechOptions};

use crate::system::open::open_external;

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
    /// Has what Althar plays itself make no sound, until what it gives is dropped: asked as each recording starts, and
    /// let go as it ends. The microphone would hear it, and the model write its words down: measured, a loudspeaker alone gave
    /// 516 words in four minutes, while Chromium's
    /// processing gained next to nothing against a fan or for a quiet voice (docs/plans/native.md).
    pub hush: Hush,
}

/// Holds what Althar plays silent while it lives.
pub type Hushed = Box<dyn std::any::Any + Send + Sync>;
pub type Hush = Arc<dyn Fn() -> Hushed + Send + Sync>;

/// Dictation, for every window: clones are the same. What waits on the speech process or the system does so on a thread
/// of its own.
#[derive(Clone)]
pub struct Dictation {
    speech: Speech,
    fake_microphone: bool,
    hush: Hush,
    listening: Arc<Mutex<Vec<Sender<Going>>>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// Does `work` on a thread of its own; `otherwise` where there is none to be had, or it panicked.
fn off<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    otherwise: impl FnOnce() -> T + 'static,
) -> BoxedLocal<T> {
    let (done, answer) = async_channel::bounded(1);
    let started = thread::Builder::new()
        .name("althar-dictation".into())
        .spawn(move || {
            let _ = done.send_blocking(work());
        });
    Box::pin(async move {
        match started.map(|_| answer) {
            Ok(answer) => answer.recv().await.unwrap_or_else(|_| otherwise()),
            Err(_) => otherwise(),
        }
    })
}

fn stopped<T>() -> Result<T, String> {
    Err(speech::stopped_words())
}

impl Dictation {
    pub fn new(options: DictationOptions) -> Self {
        let listening: Arc<Mutex<Vec<Sender<Going>>>> = Arc::default();
        let telling = listening.clone();
        let speech = SpeechOptions {
            node: options.node,
            script: options.script,
            models: options.models,
            fake: options.fake_model,
        };
        Dictation {
            speech: Speech::new(speech, move |going| {
                locked(&telling).retain(|to| to.try_send(going.clone()).is_ok());
            }),
            fake_microphone: options.fake_microphone,
            hush: options.hush,
            listening,
        }
    }

    fn permission(&self) -> Permission {
        if self.fake_microphone {
            Permission::Granted
        } else {
            microphone::permission()
        }
    }

    fn stands(&self) -> Standing {
        let (model, downloading) = self.speech.standing();
        Standing {
            microphone: self.permission(),
            model,
            model_name: speech::MODEL.name,
            downloading,
            settings: settings_url(std::env::consts::OS, SettingsPane::Privacy).is_some(),
        }
    }

    /// Stops the speech process, as the app quits.
    pub fn stop(&self) {
        self.speech.stop();
    }
}

impl Dictates for Dictation {
    fn standing(&self) -> BoxedLocal<Standing> {
        let dictation = self.clone();
        let nothing = Standing {
            microphone: Permission::Denied,
            model: speech::presence(std::path::Path::new("")),
            model_name: speech::MODEL.name,
            downloading: false,
            settings: false,
        };
        off(move || dictation.stands(), move || nothing)
    }

    /// Waits for the person where the system asks them (macOS, once ever); elsewhere, what it allows.
    fn allow(&self) -> BoxedLocal<bool> {
        let dictation = self.clone();
        let allow = move || match dictation.permission() {
            Permission::Granted => true,
            Permission::Denied => false,
            Permission::Ask => microphone::ask(),
        };
        off(allow, || false)
    }

    fn microphones(&self) -> BoxedLocal<Vec<Microphone>> {
        let dictation = self.clone();
        let list = move || {
            if dictation.fake_microphone || dictation.permission() != Permission::Granted {
                return Vec::new();
            }
            microphone::microphones()
        };
        off(list, Vec::new)
    }

    fn download(&self) -> BoxedLocal<Result<(), String>> {
        let speech = self.speech.clone();
        off(move || speech.download(), stopped)
    }

    fn cancel(&self) -> BoxedLocal<Result<(), String>> {
        let speech = self.speech.clone();
        off(move || speech.cancel(), stopped)
    }

    fn remove(&self) -> BoxedLocal<Result<(), String>> {
        let speech = self.speech.clone();
        off(move || speech.remove(), stopped)
    }

    fn prepare(&self) -> BoxedLocal<Result<(), String>> {
        let speech = self.speech.clone();
        off(move || speech.prepare(), stopped)
    }

    fn transcribe(&self, samples: Vec<f32>) -> BoxedLocal<Result<String, String>> {
        let speech = self.speech.clone();
        off(move || speech.transcribe(&samples, RATE), stopped)
    }

    fn record(
        &self,
        chosen: Option<String>,
        frames: Sender<Frame>,
    ) -> BoxedLocal<Result<Box<dyn Records>, Refused>> {
        let open = if self.fake_microphone {
            microphone::played
        } else {
            microphone::open
        };
        let hush = self.hush.clone();
        let start = move || {
            // Before the microphone opens, so it hears none of it.
            Recording::start(open, chosen.as_deref(), hush(), move |frame| {
                let _ = frames.try_send(frame);
            })
            .map(|recording| Box::new(recording) as Box<dyn Records>)
        };
        off(start, || Err(Refused::Broken(String::new())))
    }

    fn open_settings(&self, pane: SettingsPane) -> BoxedLocal<bool> {
        let Some(url) = settings_url(std::env::consts::OS, pane) else {
            return Box::pin(async { false });
        };
        off(move || open_external(url).is_ok(), || false)
    }

    fn listen(&self) -> Receiver<Going> {
        let (tell, told) = async_channel::unbounded();
        let mut listening = locked(&self.listening);
        // Those of composers gone since: a download, which would find them out, may never come.
        listening.retain(|one| !one.is_closed());
        listening.push(tell);
        told
    }
}

#[cfg(test)]
mod tests {
    use futures_lite::future::block_on;

    use super::*;

    /// Closed as the microphone was still opening, a window lets go of the recording it never got.
    #[test]
    fn what_althar_plays_sounds_again_where_who_asked_is_gone_before_it_starts() {
        use std::sync::mpsc;
        struct Says(mpsc::Sender<&'static str>);
        impl Drop for Says {
            fn drop(&mut self) {
                let _ = self.0.send("sounds");
            }
        }
        let folder = tempfile::tempdir().unwrap();
        let (say, said) = mpsc::channel();
        let say = Mutex::new(say);
        let dictation = Dictation::new(DictationOptions {
            node: "no-node".into(),
            script: "speech.js".into(),
            models: folder.path().to_owned(),
            fake_model: false,
            fake_microphone: true,
            hush: Arc::new(move || {
                let say = locked(&say).clone();
                let _ = say.send("silent");
                Box::new(Mutex::new(Says(say)))
            }),
        });
        let (frames, _heard) = async_channel::unbounded();
        drop(dictation.record(None, frames));
        let wait = std::time::Duration::from_secs(10);
        assert_eq!(said.recv_timeout(wait), Ok("silent"));
        assert_eq!(said.recv_timeout(wait), Ok("sounds"));
    }

    #[test]
    fn a_window_hears_the_tests_microphone_through_the_port() {
        let folder = tempfile::tempdir().unwrap();
        let dictation: Box<dyn Dictates> = Box::new(Dictation::new(DictationOptions {
            node: "no-node".into(),
            script: "speech.js".into(),
            models: folder.path().to_owned(),
            fake_model: false,
            fake_microphone: true,
            hush: Arc::new(|| Box::new(())),
        }));
        block_on(async {
            let standing = dictation.standing().await;
            assert_eq!(standing.microphone, Permission::Granted);
            assert!(!standing.model.ready && standing.model.got == 0);
            assert!(dictation.allow().await);
            let (tell, frames) = async_channel::unbounded();
            let recording = dictation.record(None, tell).await.unwrap();
            let frame = frames.recv().await.unwrap();
            assert!((frame.rms - 0.3 / 2f32.sqrt()).abs() < 0.01, "{frame:?}");
            assert!(recording.peek(0).len() >= frame.end);
            assert!(recording.stop().len() >= frame.end);
            // The recording gone, nothing more comes.
            while frames.recv().await.is_ok() {}
            let told = dictation.listen();
            assert!(dictation.download().await.is_err(), "there is no such Node");
            assert!(!dictation.standing().await.downloading);
            dictation.remove().await.unwrap();
            assert_eq!(told.recv().await, Ok(Going::Removed));
        });
    }

    #[test]
    fn each_system_opens_its_own_settings_and_linux_none() {
        for pane in [SettingsPane::Privacy, SettingsPane::Sound] {
            assert!(settings_url("macos", pane).unwrap().starts_with("x-apple."));
            assert!(
                settings_url("windows", pane)
                    .unwrap()
                    .starts_with("ms-settings:")
            );
            assert_eq!(settings_url("linux", pane), None);
        }
    }
}
