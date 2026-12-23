//! What a page beside the conversation may do, decided before the engine acts (ADR-100): where a navigation, a
//! redirect or a pop-up goes, which web permissions it gets (none, but writing what the person copies), and what
//! becomes of a download. Pure, so each rule is tested on its own.
//!
//! Ports `apps/desktop/src/main/browser/guards.ts`; `pages.ts`, which hangs these on Electron's session and
//! contents, has no counterpart here: the helper process hangs them on CEF's handlers.

use crate::addresses::{FrameKind, Refusal, SignInService, refusal_of, sign_in_of};

/// Where a navigation goes: on, refused where it was, or out to the person's browser for a sign-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Go,
    Refuse(Refusal),
    SignIn(SignInService),
}

/// A navigation of the page or a frame in it, a redirect included: only web pages, and a sign-in of Althar's services goes outside.
pub fn navigation(address: &str, at: FrameKind) -> Verdict {
    if let Some(refusal) = refusal_of(address, at) {
        return Verdict::Refuse(refusal);
    }
    // A frame that signs in (an embedded sign-in) is left alone: it can't take the page anywhere, and what it shows is the page's.
    let service = if at == FrameKind::Top {
        sign_in_of(address)
    } else {
        None
    };
    service.map_or(Verdict::Go, Verdict::SignIn)
}

/// A pop-up the page opens (`window.open`, a link to a new tab): never a window of its own. A web page opens in the
/// same view; a sign-in in the person's browser; anything else is refused.
pub fn pop_up(address: &str) -> Verdict {
    navigation(address, FrameKind::Top)
}

/// What a refused permission is, in the person's words, where the page asked for something they'd notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    Camera,
    Microphone,
    CameraAndMicrophone,
    Location,
    Notifications,
    Clipboard,
    MidiDevices,
    Screen,
}

impl Asked {
    /// The words the line under the bar uses.
    pub fn as_str(self) -> &'static str {
        match self {
            Asked::Camera => "camera",
            Asked::Microphone => "microphone",
            Asked::CameraAndMicrophone => "camera and microphone",
            Asked::Location => "location",
            Asked::Notifications => "notifications",
            Asked::Clipboard => "clipboard",
            Asked::MidiDevices => "MIDI devices",
            Asked::Screen => "screen",
        }
    }
}

/// The one web permission a page gets: writing to the clipboard what the person copies with a press (a docs page's
/// Copy), sanitized, as any browser lets a page. Every other request and check is refused: the camera, the
/// microphone, location, notifications, reading the clipboard, devices, the screen, full screen, pointer lock and
/// whatever Chromium adds later.
pub fn allowed(permission: &str) -> bool {
    permission == "clipboard-sanitized-write"
}

/// What a refused request asked for, as the line under the bar says it; `None` where it needs no line.
pub fn asked_of(permission: &str, media_types: &[&str]) -> Option<Asked> {
    match permission {
        "media" => {
            let video = media_types.contains(&"video");
            let audio = media_types.contains(&"audio");
            match (video, audio) {
                (true, true) => Some(Asked::CameraAndMicrophone),
                (true, false) => Some(Asked::Camera),
                (false, true) => Some(Asked::Microphone),
                (false, false) => None,
            }
        }
        "geolocation" => Some(Asked::Location),
        "notifications" => Some(Asked::Notifications),
        "clipboard-read" => Some(Asked::Clipboard),
        "midi" | "midiSysex" => Some(Asked::MidiDevices),
        "display-capture" => Some(Asked::Screen),
        _ => None,
    }
}

/// A download the page starts: never kept here. One from a web address is offered to the person's browser, which
/// keeps it where they keep downloads; one made by the page itself (`blob:`, `data:`) can't go anywhere else, and is
/// only refused.
pub fn download_offered(address: &str) -> Option<String> {
    refusal_of(address, FrameKind::Top)
        .is_none()
        .then(|| address.to_string())
}

/// The name of a download that says none, by its address.
pub fn name_of(address: &str) -> String {
    let path = address.split(['?', '#']).next().unwrap_or("");
    let last = path.rsplit('/').find(|part| !part.is_empty());
    last.unwrap_or("download").to_owned()
}

/// A file link pressed on a web page never becomes a navigation: Chromium blocks it in the page and only says so in
/// its console. That saying is read, so the line under the bar says it too. A page can write the same words to its
/// console; all that does is show the same line.
pub fn blocked_file(level: &str, message: &str) -> bool {
    level == "error" && message.starts_with("Not allowed to load local resource: file:")
}
