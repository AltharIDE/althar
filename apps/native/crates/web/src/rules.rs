//! Where a page's requests may go: none reaches one of Althar's own listeners (`reachesAlthar`,
//! `main/canvases/views.ts`), and no frame of a screenshot's page goes anywhere it wasn't asked to be (`allowed`,
//! `main/browser/screenshots.ts`). The helper asks these of every request, off the UI thread.

use url::Url;

/// What counts as this computer.
const LOOPBACK: &[&str] = &["localhost", "127.0.0.1", "[::1]", "::1", "0.0.0.0"];

/// Whether a request reaches one of Althar's own listeners on this computer, which no page may.
pub fn reaches_althar(address: &str, listening: &[u16]) -> bool {
    let Ok(url) = Url::parse(address) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https" | "ws" | "wss") {
        return false;
    }
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    if !is_loopback(&host) {
        return false;
    }
    // `Url` gives no port where it is the scheme's own.
    let port = url
        .port()
        .unwrap_or(if matches!(url.scheme(), "https" | "wss") {
            443
        } else {
            80
        });
    listening.contains(&port)
}

/// Whether a host is this computer by its name.
pub fn is_loopback(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    LOOPBACK.contains(&host.as_str()) || is_127(&host) || host.ends_with(".localhost")
}

fn is_127(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4
        && parts[0] == "127"
        && parts[1..]
            .iter()
            .all(|part| !part.is_empty() && part.parse::<u8>().is_ok())
}

/// Whether a frame of a screenshot's page may be at `address`: one with nothing to fetch (`about:`, `data:`, `blob:`),
/// or one `allowed` names, by its origin (`http://localhost:5173`) or by its scheme alone (`https:`, any page of it,
/// as the runtime's `mayDraw` allows any HTTP page); none named is any.
pub fn may_draw(address: &str, allowed: &[String]) -> bool {
    if allowed.is_empty() {
        return true;
    }
    let Ok(url) = Url::parse(address) else {
        return false;
    };
    match url.scheme() {
        "about" | "data" | "blob" => true,
        scheme => {
            if allowed
                .iter()
                .any(|one| one.strip_suffix(':') == Some(scheme))
            {
                return true;
            }
            // An origin of its own is no other's, though each is written "null".
            let origin = url.origin();
            let known = origin.is_tuple();
            let origin = origin.ascii_serialization();
            known
                && allowed.iter().any(|one| {
                    Url::parse(one)
                        .map(|one| one.origin().ascii_serialization() == origin)
                        .unwrap_or(false)
                })
        }
    }
}

/// Where a navigation of a canvas's page goes (`canvasNavigation`, `main/canvases/views.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Steer {
    /// On: within the version the view was opened at.
    Go,
    /// Out, to the person's browser: an HTTP page.
    Outside,
    /// Nowhere.
    Refuse,
}

/// Steers a canvas page's navigation to `address`: on where it is under one of `within` (the version's own address,
/// `althar-canvas://<host>/v<n>/`), out where it is an HTTP page, else nowhere.
pub fn steer_canvas(address: &str, within: &[String]) -> Steer {
    if within
        .iter()
        .any(|prefix| address.starts_with(prefix.as_str()))
    {
        return Steer::Go;
    }
    match Url::parse(address) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => Steer::Outside,
        _ => Steer::Refuse,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ported from apps/desktop/tests/main/canvases/canvases.test.ts, "reachesAlthar".
    #[test]
    fn a_request_reaches_althar_only_on_this_computer_at_a_port_it_listens_on() {
        let listening = [4100, 443];
        assert!(reaches_althar("http://127.0.0.1:4100/api", &listening));
        assert!(reaches_althar("ws://localhost:4100/", &listening));
        assert!(reaches_althar("http://127.8.9.10:4100/", &listening));
        assert!(reaches_althar("http://app.localhost:4100/", &listening));
        assert!(reaches_althar("http://[::1]:4100/", &listening));
        assert!(
            reaches_althar("https://localhost/", &listening),
            "443 is https's own"
        );
        assert!(
            !reaches_althar("http://localhost/", &listening),
            "80 isn't listened on"
        );
        assert!(!reaches_althar("http://127.0.0.1:5000/", &listening));
        assert!(!reaches_althar("https://example.com:4100/", &listening));
        assert!(!reaches_althar("althar-canvas://c1/v1/", &listening));
        assert!(!reaches_althar("not an address", &listening));
    }

    // Ported from apps/desktop/tests/main/canvases/canvases.test.ts, "canvasNavigation".
    #[test]
    fn a_canvas_goes_on_within_its_version_out_to_the_web_and_nowhere_else() {
        let within = vec!["althar-canvas://c1/v3/".to_owned()];
        assert_eq!(
            steer_canvas("althar-canvas://c1/v3/page.html", &within),
            Steer::Go
        );
        assert_eq!(
            steer_canvas("althar-canvas://c1/v2/", &within),
            Steer::Refuse,
            "another version"
        );
        assert_eq!(
            steer_canvas("althar-canvas://c2/v3/", &within),
            Steer::Refuse,
            "another canvas"
        );
        assert_eq!(
            steer_canvas("https://example.com/", &within),
            Steer::Outside
        );
        assert_eq!(steer_canvas("file:///etc/passwd", &within), Steer::Refuse);
        assert_eq!(steer_canvas("javascript:alert(1)", &within), Steer::Refuse);
    }

    #[test]
    fn a_shot_s_frames_stay_where_it_was_asked_to_be() {
        let allowed = vec!["http://localhost:5173/".to_owned()];
        assert!(may_draw("http://localhost:5173/page?x=1", &allowed));
        assert!(may_draw("about:blank", &allowed));
        assert!(may_draw("data:text/html,hi", &allowed));
        assert!(!may_draw("http://localhost:5174/", &allowed));
        assert!(!may_draw("https://example.com/", &allowed));
        assert!(may_draw("https://example.com/", &[]), "none named is any");
        let none = vec!["about:".to_owned()];
        assert!(may_draw("about:blank", &none));
        assert!(!may_draw("file:///etc/passwd", &none));
        assert!(!may_draw("https://example.com/", &none));
        let http = vec!["http:".to_owned(), "https:".to_owned()];
        assert!(may_draw("https://example.com/a", &http), "any HTTP page");
        assert!(!may_draw("file:///etc/passwd", &http));
        assert!(!may_draw("althar-canvas://c1/v1/", &http));
    }
}
