//! A link from outside (an agent, a web page, a tracker) as an href (`safeHref.ts`): only where it is http or https,
//! read as the browser's `URL` reads it (the WHATWG URL standard), and given back as it writes it. Anything else, like
//! `javascript:`, `file:` or a custom scheme a desktop shell would hand to the system, is not a link.

use url::Url;

pub fn safe_href(url: Option<&str>) -> Option<String> {
    let url = url.filter(|url| !url.is_empty())?;
    let parsed = Url::parse(url).ok()?;
    matches!(parsed.scheme(), "http" | "https").then(|| parsed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_http_and_https_as_the_browser_writes_them() {
        assert_eq!(
            safe_href(Some("https://example.com")),
            Some("https://example.com/".into())
        );
        assert_eq!(
            safe_href(Some("HTTP://Example.COM/a b?q=1#x")),
            Some("http://example.com/a%20b?q=1#x".into())
        );
        assert_eq!(
            safe_href(Some("  https://example.com/x  ")),
            Some("https://example.com/x".into())
        );
    }

    #[test]
    fn refuses_anything_else() {
        for url in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "vscode://open",
            "/relative",
            "example.com",
            "mailto:a@b.c",
        ] {
            assert_eq!(safe_href(Some(url)), None, "{url}");
        }
        assert_eq!(safe_href(Some("")), None);
        assert_eq!(safe_href(None), None);
    }
}
