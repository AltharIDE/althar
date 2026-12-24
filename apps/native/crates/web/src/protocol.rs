//! What the window and the web content helper say to each other: one JSON object a line, the window's on the helper's
//! stdin and the helper's on its stdout. A page's pixels never travel here; they go over shared memory
//! ([`crate::frames`]), and a line only says which slot of which mapping holds the newest frame.
//!
//! Every line is read as untrusted, as anything crossing a process is: a line that doesn't parse is dropped and said,
//! never a reason to stop.

use serde::{Deserialize, Serialize};

use crate::tunnels::Way;

/// A page as both ends name it: the window picks the number, once per page, and never reuses it while the helper runs.
pub type PageId = u32;

/// What a page is for, which decides what it may reach and what it keeps (Electron's sessions in `browser/main.ts`,
/// `screenshotWindow.ts` and `canvases/views.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Purpose {
    /// A page beside a conversation: its owner's cookies and storage, kept on disk under the owner's folder.
    Beside,
    /// An offscreen screenshot: nothing kept, nothing granted, nothing downloaded; no frame of it goes where `allowed`
    /// doesn't.
    Shot,
    /// A run on a worker, in a window of its own: nothing kept, granted, opened or downloaded, and no request of it, not
    /// only of its frames, goes where `allowed` doesn't.
    Preview,
    /// An HTML canvas (`althar-canvas://`): no request reaches one of Althar's own listeners.
    Canvas,
}

/// Which mouse button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Button {
    Left,
    Middle,
    Right,
}

/// What a mouse did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MouseKind {
    Move,
    Down,
    Up,
    Leave,
}

/// Something dragged over a page: over it, gone from it, or let go on it; and one of the page's own, gone out of the window
/// for other apps to take.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DragKind {
    Over,
    Leave,
    Drop,
    Out,
}

/// What a key did: pressed, let go, or the character it typed (Chromium's `RawKeyDown`, `KeyUp` and `Char`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyKind {
    Down,
    Up,
    Char,
}

/// The modifiers held, as bits Chromium's `EVENTFLAG_*` uses, so the helper passes them on as they are.
pub mod modifiers {
    pub const SHIFT: u32 = 1 << 1;
    pub const CONTROL: u32 = 1 << 2;
    pub const ALT: u32 = 1 << 3;
    pub const LEFT_BUTTON: u32 = 1 << 4;
    pub const MIDDLE_BUTTON: u32 = 1 << 5;
    pub const RIGHT_BUTTON: u32 = 1 << 6;
    pub const COMMAND: u32 = 1 << 7;
}

