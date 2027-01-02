//! A screenshot an agent asked for (`main/browser/screenshots.ts`): a page drawn offscreen in the helper, at the
//! viewport asked, keeping nothing and granted nothing, then captured, the whole page or one element, and sent back
//! at 1×. No frame of it goes anywhere but an HTTP page (or one with nothing to fetch), by a redirect or by itself;
//! a canvas's page (canvas_look) reaches none of Althar's own listeners either.
//!
//! Blocking, up to [`WITHIN`]: called on a thread of the shell's own.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::protocol::{FromHelper, Purpose, ToHelper};
use crate::web::{Devtools, Opening, PageEvent, Web};

/// How long a page may take to load and draw before Althar gives up on it.
pub const WITHIN: Duration = Duration::from_secs(30);
/// The tallest a whole page is taken: a page longer than this is cut there.
pub const TALLEST: u32 = 16_000;

/// What the runtime asks for (`Shot`, packages/runtime/src/store/instance/config.ts).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shot {
    pub url: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub full_page: bool,
    #[serde(default)]
    pub selector: Option<String>,
    #[serde(default)]
    pub origins: Vec<String>,
    #[serde(default)]
    pub canvas: bool,
    #[serde(default)]
    pub fit: Option<Fit>,
}

/// The largest the picture may be, scaled down to it whole.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Fit {
    pub width: u32,
    pub height: u32,
}

/// A screenshot taken: a PNG at 1× as base64, its size, and the page's title.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Taken {
    pub png: String,
    pub width: u32,
    pub height: u32,
    pub title: String,
}

/// Waits for the page's fonts and two frames, so what it draws as it loads is drawn.
const SETTLED: &str = "(document.fonts ? document.fonts.ready : Promise.resolve()).then(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done(true)))))";

const HEIGHT: &str = "Math.max(document.documentElement.scrollHeight, document.body ? document.body.scrollHeight : 0)";

/// The first element a selector finds, scrolled to, as where it is in the viewport; null where it finds none, a string
/// where it can't read.
fn element(selector: &str) -> String {
    format!(
        "(() => {{\n  let found\n  try {{ found = document.querySelector({}) }} catch (error) {{ return String(error && error.message || error) }}\n  if (!found) return null\n  found.scrollIntoView({{ block: 'start', inline: 'start' }})\n  const box = found.getBoundingClientRect()\n  return {{ x: Math.floor(Math.max(0, box.x) + scrollX), y: Math.floor(Math.max(0, box.y) + scrollY), width: Math.ceil(box.width), height: Math.ceil(box.height) }}\n}})()",
        Value::String(selector.to_owned())
    )
}

/// Why a page didn't load, in words for the agent, from Chromium's error.
pub fn load_failure(words: &str) -> String {
    match words
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .find(|word| word.starts_with("ERR_"))
    {
        Some(code) => format!("the page didn't load: {code}"),
        None => format!("the page didn't load: {words}"),
    }
}

/// Where a shot's frames may be.
pub fn allowed_for(shot: &Shot) -> Vec<String> {
    let mut allowed = vec!["http:".to_owned(), "https:".to_owned()];
    if shot.canvas {
        allowed.push("althar-canvas:".to_owned());
    }
    allowed
}

/// The scale the picture is drawn at to fit `fit`, never larger than 1.
pub fn fit_scale(width: u32, height: u32, fit: Option<Fit>) -> f64 {
    match fit {
        Some(fit) if width > 0 && height > 0 => (fit.width as f64 / width as f64)
            .min(fit.height as f64 / height as f64)
            .min(1.0),
        _ => 1.0,
    }
}

fn evaluate(devtools: &Devtools, expression: &str, by: Instant) -> Result<Value, String> {
    let left = by
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(1));
    let answer = devtools.call(
        "Runtime.evaluate",
        json!({ "expression": expression, "returnByValue": true, "awaitPromise": true }),
        left,
    )?;
    Ok(answer["result"]["value"].clone())
}

