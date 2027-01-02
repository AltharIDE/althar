//! Dictation as the window has it (ADR-017; the renderer's `DictationHost` and `recorder.ts`), a port the shell answers
//! ([`Dictates`], `althar_shell::dictation`) and a test fakes: whether the microphone may be heard, the speech model and
//! how its download goes, a recording while the person speaks, and what was said, as text.

use async_channel::Receiver;
use futures_lite::future::BoxedLocal;

/// What a recording is heard at, and what the speech model hears.
pub const RATE: u32 = 16_000;

/// Whether the system lets Althar use the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Granted,
    /// It would ask (macOS, the first time).
    Ask,
    Denied,
}

/// A microphone, by its id and the name the system gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Microphone {
    pub id: String,
    pub label: String,
}

/// How much of the speech model is here, and whether all of it is, checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Presence {
    pub ready: bool,
    pub got: u64,
    pub size: u64,
}

/// How dictation stands on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub microphone: Permission,
    pub model: Presence,
    pub model_name: &'static str,
    pub downloading: bool,
    /// Whether the system has settings Althar can open.
    pub settings: bool,
}

/// Which of the system's settings to open: its microphone privacy, or its sound input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPane {
    Privacy,
    Sound,
}

/// Why a download stopped short, other than being cancelled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// The connection dropped, or nothing answered.
    Network,
    /// The disk hasn't the room: how much it needs, and how much there is.
    Space { need: u64, free: u64 },
    /// What came down isn't the model.
    Damaged,
}

/// How a download goes, or that the model went: every window hears it, since there is one model for all of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Going {
    Progress { got: u64, size: u64 },
    Downloaded,
    Stopped { why: Stopped, got: u64, size: u64 },
    Cancelled,
    Removed,
}

/// A moment of a recording, about fifteen a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// How loud it looks, 0 to 1, for the bars.
    pub level: f32,
    /// How loud it is.
    pub rms: f32,
    /// How many samples there are so far, `RATE` a second.
    pub end: usize,
}

/// Why a microphone can't be heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The system doesn't let Althar.
    Denied,
    /// There is none, or not the one asked for.
    Missing,
    /// Anything else, as the system says it.
    Broken(String),
}

/// What is being heard, until it is stopped, or dropped, which keeps nothing. None of it waits.
pub trait Records: Send {
    /// What has been heard from sample `from` on, while it goes on.
    fn peek(&self, from: usize) -> Vec<f32>;
    /// Stops, and hands over all that was heard.
    fn stop(self: Box<Self>) -> Vec<f32>;
    /// Goes on from another microphone, or the system's default, keeping what was heard. Where it can't be had, it goes
    /// on as it was.
    fn use_microphone(&self, chosen: Option<String>);
}

/// Dictation on this computer. What fails is in words the window shows.
pub trait Dictates {
    fn standing(&self) -> BoxedLocal<Standing>;
    /// Asks the system for the microphone where it asks; whether it may be heard.
    fn allow(&self) -> BoxedLocal<bool>;
    /// The microphones there are, by the names the system gives them; none before Althar may use one.
    fn microphones(&self) -> BoxedLocal<Vec<Microphone>>;
    /// Starts bringing the model down, or carries on from where it stopped: how it goes is heard ([`Self::listen`]).
    fn download(&self) -> BoxedLocal<Result<(), String>>;
    /// Stops the download and keeps nothing of it.
    fn cancel(&self) -> BoxedLocal<Result<(), String>>;
    /// Removes the model, to free its space.
    fn remove(&self) -> BoxedLocal<Result<(), String>>;
    /// Loads the model, so the first words are written down without the wait.
    fn prepare(&self) -> BoxedLocal<Result<(), String>>;
    /// What was said, as text, from samples at [`RATE`].
    fn transcribe(&self, samples: Vec<f32>) -> BoxedLocal<Result<String, String>>;
    /// Hears the microphone chosen, or the system's default where none is chosen or it is gone. Each moment comes on
    /// `frames`.
    fn record(
        &self,
        chosen: Option<String>,
        frames: async_channel::Sender<Frame>,
    ) -> BoxedLocal<Result<Box<dyn Records>, Refused>>;
    /// Opens the system's settings; false where there are none to open.
    fn open_settings(&self, pane: SettingsPane) -> BoxedLocal<bool>;
    /// How the model's download goes, from now on.
    fn listen(&self) -> Receiver<Going>;
}
