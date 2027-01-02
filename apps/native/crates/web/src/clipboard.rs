//! The system's clipboard, for pages whose Chromium has one of its own: on Wayland, where a program without a window on
//! show is given no clipboard and a page is drawn windowless, and on Chromium's headless platform. X11, macOS and
//! Windows give every program the one clipboard, and nothing here is asked of them.
//!
//! A page of Althar's own, which nobody sees, carries it. It hears Chromium's clipboard change, and what was copied is
//! pasted into it, as a page may read a clipboard only where the person pastes; and it writes there what another program
//! copied, before a page is given the key that pastes. It opens as a page is first pressed or typed in, and goes a while
//! after the last.

use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::protocol::{FromHelper, KeyKind, PageId, Purpose, ToHelper, modifiers};
use crate::web::{Devtools, Opening, PageEvent, Web};

/// How long the page stays with no page used.
const IDLE: Duration = Duration::from_secs(60);
/// The longest it may take to open, and to write what is pasted: a key waits for it.
const WITHIN: Duration = Duration::from_secs(5);
/// How often it looks whether it is to go.
const LOOKS: Duration = Duration::from_secs(5);
/// Its origin: Chromium gives the clipboard to a secure one alone.
const ADDRESS: &str = "althar-canvas://clipboard/";
/// The key that pastes, by its Windows code.
const V: i32 = 0x56;

const PAGE: &str = r"(() => {
  const say = (what) => altharClipboard(JSON.stringify(what))
  document.body.contentEditable = 'true'
  document.body.focus()
  addEventListener('paste', (event) => {
    event.preventDefault()
    const held = event.clipboardData
    const said = { text: held.getData('text/plain'), html: held.getData('text/html') }
    const picture = Array.from(held.files).find((file) => file.type === 'image/png')
    if (said.text !== '' || picture === undefined) return say(said)
    const reads = new FileReader()
    reads.onload = () => say({ ...said, png: reads.result.slice(reads.result.indexOf(',') + 1) })
    reads.readAsDataURL(picture)
  })
  navigator.clipboard.addEventListener('clipboardchange', () => say('changed'))
  globalThis.altharPuts = async ({ text, html, png }) => {
    if (!text && !html && !png) return navigator.clipboard.writeText('').then(() => true)
    const kinds = {}
    if (text) kinds['text/plain'] = text
    if (html) kinds['text/html'] = html
    if (png) kinds['image/png'] = await (await fetch('data:image/png;base64,' + png)).blob()
    await navigator.clipboard.write([new ClipboardItem(kinds)])
    return true
  }
  return true
})()";

/// What is on a clipboard, as much of it as goes between the two.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contents {
    pub text: String,
    pub html: String,
    /// A picture with no words, as a PNG.
    pub png: Vec<u8>,
}

impl Contents {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.html.is_empty() && self.png.is_empty()
    }

    /// Whether the two are one copy: by their words, as each clipboard writes the same HTML its own way.
    fn same(&self, other: &Contents) -> bool {
        self.text == other.text && self.png == other.png
    }

    fn read(said: &Value) -> Contents {
        let words = |name: &str| said[name].as_str().unwrap_or_default().to_owned();
        Contents {
            text: words("text"),
            html: words("html"),
            png: STANDARD.decode(words("png")).unwrap_or_default(),
        }
    }

    fn said(&self) -> Value {
        json!({ "text": self.text, "html": self.html, "png": STANDARD.encode(&self.png) })
    }
}

/// Whether this run's Chromium has a clipboard of its own.
pub fn is_apart(web: &Web) -> bool {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty());
    cfg!(target_os = "linux") && (wayland || web.headless())
}

/// The two clipboards kept as one.
#[derive(Clone)]
pub struct Clipboard {
    inner: Arc<Inner>,
}

type Copied = Box<dyn Fn(Contents) + Send + Sync>;

