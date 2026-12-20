//! `seal/seal.ts`: the review seal, a mark in the corner of a pull request Althar opens, naming the model that reviewed
//! it, in how many passes, at which commit, and the day. Line-engraved in one ink on nothing, so the page shows through:
//! cobalt for a light page, the dark theme's lighter cobalt for a dark one, and the description picks with a
//! `<picture>`. Its words are outlines ([`glyphs`](super::glyphs)), as an `<img>` can't load a font.
//!
//! A code host shows an image only by its address, so the site draws it from one: [`seal_url`] writes it, [`seal_of`]
//! reads it back, and refuses anything this can't draw. Pure: the settings draw it with
//! [`Picture`](crate::foundations::picture::Picture). Its words are the image's, in English as the site draws it.

use std::fmt::Write as _;

use super::glyphs::{Glyphs, MONO, SANS};
use crate::foundations::logo::{LOGO_BORE, LOGO_SECTION};

/// A seal's look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SealStyle {
    Ring,
    Wax,
    Colophon,
}

/// Every look, in the order the web lists them (`SEAL_STYLES`).
pub const SEAL_STYLES: [SealStyle; 3] = [SealStyle::Ring, SealStyle::Wax, SealStyle::Colophon];

impl SealStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            SealStyle::Ring => "ring",
            SealStyle::Wax => "wax",
            SealStyle::Colophon => "colophon",
        }
    }

    /// How wide it is shown in a description, in px: about a third of the column beside it (`SEAL_WIDTH`).
    pub fn width(self) -> f32 {
        150.
    }
}

/// The page a seal is drawn for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SealInk {
    Light,
    Dark,
}

impl SealInk {
    /// The site's cobalt on a light page; on a dark one, the dark theme's `--live` (`SEAL_INK`).
    pub fn colour(self) -> &'static str {
        match self {
            SealInk::Light => "#1f35c8",
            SealInk::Dark => "#8a95ff",
        }
    }
}

/// What a seal says.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct SealFacts {
    /// The reviewer, as people know it: GPT-6.1 Sol.
    pub model: String,
    /// The commit it passed, at least its first 7 hex digits; the seal shows those 7.
    pub sha: String,
    /// How many times the reviewer read the change, the last with nothing left to change.
    pub passes: u32,
    /// The day it passed, as YYYY-MM-DD.
    pub date: String,
}

/// Where the site draws seals.
pub const SEAL_ORIGIN: &str = "https://althar.ai";

/// The longest reviewer's name a seal sets.
pub const MODEL_MAX: usize = 32;
pub const PASSES_MAX: u32 = 99;

/// How many passes, in words: 1 pass, 3 passes.
pub fn passes_of(passes: u32) -> String {
    format!("{passes} {}", if passes == 1 { "pass" } else { "passes" })
}

/// The commit's first seven digits.
fn short(sha: &str) -> &str {
    &sha[..sha.len().min(7)]
}

/// What a seal says, in a line: its picture's text for a screen reader.
pub fn seal_line(facts: &SealFacts) -> String {
    format!(
        "Reviewed by {} in {}, at {}",
        facts.model,
        passes_of(facts.passes),
        short(&facts.sha)
    )
}

/// A day as YYYY-MM-DD, where it is one: its year, month and day.
fn day_of(date: &str) -> Option<(i32, u32, u32)> {
    let bytes = date.as_bytes();
    let digits = |range: std::ops::Range<usize>| {
        bytes[range.clone()]
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| date[range].parse::<u32>().ok())
            .flatten()
    };
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    Some((digits(0..4)? as i32, digits(5..7)?, digits(8..10)?))
}

/// Whether a seal can say these facts: a model in letters it has, a commit in hex, a count it can set, a real day.
pub fn sealable(facts: &SealFacts) -> bool {
    let model = facts.model.trim();
    if model.is_empty() || model.chars().count() > MODEL_MAX || model != facts.model {
        return false;
    }
    // Printable ASCII, every letter of which glyphs.rs has.
    if !model.bytes().all(|byte| (0x20..=0x7e).contains(&byte)) {
        return false;
    }
    if !(7..=40).contains(&facts.sha.len())
        || !facts
            .sha
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return false;
    }
    if !(1..=PASSES_MAX).contains(&facts.passes) {
        return false;
    }
    let Some((year, month, day)) = day_of(&facts.date) else {
        return false;
    };
    // As JavaScript's `Date.UTC` reads a year below 100 as the 1900s, such a day is never the one asked for.
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    year >= 100 && (1..=days).contains(&day)
}