/// What the window asks of the helper.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum ToHelper {
    /// Opens a page at an address, `width` by `height` points at `scale`, drawing into the mapping at `frames`.
    #[serde(rename_all = "camelCase")]
    Open {
        page: PageId,
        url: String,
        width: u32,
        height: u32,
        scale: f32,
        purpose: Purpose,
        /// Where the page's frames go (a file the window made, [`crate::frames::Frames::create`]).
        frames: String,
        /// For a page beside a conversation, where its owner's cookies and storage are kept; none keeps nothing.
        #[serde(default)]
        profile: Option<String>,
        /// The first page of its profile since Althar started: what the profile keeps only until Althar quits goes first.
        #[serde(default)]
        fresh: bool,
        /// The ports Althar's own listeners have on this computer, which no request of the page may reach.
        #[serde(default)]
        listening: Vec<u16>,
        /// For a shot, the only origins a frame of it may be at; empty is any.
        #[serde(default)]
        allowed: Vec<String>,
        /// The tunnels to runs on workers its requests may go to, as [`ToHelper::Ways`] says them after.
        #[serde(default)]
        ways: Vec<Way>,
        /// For a canvas, the port of the one way out its pages have (`gate`).
        #[serde(default)]
        gate: Option<u16>,
    },
    /// A new size; where the frames outgrow their mapping, the window made a larger one at `frames`.
    Resize {
        page: PageId,
        width: u32,
        height: u32,
        scale: f32,
        #[serde(default)]
        frames: Option<String>,
    },
    Navigate {
        page: PageId,
        url: String,
    },
    /// An agent is at work on it, or no longer: a page that asks to stay is left all the same as an agent's action leaves
    /// it, where the person's own leaving is the page's to stop.
    Working {
        page: PageId,
        working: bool,
    },
    /// Forgets the names and passwords the page's profile gave sites that asked for them (HTTP authentication).
    ForgetSignIns {
        page: PageId,
    },
    /// `back`, `forward`, `reload` or `stop`.
    Move {
        page: PageId,
        to: String,
    },
    #[serde(rename_all = "camelCase")]
    Mouse {
        page: PageId,
        kind: MouseKind,
        x: f32,
        y: f32,
        #[serde(default)]
        button: Option<Button>,
        #[serde(default)]
        clicks: u32,
        #[serde(default)]
        modifiers: u32,
    },
    /// The tunnels to runs on workers the page opened, whose secrets its requests to them carry
    /// ([`crate::tunnels::carries`]): said before the page goes to one.
    Ways {
        page: PageId,
        ways: Vec<Way>,
    },
    /// Whether the page says what it holds for assistive technology ([`FromHelper::Accessible`]): it costs, so only while
    /// something listens.
    Accessible {
        page: PageId,
        on: bool,
    },
    /// Files dragged over the page from outside Althar, by their paths, or words.
    Drag {
        page: PageId,
        kind: DragKind,
        x: f32,
        y: f32,
        files: Vec<String>,
        #[serde(default)]
        text: String,
        #[serde(default)]
        modifiers: u32,
    },
    Wheel {
        page: PageId,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        #[serde(default)]
        modifiers: u32,
    },
    /// A key, by its Windows key code (what Chromium reads on every platform), the platform's own code where known,
    /// and the character it typed.
    #[serde(rename_all = "camelCase")]
    Key {
        page: PageId,
        kind: KeyKind,
        key_code: i32,
        #[serde(default)]
        native: i32,
        #[serde(default)]
        character: Option<char>,
        #[serde(default)]
        modifiers: u32,
    },
    /// What an input method is composing, not yet committed, with what of it is selected (UTF-16 offsets into it);
    /// empty ends the composition with nothing.
    Compose {
        page: PageId,
        text: String,
        #[serde(default)]
        from: u32,
        #[serde(default)]
        to: u32,
    },
    /// Text an input method committed.
    Text {
        page: PageId,
        text: String,
    },
    Focus {
        page: PageId,
        focused: bool,
    },
    /// Shown or hidden: a hidden page draws nothing and its timers slow, as a hidden tab's do.
    Shown {
        page: PageId,
        shown: bool,
    },
    /// A page nobody looks at makes no sound.
    Muted {
        page: PageId,
    },
    /// Every page, those open and those opened after, makes no sound while it is so: one muted itself stays muted once it
    /// isn't.
    Silent {
        silent: bool,
    },
    /// A DevTools protocol message for the page (`{"id":…,"method":…,"params":…}`), as Electron's
    /// `webContents.debugger.sendCommand` sends one.
    Devtools {
        page: PageId,
        message: String,
    },
    /// The answer to a request the helper passed on ([`FromHelper::Request`]).
    Respond {
        request: u64,
        status: u16,
        #[serde(default)]
        headers: Vec<(String, String)>,
        /// The body as base64.
        #[serde(default)]
        body: String,
        /// How long the body is, where only its start came with this: the helper asks for the rest as the page reads it
        /// ([`FromHelper::More`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        length: Option<u64>,
    },
    /// The next of a body whose start was given, as base64: none where it stopped coming.
    Rest {
        request: u64,
        #[serde(default)]
        body: String,
    },
    /// What the person chose in the system's picker for the page's [`FromHelper::Choose`]: none is cancelled.
    Chosen {
        page: PageId,
        #[serde(default)]
        paths: Vec<String>,
    },
    /// The person's answer to the dialog the page shows: OK (`accept`) or Cancel, and a prompt's text.
    Answer {
        page: PageId,
        accept: bool,
        #[serde(default)]
        text: Option<String>,
    },
    Close {
        page: PageId,
    },
    /// Closes every page and ends the helper.
    Quit,
}