struct Inner {
    web: Web,
    copied: Copied,
    open: Mutex<Option<Open>>,
    /// What both have, as far as is known.
    last: Mutex<Contents>,
    /// What was lent to pages for the middle button, not yet heard of again.
    lent: Mutex<Option<Contents>>,
    used: Mutex<Instant>,
}

struct Open {
    page: PageId,
    devtools: Devtools,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

impl Clipboard {
    /// `copied` hears what a page copied, which the system's clipboard is to have; on a thread of its own.
    pub fn new(web: Web, copied: impl Fn(Contents) + Send + Sync + 'static) -> Clipboard {
        Clipboard {
            inner: Arc::new(Inner {
                web,
                copied: Box::new(copied),
                open: Mutex::default(),
                last: Mutex::default(),
                lent: Mutex::default(),
                used: Mutex::new(Instant::now()),
            }),
        }
    }

    /// The person is at work in a page, so may copy or paste in it: the page that carries it is opened, or stays open.
    pub fn used(&self) {
        *locked(&self.inner.used) = Instant::now();
        let clipboard = self.clone();
        // Taken only where nobody else is opening it.
        let open = match self.inner.open.try_lock() {
            Ok(open) => open.is_some(),
            Err(_) => true,
        };
        if !open {
            let _ = std::thread::Builder::new()
                .name("web-clipboard".into())
                .spawn(move || clipboard.opened(&mut locked(&clipboard.inner.open)));
        }
    }

    /// Whether pages have this already.
    pub fn has(&self, contents: &Contents) -> bool {
        contents.is_empty() || locked(&self.inner.last).same(contents)
    }

    /// Gives pages what the system's clipboard has. It blocks until they have it.
    pub fn put(&self, contents: Contents) {
        let mut open = locked(&self.inner.open);
        if !self.opened(&mut open) {
            return;
        }
        let Some(open) = open.as_ref() else { return };
        *locked(&self.inner.last) = contents.clone();
        *locked(&self.inner.lent) = None;
        let puts = format!("altharPuts({})", contents.said());
        let _ = evaluate(&open.devtools, &puts);
    }

    /// Gives pages what is selected, for the middle button: this Chromium pastes its one clipboard by it. What the system's
    /// clipboard has is given again before a key next pastes. It blocks until they have it.
    pub fn lend(&self, selected: String) {
        let mut open = locked(&self.inner.open);
        if !self.opened(&mut open) {
            return;
        }
        let Some(open) = open.as_ref() else { return };
        let contents = Contents {
            text: selected,
            ..Contents::default()
        };
        *locked(&self.inner.last) = Contents::default();
        let puts = format!("altharPuts({})", contents.said());
        *locked(&self.inner.lent) = Some(contents);
        let _ = evaluate(&open.devtools, &puts);
    }

    fn opened(&self, open: &mut Option<Open>) -> bool {
        if (open.as_ref()).is_some_and(|open| self.inner.web.devtools(open.page).is_none()) {
            *open = None;
        }
        if open.is_none() {
            *open = self.open();
        }
        open.is_some()
    }