/// `application/x-www-form-urlencoded`, as `URLSearchParams` writes a value.
fn form_encoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// A form-encoded value read back, as `URLSearchParams` reads one; bytes that aren't UTF-8 read as U+FFFD.
fn form_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let digit = |byte: u8| (byte as char).to_digit(16).map(|digit| digit as u8);
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'+' => out.push(b' '),
            b'%' => {
                match (
                    bytes.get(at + 1).and_then(|b| digit(*b)),
                    bytes.get(at + 2).and_then(|b| digit(*b)),
                ) {
                    (Some(high), Some(low)) => {
                        out.push(high * 16 + low);
                        at += 2;
                    }
                    _ => out.push(b'%'),
                }
            }
            byte => out.push(byte),
        }
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The address the site draws a seal at. Every fact is in it, so each commit's seal is its own, and a cache keeps it
/// for good.
pub fn seal_url(style: SealStyle, facts: &SealFacts, ink: SealInk, origin: &str) -> String {
    let mut query = format!(
        "model={}&sha={}&passes={}&date={}",
        form_encoded(&facts.model),
        form_encoded(short(&facts.sha)),
        facts.passes,
        form_encoded(&facts.date)
    );
    if ink == SealInk::Dark {
        query.push_str("&ink=dark");
    }
    format!("{origin}/seal/{}.svg?{query}", style.as_str())
}

/// What a seal's address asks for, or none where it asks for something a seal can't say.
pub fn seal_of(url: &str) -> Option<(SealStyle, SealFacts, SealInk)> {
    // The path and query of an absolute address: what follows its host.
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.find('/').map_or("/", |at| &rest[at..]);
    let rest = rest.split_once('#').map_or(rest, |(before, _)| before);
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let style = path.strip_prefix("/seal/")?.strip_suffix(".svg")?;
    let style = SEAL_STYLES
        .into_iter()
        .find(|known| known.as_str() == style)?;
    // The first value of each name, as `URLSearchParams.get` reads it.
    let get = |name: &str| {
        query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
            .find(|(key, _)| form_decoded(key) == name)
            .map(|(_, value)| form_decoded(value))
    };
    let ink = match get("ink").as_deref() {
        None | Some("light") => SealInk::Light,
        Some("dark") => SealInk::Dark,
        Some(_) => return None,
    };
    let passes = get("passes").unwrap_or_default();
    if passes.is_empty() || passes.len() > 2 || !passes.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let facts = SealFacts {
        model: get("model").unwrap_or_default(),
        sha: get("sha").unwrap_or_default(),
        passes: passes.parse().ok()?,
        date: get("date").unwrap_or_default(),
    };
    (sealable(&facts) && facts.sha.len() == 7).then_some((style, facts, ink))
}

/// Why a seal couldn't be drawn: its facts are ones it can't say. Check them with [`sealable`] first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsealable(pub SealFacts);

impl std::fmt::Display for Unsealable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "A seal can't say {:?}", self.0)
    }
}

impl std::error::Error for Unsealable {}

/// The seal, as an SVG document. Refuses facts it can't say: check them with [`sealable`] first.
pub fn seal_svg(style: SealStyle, facts: &SealFacts, ink: SealInk) -> Result<String, Unsealable> {
    if !sealable(facts) {
        return Err(Unsealable(facts.clone()));
    }
    let ink = ink.colour();
    Ok(match style {
        SealStyle::Ring => ring(facts, ink),
        SealStyle::Wax => wax(facts, ink),
        SealStyle::Colophon => colophon(facts, ink),
    })
}

/* ---- drawing ---------------------------------------------------------------------------- */

/// A number as JavaScript writes `Number(value.toFixed(2))`: rounded to hundredths, half away from zero on the value
/// the double holds, and written as briefly as it reads back.
fn n(value: f64) -> String {
    let exact = format!("{:.30}", value.abs());
    let (whole, fraction) = exact.split_once('.').unwrap_or((&exact, ""));
    let digits = format!("{whole}{}", &fraction[..2]);
    let up = fraction.as_bytes()[2] >= b'5';
    let mut hundredths: u128 = digits.parse().unwrap_or(0);
    if up {
        hundredths += 1;
    }
    let rounded = hundredths as f64 / 100. * value.signum();
    if rounded == 0. {
        "0".to_string()
    } else {
        js(rounded)
    }
}

