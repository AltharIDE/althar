//! The host a person signs in at, where an agent's sign-in takes one (`signInHost`, packages/contracts/src/agents/
//! signInHost.ts): a company's own GitHub.

use althar_kit::js;
use url::Url;

/// A host as the person named it: none where it is a path, a credential, a query or anything but a host over HTTPS.
pub fn sign_in_host(input: &str) -> Option<String> {
    let value = js::trim(input);
    let url = if value.contains("://") {
        Url::parse(value)
    } else {
        Url::parse(&format!("https://{value}"))
    };
    let url = url.ok()?;
    let host = url.host_str()?;
    let plain = url.scheme() == "https"
        && url.username().is_empty()
        && url.password().unwrap_or_default().is_empty()
        && url.port().is_none()
        && host.contains('.')
        && url.path() == "/"
        && url.query().unwrap_or_default().is_empty()
        && url.fragment().unwrap_or_default().is_empty();
    plain.then(|| host.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::sign_in_host;

    #[test]
    fn takes_a_host_and_nothing_with_it() {
        let taken = [
            (" GitHub.Halyard.dev/ ", "github.halyard.dev"),
            ("https://git.halyard.dev", "git.halyard.dev"),
            ("https://git.halyard.dev:443", "git.halyard.dev"),
            ("github.com?", "github.com"),
        ];
        for (typed, host) in taken {
            assert_eq!(sign_in_host(typed).as_deref(), Some(host), "{typed}");
        }
        for refused in [
            "",
            "   ",
            "localhost",
            "http://git.halyard.dev",
            "https://someone@git.halyard.dev",
            "https://git.halyard.dev:8443",
            "https://git.halyard.dev/login",
            "https://git.halyard.dev?to=1",
            "https://git.halyard.dev#to",
            "not a host",
        ] {
            assert_eq!(sign_in_host(refused), None, "{refused}");
        }
    }
}
