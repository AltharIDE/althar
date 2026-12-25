//! Mermaid diagrams, drawn by the web's own library in a page of the helper's: an empty page that reaches nothing, given
//! the kit's faces to measure words in and the script that draws (`scripts/diagrams/live.ts`, built to
//! `overlay/diagram.js`). It opens with the first diagram a thread shows and closes a while after the last, as mermaid
//! is large; one is drawn at a time, since mermaid's configuration is the page's.
//!
//! What a diagram says comes from agents and repositories: it is drawn at mermaid's strict level and cleaned
//! (`drawDiagram.ts`), in a page whose policy fetches nothing, whose process is in Chromium's sandbox, and what comes
//! back is read as shapes and words, never run.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{Value, json};

use crate::protocol::{FromHelper, PageId, Purpose};
use crate::web::{Devtools, Opening, PageEvent, Web};

/// How long the page stays with nothing to draw.
const IDLE: Duration = Duration::from_secs(30);
/// The longest a diagram may take, mermaid read in and all.
const WITHIN: Duration = Duration::from_secs(20);

/// A face words are measured in: its weight, and its TrueType file.
pub type Face = (u16, &'static [u8]);

/// What draws the app's diagrams.
#[derive(Clone)]
pub struct Diagrams {
    inner: Arc<Inner>,
}

struct Inner {
    web: Web,
    script: PathBuf,
    faces: Vec<Face>,
    open: Mutex<Option<Open>>,
    idle: Duration,
}

struct Open {
    page: PageId,
    /// The display's scale its words are measured at.
    scale: f32,
    devtools: Devtools,
    heard: mpsc::Receiver<PageEvent>,
    used: Instant,
}

impl Diagrams {
    /// `script` is where `overlay/diagram.js` is, 5 MB read only as a page opens to draw with it; `faces` are the family words are set in, by weight.
    pub fn new(web: Web, script: PathBuf, faces: Vec<Face>) -> Self {
        Self::closing_after(web, script, faces, IDLE)
    }

    /// As [`Diagrams::new`], with its page closed once `idle` has passed with nothing drawn.
    pub fn closing_after(web: Web, script: PathBuf, faces: Vec<Face>, idle: Duration) -> Self {
        Self {
            inner: Arc::new(Inner {
                web,
                script,
                faces,
                open: Mutex::new(None),
                idle,
            }),
        }
    }

    /// Draws what `source` says in `colours` (`DiagramColours` without its font): its shapes, size and words, or why it
    /// can't be, mermaid's own words where the source isn't a diagram. It blocks, so it is called off the window's
    /// thread. `scale` is the display's it is shown at: Chromium measures words at it, and mermaid spaces its lines by
    /// them, so the same diagram is some pixels shorter at 1.25 than at 1.
    pub fn draw(&self, source: &str, colours: &Value, scale: f32) -> Result<Value, String> {
        self.ask("draw", source, colours, Some(scale))
    }

    /// The same drawing whole, as it downloads: one SVG, its words in it. The page that is open draws it, as it drew the one
    /// on show.
    pub fn whole(&self, source: &str, colours: &Value) -> Result<String, String> {
        let drawn = self.ask("whole", source, colours, None)?;
        let svg = drawn["svg"].as_str().ok_or("nothing was drawn")?;
        Ok(svg.to_owned())
    }

    /// Opens its page for a diagram that is coming, so it is drawn as soon as it is whole. It blocks, as [`Diagrams::draw`].
    pub fn ready(&self, scale: f32) {
        let by = Instant::now() + WITHIN;
        let _ = self.opened(&mut locked(&self.inner.open), Some(scale), by);
    }

    /// Its page, opened where there is none at `scale`; without one, the page there is, or one at 1.
    fn opened(
        &self,
        held: &mut Option<Open>,
        scale: Option<f32>,
        by: Instant,
    ) -> Result<(), String> {
        // One whose helper stopped meanwhile draws nothing more.
        if held.as_ref().is_some_and(Open::gone) {
            *held = None;
        }
        // One at another display's scale would measure words as they are there.
        if let Some(other) = held.take_if(|open| scale.is_some_and(|scale| open.scale != scale)) {
            self.inner.web.close(other.page);
        }
        if held.is_none() {
            *held = Some(self.open(scale.unwrap_or(1.), by)?);
            self.keep();
        }
        Ok(())
    }

    fn ask(
        &self,
        does: &str,
        source: &str,
        colours: &Value,
        scale: Option<f32>,
    ) -> Result<Value, String> {
        let by = Instant::now() + WITHIN;
        let mut held = locked(&self.inner.open);
        self.opened(&mut held, scale, by)?;
        let Some(open) = held.as_mut() else {
            return Err("The page that draws diagrams didn't open.".into());
        };
        let drawn = evaluate(
            &open.devtools,
            &format!("altharDiagrams.{does}({}, {colours})", json!(source)),
            by,
        );
        open.used = Instant::now();
        match drawn {
            Ok(drawn) => match drawn["error"].as_str() {
                Some(why) => Err(why.to_owned()),
                None => Ok(drawn),
            },
            Err(why) => {
                // It hangs, or its process stopped: the next diagram has a page of its own.
                self.inner.web.close(open.page);
                *held = None;
                Err(why)
            }
        }
    }

    /// Whether its page is open.
    pub fn is_open(&self) -> bool {
        locked(&self.inner.open).is_some()
    }

    fn open(&self, scale: f32, by: Instant) -> Result<Open, String> {
        let web = &self.inner.web;
        let (tell, heard) = mpsc::channel();
        let page = web
            .open(
                Opening {
                    url: "about:blank".into(),
                    width: 800,
                    height: 600,
                    scale,
                    purpose: Purpose::Shot,
                    profile: None,
                    listening: Vec::new(),
                    allowed: vec!["about:".into()],
                },
                move |event| {
                    // Its frames are of nothing.
                    if !matches!(event, PageEvent::Frame { .. }) {
                        let _ = tell.send(event);
                    }
                },
            )
            .map_err(|why| why.words())?;
        let opened = self.prepare(page, &heard, by);
        match opened {
            Ok(devtools) => Ok(Open {
                page,
                scale,
                devtools,
                heard,
                used: Instant::now(),
            }),
            Err(why) => {
                web.close(page);
                Err(why)
            }
        }
    }

    fn prepare(
        &self,
        page: PageId,
        heard: &mpsc::Receiver<PageEvent>,
        by: Instant,
    ) -> Result<Devtools, String> {
        loop {
            let left = by.saturating_duration_since(Instant::now());
            match heard.recv_timeout(left) {
                Ok(PageEvent::Said(FromHelper::Address {
                    loading: false,
                    url,
                    ..
                })) if !url.is_empty() => break,
                Ok(PageEvent::Gone) => return Err("the page's helper stopped".into()),
                Ok(_) => {}
                Err(_) => return Err("the page took too long to open".into()),
            }
        }
        let devtools = self
            .inner
            .web
            .devtools(page)
            .ok_or("the page closed as it opened")?;
        let mut script = std::fs::read_to_string(&self.inner.script)
            .map_err(|why| format!("the script that draws can't be read: {why}"))?;
        script.push_str("\n;true");
        evaluate(&devtools, &script, by)?;
        drop(script);
        let faces: Vec<Value> = (self.inner.faces.iter())
            .map(|(weight, file)| {
                let file = base64::engine::general_purpose::STANDARD.encode(file);
                json!({ "weight": weight, "file": file })
            })
            .collect();
        evaluate(
            &devtools,
            &format!("altharDiagrams.prepare({}).then(() => true)", json!(faces)),
            by,
        )?;
        Ok(devtools)
    }

    /// Closes the page once it has been idle long enough.
    fn keep(&self) {
        let inner: Weak<Inner> = Arc::downgrade(&self.inner);
        let _ = std::thread::Builder::new()
            .name("web-diagrams-keeper".into())
            .spawn(move || {
                loop {
                    let Some(held) = inner.upgrade() else { return };
                    let left = {
                        let mut open = locked(&held.open);
                        let Some(shown) = open.as_ref() else { return };
                        let left = held.idle.saturating_sub(shown.used.elapsed());
                        if left.is_zero() {
                            held.web.close(shown.page);
                            *open = None;
                            return;
                        }
                        left
                    };
                    drop(held);
                    std::thread::sleep(left);
                }
            });
    }
}

impl Open {
    fn gone(&self) -> bool {
        self.heard
            .try_iter()
            .any(|event| matches!(event, PageEvent::Gone))
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(open) = locked(&self.open).take() {
            self.web.close(open.page);
        }
    }
}

/// What `expression` comes to in the page, awaited, or what it threw.
fn evaluate(devtools: &Devtools, expression: &str, by: Instant) -> Result<Value, String> {
    let left = by
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(1));
    let answer = devtools.call(
        "Runtime.evaluate",
        json!({ "expression": expression, "returnByValue": true, "awaitPromise": true }),
        left,
    )?;
    if let Some(threw) = answer.get("exceptionDetails") {
        let said = (threw["exception"]["description"].as_str())
            .or(threw["text"].as_str())
            .unwrap_or("The page's script failed");
        return Err(said.to_owned());
    }
    Ok(answer["result"]["value"].clone())
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}
