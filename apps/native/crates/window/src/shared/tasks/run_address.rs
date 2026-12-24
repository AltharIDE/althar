//! Where a run answers, as it is said.

use std::sync::LazyLock;

use althar_words::words;
use regex::Regex;

/// An address of a run on one of the workspace's workers, which says nothing to a person (`workerPreviewTarget`).
fn on_worker(url: &str) -> bool {
    static PREVIEW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^althar-preview://proc_[a-f0-9]{32}\.proj_[a-f0-9]{32}(?:[/?#]|$)")
            .expect("a pattern")
    });
    PREVIEW.is_match(url)
}

/// Where one answers, as it is said: the address without its scheme or a bare trailing slash; a run on a worker says
/// where it answers there, `hermes-box:5173`.
pub fn address_of(url: &str, shown: Option<&str>) -> String {
    if on_worker(url) {
        return shown
            .unwrap_or(words().app.shared.running.preview)
            .to_owned();
    }
    let bare = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    bare.strip_suffix('/').unwrap_or(bare).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_said_without_its_scheme_and_a_worker_s_by_where_it_answers() {
        assert_eq!(address_of("http://localhost:5173/", None), "localhost:5173");
        assert_eq!(address_of("https://site.dev/docs/", None), "site.dev/docs");
        let hex = "0123456789abcdef0123456789abcdef";
        let worker = format!("althar-preview://proc_{hex}.proj_{hex}/");
        assert_eq!(
            address_of(&worker, Some("hermes-box:5173")),
            "hermes-box:5173"
        );
        assert_eq!(
            address_of(&worker, None),
            words().app.shared.running.preview
        );
    }
}