/// Takes a screenshot: `listening` are the ports of Althar's own listeners, which a canvas's page never reaches;
/// `answer` the window's answer to a canvas's own requests, where there are any.
pub fn take(web: &Web, shot: &Shot, listening: &[u16], within: Duration) -> Result<Taken, String> {
    let by = Instant::now() + within;
    let (tell, heard) = mpsc::channel();
    let answers = web.clone();
    let page = web
        .open(
            Opening {
                url: shot.url.clone(),
                width: shot.width.max(1),
                height: shot.height.max(1),
                scale: 1.0,
                purpose: if shot.canvas {
                    Purpose::Canvas
                } else {
                    Purpose::Shot
                },
                profile: None,
                listening: if shot.canvas {
                    listening.to_vec()
                } else {
                    Vec::new()
                },
                allowed: allowed_for(shot),
            },
            move |event| {
                if !answers.dismisses(&event) {
                    event.but_frames(&tell);
                }
            },
        )
        .map_err(|why| why.words())?;
    web.send(ToHelper::Muted { page });
    let taken = match drawn(web, page, shot, listening, by, &heard) {
        // Whatever it was at as the time ran out, it is that it took too long.
        Err(_) if Instant::now() >= by => Err(late()),
        taken => taken,
    };
    // It set off for somewhere else as it was drawn: what was taken isn't what was asked for.
    let strayed = heard.try_iter().find_map(|event| match event {
        PageEvent::Said(FromHelper::Refused {
            url, going: true, ..
        }) => Some(stray_words(&url, shot.canvas)),
        _ => None,
    });
    let taken = strayed.map_or(taken, Err);
    web.close(page);
    taken
}

fn late() -> String {
    format!(
        "the page took longer than {} seconds to draw",
        WITHIN.as_secs()
    )
}

