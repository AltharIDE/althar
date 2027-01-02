//! What a screenshot asked for is, or why it can't be (`shotOf`, packages/runtime/src/store/artifacts/screenshots.ts): a web
//! page, anywhere, at the viewport asked, kept within what a screen is.

use althar_kit::js;
use althar_rules::json::Json;
use url::Url;

use crate::json::Fields;

pub fn read(input: &Json) -> Result<Json, String> {
    let text = |name: &str| js::trim(input.field(name).and_then(Json::text).unwrap_or_default());
    let raw = text("url");
    if raw.is_empty() {
        return Err("Give the url of the page, such as http://localhost:5173/.".to_owned());
    }
    let whole = if has_scheme(raw) {
        raw.to_owned()
    } else {
        format!("http://{raw}")
    };
    let Ok(url) = Url::parse(&whole) else {
        return Err(format!("{raw} isn't an address Althar can open."));
    };
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!(
            "Althar takes screenshots of web pages only, over http: not {}: addresses.",
            url.scheme()
        ));
    }
    let selector = text("selector");
    Ok(Fields::default()
        .with("url", url.as_str())
        .with("width", within(input.field("width"), 240.0, 3840.0, 1280.0))
        .with(
            "height",
            within(input.field("height"), 160.0, 2160.0, 800.0),
        )
        .with(
            "fullPage",
            input.field("full_page") == Some(&Json::Bool(true)),
        )
        .with("selector", (!selector.is_empty()).then_some(selector))
        .with("origins", Vec::new())
        .object())
}

/// Whether it starts as an address with a scheme does: `/^[a-z][a-z0-9+.-]*:\/\//i`.
fn has_scheme(raw: &str) -> bool {
    raw.split_once("://").is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    })
}

fn within(value: Option<&Json>, least: f64, most: f64, otherwise: f64) -> f64 {
    match value {
        Some(Json::Number(value)) if value.is_finite() => rounded(*value).clamp(least, most),
        _ => otherwise,
    }
}

/// `Math.round`: half goes up, below zero too.
pub fn rounded(value: f64) -> f64 {
    let down = value.floor();
    if value - down >= 0.5 {
        down + 1.0
    } else {
        down
    }
}