/// A number as JavaScript's `String(number)` writes one in the range a seal uses.
fn js(value: f64) -> String {
    if value == 0. {
        "0".to_string()
    } else {
        format!("{value}")
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A run of letters in one face: its size in px, and what is added after each letter.
#[derive(Clone)]
struct Span {
    text: String,
    face: &'static Glyphs,
    size: f64,
    tracking: f64,
}

struct Letter {
    x: f64,
    advance: f64,
    scale: f64,
    d: &'static str,
}

/// A run's letters placed along a line from 0: each one's start, advance and outline, in px; and its width.
fn set(spans: &[Span]) -> (Vec<Letter>, f64) {
    let mut letters = Vec::new();
    let mut pen = 0.;
    for span in spans {
        let scale = span.size / 1000.;
        for letter in span.text.chars() {
            // sealable allows only letters both faces' callers have; a space stands in for any other, and never shows
            let (advance, d) = span
                .face
                .get(letter)
                .or_else(|| span.face.get(' '))
                .unwrap_or((250., ""));
            letters.push(Letter {
                x: pen,
                advance: advance * scale,
                scale,
                d,
            });
            pen += advance * scale + span.tracking;
        }
    }
    let last = spans.last().map_or(0., |span| span.tracking);
    (letters, pen - last)
}

/// Spans made smaller together, where they would be wider than `room`.
fn fit(spans: Vec<Span>, room: f64) -> Vec<Span> {
    let (_, width) = set(&spans);
    if width <= room {
        return spans;
    }
    let k = room / width;
    spans
        .into_iter()
        .map(|span| Span {
            size: span.size * k,
            tracking: span.tracking * k,
            ..span
        })
        .collect()
}

fn glyph(d: &str, transform: &str) -> String {
    if d.is_empty() {
        String::new()
    } else {
        format!(r#"<path transform="{transform}" d="{d}"/>"#)
    }
}

/// Letters on a line, centred on x, their baseline at y.
fn line(spans: &[Span], x: f64, y: f64, ink: &str) -> String {
    let (letters, width) = set(spans);
    let left = x - width / 2.;
    let body: String = letters
        .iter()
        .map(|l| {
            glyph(
                l.d,
                &format!(
                    "translate({} {}) scale({})",
                    n(left + l.x),
                    n(y),
                    js(l.scale)
                ),
            )
        })
        .collect();
    format!(r#"<g fill="{ink}">{body}</g>"#)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Where {
    Top,
    Foot,
}

/// Letters set on a circle about (c, c), centred at its top or its foot, reading left to right either way: over the
/// top their feet are on the circle; along the foot their heads are.
fn arc(spans: &[Span], c: f64, r: f64, at: Where, ink: &str) -> String {
    let (letters, width) = set(spans);
    let body: String = letters
        .iter()
        .map(|l| {
            let along = l.x + l.advance / 2. - width / 2.;
            let a = along / r;
            let deg = (a * 180.) / std::f64::consts::PI;
            let x = c + r * a.sin();
            let y = match at {
                Where::Top => c - r * a.cos(),
                Where::Foot => c + r * a.cos(),
            };
            glyph(
                l.d,
                &format!(
                    "translate({} {}) rotate({}) translate({} 0) scale({})",
                    n(x),
                    n(y),
                    n(if at == Where::Top { deg } else { -deg }),
                    n(-l.advance / 2.),
                    js(l.scale)
                ),
            )
        })
        .collect();
    format!(r#"<g fill="{ink}">{body}</g>"#)
}

/// Room along an arc of `degrees` on a circle of `r`.
fn room(r: f64, degrees: f64) -> f64 {
    (r * degrees * std::f64::consts::PI) / 180.
}

/// The mark, `size` across, its middle at x, y; or, as a mask's black, a little fatter, so the hatching stops short of
/// it.
fn mark(x: f64, y: f64, size: f64, ink: &str, clear: f64) -> String {
    let k = size / 24.;
    let at = format!(
        "translate({} {}) scale({})",
        n(x - 12. * k),
        n(y - 12.37 * k),
        n(k)
    );
    if clear > 0. {
        return format!(
            r#"<path transform="{at}" d="{LOGO_SECTION}" fill="black" stroke="black" stroke-width="{}" stroke-linejoin="round"/>"#,
            n(clear / k)
        );
    }
    format!(
        r#"<g transform="{at}" fill="{ink}"><path d="{LOGO_SECTION}{LOGO_BORE}" fill-rule="evenodd"/><circle cx="12" cy="14.4" r="0.8"/></g>"#
    )
}

fn circle(cx: f64, cy: f64, r: f64, ink: &str, width: f64) -> String {
    format!(
        r#"<circle cx="{}" cy="{}" r="{}" fill="none" stroke="{ink}" stroke-width="{}"/>"#,
        n(cx),
        n(cy),
        n(r),
        js(width)
    )
}

fn lozenge(x: f64, y: f64, s: f64, ink: &str) -> String {
    format!(
        r#"<path d="M{} {}L{} {}L{} {}L{} {}Z" fill="{ink}"/>"#,
        n(x - s),
        n(y),
        n(x),
        n(y - s),
        n(x + s),
        n(y),
        n(x),
        n(y + s)
    )
}

/// Level lines filling a circle, fine at its head and heavier toward its foot, as an engraver tones a ground.
fn ground(cx: f64, cy: f64, r: f64, step: f64, ink: &str, thin: f64, thick: f64) -> String {
    let mut lines = String::new();
    let mut y = cy - r + step / 2.;
    while y < cy + r {
        let half = (r * r - (y - cy).powi(2)).sqrt();
        let u = (y - (cy - r)) / (2. * r);
        let _ = write!(
            lines,
            r#"<path d="M{} {}H{}" stroke-width="{}"/>"#,
            n(cx - half),
            n(y),
            n(cx + half),
            n(thin + (thick - thin) * u * u)
        );
        y += step;
    }
    format!(r#"<g stroke="{ink}" stroke-linecap="round">{lines}</g>"#)
}

/// Parallel diagonals over a square of `size`, for a mask to cut; `back` leans them the other way.
fn hatch(size: f64, step: f64, ink: &str, width: f64, back: bool) -> String {
    let mut lines = String::new();
    let mut k = -size;
    while k < size {
        let _ = if back {
            write!(lines, "M{} 0L{} {}", n(size - k), n(-k), js(size))
        } else {
            write!(lines, "M{} 0L{} {}", n(k), n(k + size), js(size))
        };
        k += step;
    }
    format!(
        r#"<path d="{lines}" stroke="{ink}" stroke-width="{}" fill="none"/>"#,
        js(width)
    )
}

/// A day as the seal sets it: 31 OCT 2026.
fn day(date: &str) -> String {
    const MONTHS: [&str; 12] = [
        "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
    ];
    let (y, m, d) = day_of(date).unwrap_or((0, 1, 0));
    format!("{d} {} {y}", MONTHS[(m.clamp(1, 12) - 1) as usize])
}

fn document(w: f64, h: f64, facts: &SealFacts, body: &str) -> String {
    let name = escape(&seal_line(facts));
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}" role="img" aria-label="{name}"><title>{name}</title>{body}</svg>"#,
        w = js(w),
        h = js(h)
    )
}

fn caps(text: &str, size: f64, tracking: f64) -> Span {
    Span {
        text: text.to_uppercase(),
        face: &SANS,
        size,
        tracking,
    }
}

fn hex(sha: &str, size: f64) -> Span {
    Span {
        text: short(sha).to_string(),
        face: &MONO,
        size,
        tracking: 0.4,
    }
}

fn dot(size: f64) -> Span {
    Span {
        text: "  ·  ".to_string(),
        face: &SANS,
        size,
        tracking: 0.,
    }
}

/// Ring: a round engraved stamp, the words set on its ring, the mark and the passes on a toned ground.
fn ring(facts: &SealFacts, ink: &str) -> String {
    let c = 80.;
    let passes = fit(vec![caps(&passes_of(facts.passes), 8.6, 1.4)], 90.);
    document(
        160.,
        160.,
        facts,
        &[
            format!(
                r#"<defs><mask id="m"><rect width="160" height="160" fill="white"/>{}<rect x="{}" y="{}" width="100" height="15" fill="black"/></mask></defs>"#,
                mark(c, c - 6., 44., ink, 3.2),
                js(c - 50.),
                js(c + 17.)
            ),
            circle(c, c, 77., ink, 1.4),
            circle(c, c, 74., ink, 0.5),
            arc(
                &fit(vec![caps(&format!("Reviewed by {}", facts.model), 8.6, 0.9)], room(61., 150.)),
                c,
                61.,
                Where::Top,
                ink,
            ),
            arc(
                &fit(
                    vec![hex(&facts.sha, 8.6), dot(8.6), caps(&day(&facts.date), 8.6, 1.1)],
                    room(67.5, 120.),
                ),
                c,
                67.5,
                Where::Foot,
                ink,
            ),
            lozenge(c - 64., c, 2.2, ink),
            lozenge(c + 64., c, 2.2, ink),
            circle(c, c, 55., ink, 1.1),
            circle(c, c, 52.5, ink, 0.4),
            format!(r#"<g mask="url(#m)">{}</g>"#, ground(c, c, 50., 2.1, ink, 0.3, 0.85)),
            mark(c, c - 6., 44., ink, 0.),
            line(&passes, c, c + 28., ink),
        ]
        .concat(),
    )
}

/// The edge of a pool of wax: a circle that spread unevenly, the same way every time.
fn pool(c: f64, r: f64) -> String {
    let points: Vec<String> = (0..180)
        .map(|i| {
            let a = (f64::from(i) / 180.) * std::f64::consts::PI * 2.;
            let rr = r
                + 2.4 * (5. * a + 1.1).sin()
                + 1.5 * (9. * a + 2.3).sin()
                + 0.8 * (17. * a + 0.4).sin()
                + 1.6 * (3. * a - 0.6).sin().max(0.).powf(6.);
            format!("{} {}", n(c + rr * a.cos()), n(c + rr * a.sin()))
        })
        .collect();
    format!("M{}Z", points.join("L"))
}

/// Wax: a pool of wax pressed with a die, drawn as an engraver would, its shadows in hatching; lit from the upper left.
fn wax(facts: &SealFacts, ink: &str) -> String {
    let c = 80.;
    let edge = pool(c, 71.);
    document(
        160.,
        160.,
        facts,
        &[
            "<defs>".to_string(),
            // the pool's lower right falls away from the light, crossed where it falls deepest, outside the die
            format!(
                r#"<mask id="fall"><path d="{edge}" fill="white"/><circle cx="{}" cy="{}" r="69" fill="black"/></mask>"#,
                js(c - 7.),
                js(c - 7.)
            ),
            format!(
                r#"<mask id="deep"><path d="{edge}" fill="white"/><circle cx="{}" cy="{}" r="69" fill="black"/><circle cx="{}" cy="{}" r="56" fill="black"/></mask>"#,
                js(c - 7.),
                js(c - 7.),
                js(c),
                js(c)
            ),
            // the die's hollow is in shadow at its upper left
            format!(
                r#"<mask id="hollow"><circle cx="{}" cy="{}" r="54" fill="white"/><circle cx="{}" cy="{}" r="53.6" fill="black"/></mask>"#,
                js(c),
                js(c),
                js(c + 2.),
                js(c + 2.)
            ),
            "</defs>".to_string(),
            format!(r#"<g mask="url(#fall)">{}</g>"#, hatch(160., 1.9, ink, 0.55, false)),
            format!(r#"<g mask="url(#deep)">{}</g>"#, hatch(160., 3.8, ink, 0.4, true)),
            format!(
                r#"<path d="{edge}" fill="none" stroke="{ink}" stroke-width="1.3" stroke-linejoin="round"/>"#
            ),
            format!(r#"<g mask="url(#hollow)">{}</g>"#, ground(c, c, 54., 1.6, ink, 0.5, 0.5)),
            circle(c, c, 54., ink, 1.1),
            arc(&fit(vec![caps(&facts.model, 9.2, 0.9)], room(43.5, 140.)), c, 43.5, Where::Top, ink),
            arc(
                &fit(
                    vec![hex(&facts.sha, 8.4), dot(8.4), caps(&passes_of(facts.passes), 8.4, 0.9)],
                    room(50.5, 120.),
                ),
                c,
                50.5,
                Where::Foot,
                ink,
            ),
            lozenge(c - 47., c, 1.8, ink),
            lozenge(c + 47., c, 1.8, ink),
            circle(c, c, 38., ink, 0.5),
            mark(c, c + 1., 44., ink, 0.),
        ]
        .concat(),
    )
}

/// Colophon: a printer's mark, the device over a rule and four lines of type.
fn colophon(facts: &SealFacts, ink: &str) -> String {
    let c = 80.;
    document(
        160.,
        132.,
        facts,
        &[
            format!(
                r#"<defs><mask id="m"><rect width="160" height="132" fill="white"/>{}</mask></defs>"#,
                mark(c, 25., 30., ink, 2.4)
            ),
            circle(c, 25., 22., ink, 0.9),
            format!(r#"<g mask="url(#m)">{}</g>"#, ground(c, 25., 20., 1.7, ink, 0.3, 0.75)),
            mark(c, 25., 30., ink, 0.),
            format!(r#"<path d="M16 56H72M88 56H144" stroke="{ink}" stroke-width="0.6"/>"#),
            lozenge(c, 56., 3., ink),
            line(&[caps("Reviewed by", 8., 2.)], c, 72., ink),
            line(
                &fit(
                    vec![Span {
                        text: facts.model.clone(),
                        face: &SANS,
                        size: 16.,
                        tracking: 0.2,
                    }],
                    144.,
                ),
                c,
                91.,
                ink,
            ),
            line(
                &fit(
                    vec![hex(&facts.sha, 9.5), dot(8.), caps(&passes_of(facts.passes), 8., 1.2)],
                    144.,
                ),
                c,
                108.,
                ink,
            ),
            line(&[caps(&day(&facts.date), 8., 1.2)], c, 123., ink),
        ]
        .concat(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> SealFacts {
        SealFacts {
            model: "GPT-6.1 Sol".into(),
            sha: "2f67c42".into(),
            passes: 3,
            date: "2026-10-31".into(),
        }
    }

    /// FNV-1a over a document's UTF-8, to hold it to the web's without keeping a copy of it.
    fn fnv(text: &str) -> u32 {
        text.bytes().fold(2166136261u32, |h, byte| {
            (h ^ u32::from(byte)).wrapping_mul(16777619)
        })
    }

    #[test]
    fn writes_numbers_as_the_web_does() {
        assert_eq!(n(80.), "80");
        assert_eq!(n(-0.001), "0");
        assert_eq!(n(0.125), "0.13");
        assert_eq!(n(-0.125), "-0.13");
        assert_eq!(n(1.005), "1");
        assert_eq!(n(12.3456), "12.35");
        assert_eq!(n(-2.2), "-2.2");
        assert_eq!(js(0.0086), "0.0086");
    }

    #[test]
    fn is_read_back_from_the_address_it_is_drawn_at_in_either_ink() {
        for style in SEAL_STYLES {
            for ink in [SealInk::Light, SealInk::Dark] {
                assert_eq!(
                    seal_of(&seal_url(style, &facts(), ink, SEAL_ORIGIN)),
                    Some((style, facts(), ink))
                );
            }
        }
    }

    #[test]
    fn names_only_the_commit_s_first_seven_digits_in_its_address() {
        let full = SealFacts {
            sha: "2f67c42a0b1c2d3e4f5061728394a5b6c7d8e9f0".into(),
            ..facts()
        };
        assert_eq!(
            seal_url(SealStyle::Ring, &full, SealInk::Light, SEAL_ORIGIN),
            "https://althar.ai/seal/ring.svg?model=GPT-6.1+Sol&sha=2f67c42&passes=3&date=2026-10-31"
        );
    }

    #[test]
    fn refuses_an_address_that_asks_for_what_it_can_t_say() {
        let asked = |query: &str, path: &str| seal_of(&format!("https://althar.ai{path}?{query}"));
        let good = "model=GPT-6.1+Sol&sha=2f67c42&passes=3&date=2026-10-31";
        let ring = "/seal/ring.svg";
        assert!(asked(good, ring).is_some());
        assert!(asked(good, "/seal/stamp.svg").is_none());
        assert!(asked(good, "/seal/ring.png").is_none());
        assert!(asked(&format!("{good}&ink=sepia"), ring).is_none());
        for (from, to) in [
            ("2f67c42", "2F67C42"),
            ("2f67c42", "2f67c4"),
            ("2f67c42", "2f67c42a"),
            ("passes=3", "passes=0"),
            ("passes=3", "passes=100"),
            ("passes=3", "passes=2.5"),
            ("2026-10-31", "2026-02-30"),
            ("2026-10-31", "31-10-2026"),
            ("GPT-6.1+Sol", ""),
            ("GPT-6.1+Sol", "Mod%C3%A8le"),
            ("GPT-6.1+Sol", "+GPT"),
        ] {
            assert!(asked(&good.replace(from, to), ring).is_none(), "{to}");
        }
        assert!(asked(&good.replace("GPT-6.1+Sol", &"x".repeat(33)), ring).is_none());
        assert!(asked(&good.replace("GPT-6.1+Sol", "%3Cscript%3E"), ring).is_some());
    }

    #[test]
    fn draws_each_look_naming_what_it_says_in_the_ink_asked_for() {
        for style in SEAL_STYLES {
            for ink in [SealInk::Light, SealInk::Dark] {
                let svg = seal_svg(style, &facts(), ink).unwrap();
                assert!(svg.contains(
                    r#"role="img" aria-label="Reviewed by GPT-6.1 Sol in 3 passes, at 2f67c42""#
                ));
                assert!(
                    svg.contains("<title>Reviewed by GPT-6.1 Sol in 3 passes, at 2f67c42</title>")
                );
                for refused in ["<text", "<script", "<image", "<foreignObject", "<style"] {
                    assert!(!svg.contains(refused));
                }
                let other = if ink == SealInk::Light {
                    SealInk::Dark
                } else {
                    SealInk::Light
                };
                assert!(svg.contains(ink.colour()));
                assert!(!svg.contains(other.colour()));
            }
        }
    }

    #[test]
    fn sets_the_reviewer_s_name_in_its_own_letters() {
        let g = SANS.get('G').unwrap().1;
        assert!(
            seal_svg(SealStyle::Colophon, &facts(), SealInk::Light)
                .unwrap()
                .contains(g)
        );
        let other = SealFacts {
            model: "Claude Opus 5.5".into(),
            ..facts()
        };
        assert_ne!(
            seal_svg(SealStyle::Colophon, &other, SealInk::Light),
            seal_svg(SealStyle::Colophon, &facts(), SealInk::Light)
        );
    }

    #[test]
    fn escapes_what_a_name_could_carry_into_its_markup() {
        let odd = SealFacts {
            model: r#"A<b>&"c"#.into(),
            ..facts()
        };
        let svg = seal_svg(SealStyle::Ring, &odd, SealInk::Light).unwrap();
        assert!(svg.contains(
            r#"aria-label="Reviewed by A&lt;b&gt;&amp;&quot;c in 3 passes, at 2f67c42""#
        ));
        assert!(!svg.contains("<b>"));
    }

    #[test]
    fn says_one_pass_as_one() {
        let once = SealFacts {
            passes: 1,
            ..facts()
        };
        assert!(
            seal_svg(SealStyle::Wax, &once, SealInk::Light)
                .unwrap()
                .contains(r#"aria-label="Reviewed by GPT-6.1 Sol in 1 pass, at 2f67c42""#)
        );
    }

    #[test]
    fn draws_a_long_name_smaller_and_refuses_what_it_can_t_say() {
        let long = SealFacts {
            model: "Claude Opus 5.5 Extended Thinking".into(),
            passes: 99,
            ..facts()
        };
        assert!(!sealable(&long));
        let longest = SealFacts {
            model: "W".repeat(32),
            passes: 99,
            ..facts()
        };
        for style in SEAL_STYLES {
            assert!(seal_svg(style, &longest, SealInk::Light).is_ok());
        }
        assert!(seal_svg(SealStyle::Ring, &long, SealInk::Light).is_err());
    }

    /// The same seal as the web draws for the same facts, character for character: what `sealSvg` gives in Bun, by
    /// its length and FNV-1a.
    #[test]
    fn draws_what_the_web_draws() {
        for (style, ink, length, hash) in WEB {
            let svg = seal_svg(style, &facts(), ink).unwrap();
            assert_eq!((svg.len(), fnv(&svg)), (length, hash), "{style:?} {ink:?}");
        }
    }

    /// `sealSvg(style, { model: 'GPT-6.1 Sol', sha: '2f67c42', passes: 3, date: '2026-10-31' }, ink)` in Bun.
    const WEB: [(SealStyle, SealInk, usize, u32); 6] = [
        (SealStyle::Ring, SealInk::Light, 21628, 0xc56d258e),
        (SealStyle::Ring, SealInk::Dark, 21628, 0xf876f8ed),
        (SealStyle::Wax, SealInk::Light, 26508, 0xe287f72c),
        (SealStyle::Wax, SealInk::Dark, 26508, 0xbd905751),
        (SealStyle::Colophon, SealInk::Light, 18710, 0xb283c6fb),
        (SealStyle::Colophon, SealInk::Dark, 18710, 0xc71853a2),
    ];
}