fn drawn(
    web: &Web,
    page: u32,
    shot: &Shot,
    listening: &[u16],
    by: Instant,
    heard: &mpsc::Receiver<PageEvent>,
) -> Result<Taken, String> {
    let devtools = web.devtools(page).ok_or("the page closed")?;
    // Loaded: the main frame done loading, or why not.
    loop {
        if Instant::now() >= by {
            return Err(late());
        }
        match heard.recv_timeout(Duration::from_millis(50)) {
            // Sent on to one of Althar's own listeners, the gate turns it away as a load that failed, which may come
            // before the page's guard says where it was going.
            Ok(PageEvent::Said(FromHelper::Failed { url, .. }))
                if shot.canvas && crate::rules::reaches_althar(&url, listening) =>
            {
                return Err(stray_words(&url, true));
            }
            Ok(PageEvent::Said(FromHelper::Failed { words, code, .. })) => {
                let words = if words.is_empty() {
                    code.to_string()
                } else {
                    words
                };
                return Err(load_failure(&words));
            }
            // Held where it is: the shot ends there. A request of its own that was refused leaves it drawn without what it
            // asked for.
            Ok(PageEvent::Said(FromHelper::Refused {
                url, going: true, ..
            })) => return Err(stray_words(&url, shot.canvas)),
            Ok(PageEvent::Said(FromHelper::Address {
                loading: false,
                url,
                ..
            })) if !url.is_empty() => break,
            Ok(PageEvent::Said(FromHelper::Crashed { .. })) => {
                return Err("the page stopped as it was drawn".into());
            }
            Ok(PageEvent::Gone) => return Err("the page's helper stopped".into()),
            _ => {}
        }
    }
    evaluate(&devtools, SETTLED, by)?;
    let mut height = shot.height;
    if shot.full_page {
        let tall = evaluate(&devtools, HEIGHT, by)?
            .as_f64()
            .unwrap_or(0.0)
            .ceil() as u32;
        height = TALLEST.min(shot.height.max(tall));
        if height != shot.height {
            web.resize(page, shot.width, height, 1.0);
            // Drawn again at its new height before it is taken.
            let drawn_by = Instant::now() + Duration::from_secs(5);
            while Instant::now() < drawn_by {
                let inner = evaluate(&devtools, "innerHeight", by)?
                    .as_f64()
                    .unwrap_or(0.0) as u32;
                if inner == height {
                    break;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            evaluate(&devtools, SETTLED, by)?;
        }
    }
    let rect = match &shot.selector {
        None => None,
        Some(selector) => {
            let found = evaluate(&devtools, &element(selector), by)?;
            match found {
                Value::Null => return Err(format!("nothing on the page matches {selector}")),
                Value::String(why) => {
                    return Err(format!(
                        "{selector} isn't a selector the page can read: {why}"
                    ));
                }
                found => {
                    let number = |key: &str| found[key].as_f64().unwrap_or(0.0);
                    if number("width") == 0.0 || number("height") == 0.0 {
                        return Err(format!("{selector} takes up no space on the page"));
                    }
                    evaluate(&devtools, SETTLED, by)?;
                    Some((number("x"), number("y"), number("width"), number("height")))
                }
            }
        }
    };
    let (x, y, width, high) = rect.unwrap_or((0.0, 0.0, shot.width as f64, height as f64));
    let scale = fit_scale(width as u32, high as u32, shot.fit);
    let left = by
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(1));
    let captured = devtools.call(
        "Page.captureScreenshot",
        json!({ "format": "png", "clip": { "x": x, "y": y, "width": width, "height": high, "scale": scale } }),
        left,
    )?;
    let png = captured["data"]
        .as_str()
        .ok_or("the page drew nothing")?
        .to_owned();
    let (width, height) = crate::drive::png_size(&png).ok_or("the page drew nothing")?;
    let title = evaluate(&devtools, "document.title", by)?
        .as_str()
        .unwrap_or("")
        .to_owned();
    Ok(Taken {
        png,
        width,
        height,
        title,
    })
}

fn stray_words(url: &str, canvas: bool) -> String {
    if canvas
        && !url.starts_with("althar-canvas:")
        && (url.starts_with("http:") || url.starts_with("ws"))
    {
        format!(
            "the page went on to {url}, one of Althar's own listeners, which a canvas never reaches"
        )
    } else {
        format!(
            "the page went on to {url}, which isn't an HTTP web page, so Althar didn't follow it"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shot_is_read_as_the_runtime_sends_it() {
        let shot: Shot = serde_json::from_value(json!({
            "url": "http://localhost:5173/", "width": 800, "height": 600, "fullPage": true, "selector": null,
            "origins": ["http://localhost:5173"], "fit": { "width": 400, "height": 400 }
        }))
        .unwrap();
        assert!(shot.full_page && !shot.canvas);
        assert_eq!(
            shot.fit,
            Some(Fit {
                width: 400,
                height: 400
            })
        );
        assert_eq!(allowed_for(&shot), ["http:", "https:"]);
    }

    #[test]
    fn why_a_page_did_not_load_names_chromium_s_code() {
        assert_eq!(
            load_failure("net::ERR_CONNECTION_REFUSED"),
            "the page didn't load: ERR_CONNECTION_REFUSED"
        );
        assert_eq!(
            load_failure("something else"),
            "the page didn't load: something else"
        );
    }

    #[test]
    fn a_picture_larger_than_its_fit_is_scaled_down_whole() {
        assert_eq!(
            fit_scale(
                800,
                600,
                Some(Fit {
                    width: 400,
                    height: 600
                })
            ),
            0.5
        );
        assert_eq!(
            fit_scale(
                200,
                100,
                Some(Fit {
                    width: 400,
                    height: 400
                })
            ),
            1.0
        );
        assert_eq!(fit_scale(200, 100, None), 1.0);
    }
}