/// What the helper tells the window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "camelCase")]
pub enum FromHelper {
    /// CEF started; the helper takes pages.
    Ready {
        version: String,
    },
    /// A frame is in slot `slot` of the page's mapping, `width` by `height` pixels.
    Painted {
        page: PageId,
        slot: u32,
        width: u32,
        height: u32,
    },
    /// Where the page is and how it stands.
    #[serde(rename_all = "camelCase")]
    Address {
        page: PageId,
        url: String,
        can_back: bool,
        can_forward: bool,
        loading: bool,
    },
    Title {
        page: PageId,
        title: String,
    },
    /// The page starts dragging something of its own, and what of it another app could take: its words, their HTML, the web
    /// address it links to, and a file with the picture it is.
    Dragging {
        page: PageId,
        text: String,
        html: String,
        link: String,
        #[serde(default)]
        file: Option<String>,
    },
    /// What the page holds for assistive technology, as Chromium says it (JSON, read by [`crate::accessible`]): changes
    /// to its tree, or where its parts are now.
    Accessible {
        page: PageId,
        places: bool,
        said: String,
    },
    /// The cursor the page asks for, by CSS's name (`pointer`, `text`, `default`, …).
    Cursor {
        page: PageId,
        cursor: String,
    },
    /// What is selected in the page now, or nothing: on Linux, where another program may paste it with the middle button, and
    /// on a Mac, whose Edit menu reads it aloud.
    Selected {
        page: PageId,
        text: String,
    },
    /// A load failed: Chromium's error code and its words.
    Failed {
        page: PageId,
        url: String,
        code: i32,
        words: String,
    },
    /// A DevTools protocol answer or event from the page.
    Devtools {
        page: PageId,
        message: String,
    },
    /// The page asked to open another window: it is never opened; the window decides what to do with the address.
    Popup {
        page: PageId,
        url: String,
    },
    /// An address that opens in the person's own browser, not here: a sign-in of one of Althar's services, as
    /// Electron's `goOutside` sent it.
    ///
    /// `from` is what the browser opens instead, where the sign-in was come to by a redirect or by the page's own script:
    /// where that set out from.
    Outside {
        page: PageId,
        url: String,
        #[serde(default)]
        from: Option<String>,
    },
    /// A download the page started, refused: never kept here (Electron's `will-download`). One from a web address
    /// is `offered` to the person's own browser, which keeps it where they keep downloads.
    Download {
        page: PageId,
        name: String,
        #[serde(default)]
        offered: Option<String>,
    },
    /// The page asked for something no page gets (the camera, the microphone, its location, notifications, reading
    /// the clipboard, MIDI devices, the screen), refused; `what` is the window's word for it (`guards::Asked`).
    Asked {
        page: PageId,
        what: String,
        /// The host of the page or frame that asked.
        #[serde(default)]
        host: String,
    },
    /// The page asks for files (`<input type=file>`, `showOpenFilePicker`): `mode` is `open`, `openMultiple`, `folder`
    /// or `save`. The window shows the system's picker and answers with [`ToHelper::Chosen`].
    Choose {
        page: PageId,
        mode: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        suggested: String,
        /// The kinds of file it takes, as a file input's `accept` says them (`accepts::accepted`).
        #[serde(default)]
        accept: String,
    },
    /// A request for `althar-canvas://`, which the window answers with [`ToHelper::Respond`].
    Request {
        page: PageId,
        request: u64,
        url: String,
        /// The part of the file it asks for (its `Range` header), where it asks for one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        range: Option<String>,
    },
    /// The page has read what came of an answer whose length said there was more, and wants the next of it, from `at` in
    /// it: the window answers with [`ToHelper::Rest`]. It says the request again, so nothing is kept for one.
    More {
        page: PageId,
        request: u64,
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        range: Option<String>,
        at: u64,
    },
    /// A request the page made that was refused, and why (blocked, not allowed).
    Refused {
        page: PageId,
        url: String,
        why: String,
        /// Whether it was the page itself going there, not a request it made.
        #[serde(default)]
        going: bool,
    },
    /// A request of a page beside a conversation ended: said of each that failed, and of each to a run on a worker.
    Fetched {
        page: PageId,
        method: String,
        url: String,
        /// Why it failed, as it ended or as it was answered; none where it was answered well.
        #[serde(default)]
        failed: Option<String>,
        /// A script or a stylesheet, which the page doesn't draw without.
        #[serde(default)]
        needed: bool,
        /// It went through a tunnel to a run on a worker.
        #[serde(default)]
        run: bool,
    },
    /// The page shows a dialog (`alert`, `confirm`, `prompt`), which holds everything in it until it is answered.
    Dialog {
        page: PageId,
        kind: String,
        message: String,
        #[serde(default)]
        default: String,
    },
    /// It asked to stay as it was left, as a page does when something in it isn't saved; it was left all the same.
    AskedToStay {
        page: PageId,
    },
    /// Its dialog was answered, or went with its page's document.
    DialogClosed {
        page: PageId,
    },
    /// Where a composition's characters are on the page, in points, for the input method's candidate window.
    Caret {
        page: PageId,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    Closed {
        page: PageId,
    },
    /// The page's renderer went (a crash, killed, out of memory).
    Crashed {
        page: PageId,
        why: String,
    },
}

/// One line of a message, with its newline.
pub fn line<T: Serialize>(message: &T) -> String {
    let mut text = serde_json::to_string(message).unwrap_or_default();
    text.push('\n');
    text
}

/// A message read from a line, or why it can't be read.
pub fn read<'a, T: Deserialize<'a>>(line: &'a str) -> Result<T, String> {
    serde_json::from_str(line.trim_end()).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_goes_and_comes_back_the_same() {
        let open = ToHelper::Open {
            page: 3,
            url: "https://example.com/".into(),
            width: 800,
            height: 600,
            scale: 2.0,
            purpose: Purpose::Beside,
            frames: "/dev/shm/x".into(),
            profile: None,
            fresh: false,
            listening: vec![4000],
            allowed: vec![],
            ways: vec![],
            gate: None,
        };
        let text = line(&open);
        assert!(text.ends_with('\n'));
        assert!(text.contains("\"do\":\"open\""));
        assert_eq!(read::<ToHelper>(&text).unwrap(), open);
        let painted = FromHelper::Painted {
            page: 3,
            slot: 1,
            width: 1600,
            height: 1200,
        };
        assert_eq!(read::<FromHelper>(&line(&painted)).unwrap(), painted);
    }

    #[test]
    fn a_line_that_does_not_parse_says_why() {
        assert!(read::<ToHelper>("{\"do\":\"explode\"}").is_err());
        assert!(read::<FromHelper>("not json").is_err());
    }
}