    fn open(&self) -> Option<Open> {
        let web = &self.inner.web;
        let (tell, heard) = mpsc::channel();
        let answers = web.clone();
        let opening = Opening {
            url: ADDRESS.into(),
            width: 100,
            height: 100,
            scale: 1.0,
            purpose: Purpose::Shot,
            profile: None,
            listening: Vec::new(),
            allowed: vec!["althar-canvas:".into()],
        };
        let page = web
            .open(opening, move |event| match event {
                PageEvent::Said(FromHelper::Request { request, .. }) => {
                    answers.send(ToHelper::Respond {
                        request,
                        status: 200,
                        headers: vec![("Content-Type".into(), "text/html".into())],
                        body: STANDARD.encode("<title>Clipboard</title>"),
                        length: None,
                    })
                }
                PageEvent::Said(FromHelper::Address {
                    loading: false,
                    url,
                    ..
                }) if !url.is_empty() => {
                    let _ = tell.send(());
                }
                _ => {}
            })
            .ok()?;
        let ready = heard
            .recv_timeout(WITHIN)
            .ok()
            .and_then(|()| web.devtools(page))
            .and_then(|devtools| {
                Some((devtools.events(), prepared(&devtools).then_some(devtools)?))
            });
        let Some((events, devtools)) = ready else {
            web.close(page);
            return None;
        };
        let inner = Arc::downgrade(&self.inner);
        let _ = std::thread::Builder::new()
            .name("web-clipboard-heard".into())
            .spawn(move || hears(&inner, page, &events));
        // What was copied before it was there to hear of it.
        paste(web, page);
        Some(Open { page, devtools })
    }
}

/// Has the page read Chromium's clipboard, by the key a person would press.
fn paste(web: &Web, page: PageId) {
    for kind in [KeyKind::Down, KeyKind::Up] {
        web.send(ToHelper::Key {
            page,
            kind,
            key_code: V,
            native: 0,
            character: None,
            modifiers: modifiers::CONTROL,
        });
    }
}

fn prepared(devtools: &Devtools) -> bool {
    let granted = json!({ "permissions": ["clipboardReadWrite", "clipboardSanitizedWrite"] });
    let calls = [
        ("Browser.grantPermissions", granted),
        // Chromium says a clipboard changed only to a page that has the keys.
        (
            "Emulation.setFocusEmulationEnabled",
            json!({ "enabled": true }),
        ),
        ("Runtime.enable", json!({})),
        ("Runtime.addBinding", json!({ "name": "altharClipboard" })),
    ];
    calls
        .into_iter()
        .all(|(method, params)| devtools.call(method, params, WITHIN).is_ok())
        && evaluate(devtools, PAGE)
}

fn evaluate(devtools: &Devtools, expression: &str) -> bool {
    let params = json!({
        "expression": expression, "awaitPromise": true, "returnByValue": true, "userGesture": true,
    });
    devtools
        .call("Runtime.evaluate", params, WITHIN)
        .is_ok_and(|answer| answer["result"]["value"] == true)
}

/// Hears the page for as long as it is wanted, and closes it then.
fn hears(inner: &Weak<Inner>, page: PageId, events: &mpsc::Receiver<Value>) {
    loop {
        let event = events.recv_timeout(LOOKS);
        let Some(inner) = inner.upgrade() else { return };
        match event {
            Ok(event) if event["method"] == "Runtime.bindingCalled" => {
                let said = event["params"]["payload"].as_str().unwrap_or_default();
                let said = serde_json::from_str::<Value>(said).unwrap_or_default();
                if said == "changed" {
                    paste(&inner.web, page);
                    continue;
                }
                let contents = Contents::read(&said);
                if locked(&inner.lent)
                    .take_if(|lent| lent.same(&contents))
                    .is_some()
                {
                    continue;
                }
                let mut last = locked(&inner.last);
                if !contents.is_empty() && !last.same(&contents) {
                    *last = contents.clone();
                    drop(last);
                    (inner.copied)(contents);
                }
            }
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if inner.web.devtools(page).is_none() {
                    return;
                }
                let idle = locked(&inner.used).elapsed() > IDLE;
                // With no other page open, nothing is left to copy in, and the helper may go.
                if idle || inner.web.pages() <= 1 {
                    locked(&inner.open).take();
                    inner.web.close(page);
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_copy_is_known_by_its_words_or_its_picture() {
        let of = |text: &str, html: &str, png: &[u8]| Contents {
            text: text.into(),
            html: html.into(),
            png: png.into(),
        };
        assert!(of("a", "<b>a</b>", &[]).same(&of("a", "<html><b>a</b></html>", &[])));
        assert!(!of("a", "", &[]).same(&of("b", "", &[])));
        assert!(!of("", "", &[1]).same(&of("", "", &[2])));
        let copy = of("two\nlines", "<p>two", &[137, 80]);
        assert_eq!(Contents::read(&copy.said()), copy);
    }
}
