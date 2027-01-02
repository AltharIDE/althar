//! A proxy script (PAC) run where the system runs none, on Linux, as Chromium ran one in a process of its own: in a page of
//! the helper's that has nothing in reach, held in by Chromium's sandbox as any page's script is. The functions such a
//! script calls (`pac/functions.js`) are given to it; a name it has looked up is resolved here and the script run again
//! with the answer, as Chromium's did.

use std::collections::HashMap;
use std::net::{IpAddr, ToSocketAddrs, UdpSocket};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use url::Url;

use crate::protocol::{FromHelper, Purpose};
use crate::web::{Devtools, Opening, PageEvent, Web};

const FUNCTIONS: &str = include_str!("pac/functions.js");
/// How long a script may take in all: one that never ends goes with its page.
const RUNS: Duration = Duration::from_secs(10);
/// How many names one may look up.
const LOOKS: usize = 32;

/// What `script` says of `address`, an http or https URL: proxies tried in turn, as the gate takes them, none being direct.
/// Nothing where it can't be run. Blocking.
pub fn run(web: &Web, script: &str, address: &str) -> Option<Vec<String>> {
    let url = Url::parse(address).ok()?;
    let host = url.host_str()?.to_owned();
    let by = Instant::now() + RUNS;
    let (tell, heard) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url: "about:blank".into(),
                width: 1,
                height: 1,
                scale: 1.0,
                // Confined to what it may reach: nothing.
                purpose: Purpose::Preview,
                profile: None,
                listening: Vec::new(),
                allowed: vec!["about:".into()],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .ok()?;
    let ready = loop {
        match heard.recv_timeout(by.saturating_duration_since(Instant::now())) {
            Ok(PageEvent::Said(FromHelper::Address { loading: false, .. })) => break true,
            Ok(PageEvent::Said(FromHelper::Crashed { .. }) | PageEvent::Gone) | Err(_) => {
                break false;
            }
            Ok(_) => {}
        }
    };
    let said = (web.devtools(page))
        .filter(|_| ready)
        .and_then(|devtools| asked(&devtools, script, url.as_str(), &host, by));
    web.close(page);
    said.map(|said| ways(&said))
}

fn asked(
    devtools: &Devtools,
    script: &str,
    address: &str,
    host: &str,
    by: Instant,
) -> Option<String> {
    let mut found: HashMap<String, Option<String>> = HashMap::new();
    for _ in 0..=LOOKS {
        let given = json!({ "script": script, "url": address, "host": host, "found": found, "own": own_address() });
        let left = by.saturating_duration_since(Instant::now());
        let answer = devtools
            .call(
                "Runtime.evaluate",
                json!({ "expression": called(&given), "returnByValue": true }),
                left,
            )
            .ok()?;
        let answer = &answer["result"]["value"];
        if let Some(said) = answer["said"].as_str() {
            return Some(said.to_owned());
        }
        let name = answer["looks"].as_str()?.to_owned();
        let address = resolved(&name);
        found.insert(name, address);
    }
    None
}

/// The functions' script called with what a script is run on: a statement, so whatever is laid out again in it still runs.
fn called(given: &Value) -> String {
    format!("{FUNCTIONS}\n;runs({given})")
}

/// The first IPv4 address of a name, as `dnsResolve` gives one.
fn resolved(name: &str) -> Option<String> {
    let mut found = (name, 0).to_socket_addrs().ok()?;
    found.find_map(|at| at.is_ipv4().then(|| at.ip().to_string()))
}

/// This computer's own address on its network: the one it would go out from. Nothing is sent to find it.
fn own_address() -> String {
    let out = || -> std::io::Result<IpAddr> {
        let socket = UdpSocket::bind("0.0.0.0:0")?;
        socket.connect("8.8.8.8:53")?;
        Ok(socket.local_addr()?.ip())
    };
    out().map_or_else(|_| "127.0.0.1".to_owned(), |at| at.to_string())
}

/// A script's answer, `PROXY a:8080; SOCKS5 b:1080; DIRECT`, as the gate takes proxies; one of nothing known is direct.
fn ways(said: &str) -> Vec<String> {
    let ways: Vec<String> = said
        .split(';')
        .filter_map(|one| {
            let mut words = one.split_whitespace();
            let (kind, at) = (words.next()?.to_ascii_uppercase(), words.next());
            match (kind.as_str(), at) {
                ("DIRECT", _) => Some("direct://".to_owned()),
                ("PROXY" | "HTTP", Some(at)) => Some(format!("http://{at}")),
                ("SOCKS" | "SOCKS5", Some(at)) => Some(format!("socks5://{at}")),
                ("HTTPS", Some(at)) => Some(format!("https://{at}")),
                _ => None,
            }
        })
        .collect();
    if ways.is_empty() {
        return vec!["direct://".to_owned()];
    }
    ways
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_functions_are_one_named_script_which_a_formatter_leaves_callable() {
        assert!(FUNCTIONS.contains("\nfunction runs(given) {"));
        assert!(
            called(&json!({ "url": "https://a/" })).ends_with("\n;runs({\"url\":\"https://a/\"})")
        );
    }

    #[test]
    fn an_answer_is_read_in_its_order() {
        assert_eq!(
            ways("PROXY a:8080; socks b:1080 ;SOCKS5 c:1;HTTPS d:443; DIRECT"),
            [
                "http://a:8080",
                "socks5://b:1080",
                "socks5://c:1",
                "https://d:443",
                "direct://"
            ]
        );
        assert_eq!(ways(""), ["direct://"]);
        assert_eq!(ways("NOTHING known"), ["direct://"]);
    }
}
