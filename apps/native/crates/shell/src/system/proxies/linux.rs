//! What a Linux desktop says of the proxy for a page, as Chromium read it under Electron
//! (net/proxy_resolution/proxy_config_service_linux.cc): GNOME's settings and those built on it, KDE's `kioslaverc`, else
//! the environment. The runtime's own reading (`runtime/proxy.rs`) is for Node, which follows no script and no SOCKS proxy;
//! a page follows both. A script is given as its words: what runs it is the caller's.

use std::fs;
use std::io::Read as _;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use url::Url;

use super::{matches, words};
use crate::runtime::proxy::{gsetting, gsettings_listed, strings};

/// How a page's connection goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// By these in turn; none is direct.
    Ways(Vec<String>),
    /// As this script says.
    Script(String),
}

type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Settings {
    Direct,
    Manual(Manual),
    /// A script at an address, or the network's own.
    Script(Option<String>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Manual {
    http: Option<String>,
    https: Option<String>,
    /// For what has none of its own.
    socks: Option<String>,
    bypass: Vec<String>,
    /// The hosts named are the ones that go through it (KDE's `ReversedException`).
    reversed: bool,
}

/// What the person's desktop says for `address`, an http or https URL.
pub fn for_address(address: &str) -> Said {
    let env = |name: &str| std::env::var(name).ok();
    let Ok(url) = Url::parse(address) else {
        return Said::Ways(Vec::new());
    };
    match settings(&env) {
        Settings::Direct => Said::Ways(Vec::new()),
        Settings::Manual(manual) => Said::Ways(manual.ways(&url)),
        // One that can't be had is no proxy, as Chromium goes on.
        Settings::Script(at) => match script(at.as_deref().unwrap_or("http://wpad/wpad.dat")) {
            Some(script) => Said::Script(script),
            None => Said::Ways(Vec::new()),
        },
    }
}

fn settings(env: Env) -> Settings {
    let desktop = if let Some(listed) = gsettings_listed(env) {
        gnome(&listed)
    } else if is_kde(env) {
        kioslaverc(env).map(|read| kde(&read, env))
    } else {
        None
    };
    desktop.unwrap_or_else(|| environment(env))
}

fn gnome(listed: &str) -> Option<Settings> {
    let base = "org.gnome.system.proxy";
    let text = |schema: &str, key: &str| {
        gsetting(listed, schema, key).and_then(|said| strings(said).into_iter().next())
    };
    let proxy = |scheme: &str| {
        let schema = format!("{base}.{scheme}");
        let host = text(&schema, "host").filter(|host| !host.is_empty())?;
        let port = gsetting(listed, &schema, "port").map(str::trim);
        Some(match port.filter(|port| *port != "0") {
            Some(port) => format!("{host}:{port}"),
            None => host,
        })
    };
    Some(match text(base, "mode")?.as_str() {
        "none" => Settings::Direct,
        "auto" => Settings::Script(text(base, "autoconfig-url").filter(|at| !at.trim().is_empty())),
        "manual" => {
            let http = proxy("http");
            let same =
                gsetting(listed, base, "use-same-proxy").is_some_and(|same| same.trim() == "true");
            Settings::Manual(Manual {
                https: http.clone().filter(|_| same).or_else(|| proxy("https")),
                http,
                socks: proxy("socks"),
                bypass: (gsetting(listed, base, "ignore-hosts"))
                    .map(strings)
                    .unwrap_or_default(),
                reversed: false,
            })
        }
        _ => return None,
    })
}

fn is_kde(env: Env) -> bool {
    env("XDG_CURRENT_DESKTOP").is_some_and(|all| all.split(':').any(|one| one == "KDE"))
        || env("KDE_FULL_SESSION").is_some()
}

fn kioslaverc(env: Env) -> Option<String> {
    let config = (env("XDG_CONFIG_HOME")
        .filter(|at| !at.is_empty())
        .map(PathBuf::from))
    .or_else(|| Some(PathBuf::from(env("HOME")?).join(".config")))?;
    fs::read_to_string(config.join("kioslaverc")).ok()
}

/// KDE's proxy settings, by its `ProxyType`: none, one by hand, a script's address, the network's own, or the variables
/// that say it.
fn kde(read: &str, env: Env) -> Settings {
    let section = read
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "[Proxy Settings]")
        .skip(1)
        .take_while(|line| !line.starts_with('['));
    let said: Vec<(&str, &str)> = section
        .filter_map(|line| line.split_once('='))
        // `key[$e]`, a value with variables in it, is the same key.
        .map(|(key, value)| (key.split('[').next().unwrap_or(key).trim(), value.trim()))
        .collect();
    let value = |key: &str| {
        (said.iter().rev())
            .find(|(name, _)| *name == key)
            .map(|(_, value)| *value)
            .filter(|value| !value.is_empty())
    };
    let kind = value("ProxyType").unwrap_or("0");
    // By hand, `http://host 3128` as KDE writes a port; by variables, the name of one.
    let proxy = |key: &str| {
        let said = value(key)?;
        if kind == "4" {
            return env(said).filter(|said| !said.trim().is_empty());
        }
        Some(said.split_whitespace().collect::<Vec<_>>().join(":"))
    };
    match kind {
        "1" | "4" => {
            let bypass = match kind {
                "4" => value("NoProxyFor").and_then(env),
                _ => value("NoProxyFor").map(str::to_owned),
            };
            let bypass = bypass.unwrap_or_default();
            Settings::Manual(Manual {
                http: proxy("httpProxy"),
                https: proxy("httpsProxy"),
                socks: proxy("socksProxy"),
                bypass: bypass.split(',').map(|one| one.trim().to_owned()).collect(),
                reversed: value("ReversedException")
                    .is_some_and(|said| said == "true" || said == "1"),
            })
        }
        "2" => Settings::Script(value("Proxy Config Script").map(str::to_owned)),
        "3" => Settings::Script(None),
        _ => Settings::Direct,
    }
}

fn environment(env: Env) -> Settings {
    let either = |name: &str| {
        env(name)
            .or_else(|| env(&name.to_ascii_uppercase()))
            .filter(|said| !said.trim().is_empty())
    };
    // Set to nothing, it has the network's own looked for.
    if let Some(at) = env("auto_proxy") {
        return Settings::Script(Some(at).filter(|at| !at.trim().is_empty()));
    }
    let bypass = either("no_proxy").unwrap_or_default();
    let bypass = words_of(&bypass);
    if let Some(all) = either("all_proxy") {
        return Settings::Manual(Manual {
            http: Some(all.clone()),
            https: Some(all),
            bypass,
            ..Manual::default()
        });
    }
    Settings::Manual(Manual {
        http: either("http_proxy"),
        https: either("https_proxy"),
        socks: env("SOCKS_SERVER"),
        bypass,
        reversed: false,
    })
}

fn words_of(list: &str) -> Vec<String> {
    list.split(',').flat_map(words).map(str::to_owned).collect()
}

impl Manual {
    fn ways(&self, url: &Url) -> Vec<String> {
        if self.passes_over(url) != self.reversed {
            return Vec::new();
        }
        let own = if url.scheme() == "https" {
            &self.https
        } else {
            &self.http
        };
        (own.as_deref().map(|proxy| written(proxy, "http")))
            .or_else(|| self.socks.as_deref().map(|proxy| written(proxy, "socks5")))
            .into_iter()
            .collect()
    }

    /// Whether a host is one the settings name: whole, by a pattern, or by the end of its name.
    fn passes_over(&self, url: &Url) -> bool {
        let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
        (self.bypass.iter())
            .map(|entry| entry.to_ascii_lowercase())
            .filter(|entry| !entry.is_empty())
            .any(|entry| {
                matches(&entry, &host)
                    || host.ends_with(&format!(".{}", entry.trim_start_matches('.')))
            })
    }
}

/// A proxy as the gate takes one: with its scheme, `scheme` where it says none.
fn written(proxy: &str, scheme: &str) -> String {
    let proxy = proxy.trim().trim_end_matches('/');
    match proxy.split_once("://") {
        Some((said, host)) if said.eq_ignore_ascii_case("socks") => format!("socks5://{host}"),
        Some(("socks5h", host)) => format!("socks5://{host}"),
        Some(_) => proxy.to_owned(),
        None => format!("{scheme}://{proxy}"),
    }
}

/// How long a script's words are kept, and that it can't be had.
const KEPT: Duration = Duration::from_secs(5 * 60);
/// Longer than any proxy script.
const LONGEST: u64 = 1024 * 1024;

/// A script by its address, fetched from it directly: no proxy is known yet.
fn script(at: &str) -> Option<String> {
    static LAST: Mutex<Option<(String, Instant, Option<String>)>> = Mutex::new(None);
    let last = || LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((of, when, script)) = last().as_ref()
        && of == at
        && when.elapsed() < KEPT
    {
        return script.clone();
    }
    let read = fetched(at);
    *last() = Some((at.to_owned(), Instant::now(), read.clone()));
    read
}

fn fetched(at: &str) -> Option<String> {
    let url = Url::parse(at).or_else(|_| Url::from_file_path(at)).ok()?;
    let mut read = Vec::new();
    if url.scheme() == "file" {
        let file = fs::File::open(url.to_file_path().ok()?).ok()?;
        file.take(LONGEST).read_to_end(&mut read).ok()?;
    } else {
        let agent = crate::net::directly(Duration::from_secs(10));
        let mut answer = agent.get(url.as_str()).call().ok()?;
        let body = answer.body_mut().as_reader();
        body.take(LONGEST).read_to_end(&mut read).ok()?;
    }
    Some(String::from_utf8_lossy(&read).into_owned())
        .filter(|read| read.contains("FindProxyForURL"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> Option<String> {
        None
    }

    fn ways(settings: &Settings, address: &str) -> Vec<String> {
        match settings {
            Settings::Manual(manual) => manual.ways(&Url::parse(address).unwrap()),
            other => panic!("not by hand: {other:?}"),
        }
    }

    #[test]
    fn gnome_says_a_script_or_a_proxy_for_each_scheme() {
        let base = "org.gnome.system.proxy";
        let auto = format!("{base} autoconfig-url 'http://wpad.corp/p.pac'\n{base} mode 'auto'\n");
        assert_eq!(
            gnome(&auto),
            Some(Settings::Script(Some("http://wpad.corp/p.pac".into())))
        );
        let finds = auto.replace("http://wpad.corp/p.pac", "");
        assert_eq!(gnome(&finds), Some(Settings::Script(None)));
        let manual = format!(
            "{base} mode 'manual'\n{base} use-same-proxy false\n{base} ignore-hosts ['*.corp', 'intranet']\n\
             {base}.http host 'p'\n{base}.http port 3128\n{base}.socks host 's'\n{base}.socks port 1080\n"
        );
        let manual = gnome(&manual).unwrap();
        assert_eq!(ways(&manual, "http://a.example/"), ["http://p:3128"]);
        assert_eq!(ways(&manual, "https://a.example/"), ["socks5://s:1080"]);
        assert!(ways(&manual, "https://git.corp/").is_empty());
        assert!(ways(&manual, "https://intranet/").is_empty());
    }

    #[test]
    fn kde_says_each_of_its_kinds() {
        let read = |kind: &str| {
            format!(
                "[$Version]\nupdate_info=x\n\n[Proxy Settings]\nNoProxyFor=.corp,intranet\nProxy Config Script=file:///p.pac\n\
                 ProxyType={kind}\nReversedException=false\nhttpProxy=http://p 3128\nhttpsProxy=\nsocksProxy=socks://s 1080\n\n[Other]\nProxyType=9\n"
            )
        };
        assert_eq!(kde(&read("0"), &none), Settings::Direct);
        assert_eq!(kde("", &none), Settings::Direct);
        assert_eq!(
            kde(&read("2"), &none),
            Settings::Script(Some("file:///p.pac".into()))
        );
        assert_eq!(kde(&read("3"), &none), Settings::Script(None));
        let hand = kde(&read("1"), &none);
        assert_eq!(ways(&hand, "http://a.example/"), ["http://p:3128"]);
        assert_eq!(ways(&hand, "https://a.example/"), ["socks5://s:1080"]);
        assert!(ways(&hand, "https://git.corp/").is_empty());
        let turned = kde(&read("1").replace("=false", "=true"), &none);
        assert!(ways(&turned, "http://a.example/").is_empty());
        assert_eq!(ways(&turned, "http://git.corp/"), ["http://p:3128"]);
        let named = read("4").replace("http://p 3128", "MY_PROXY");
        let env = |name: &str| (name == "MY_PROXY").then(|| "http://named:1".to_owned());
        assert_eq!(
            ways(&kde(&named, &env), "http://a.example/"),
            ["http://named:1"]
        );
    }

    #[test]
    fn the_environment_says_where_no_desktop_does() {
        let of = |pairs: &'static [(&str, &str)]| {
            move |name: &str| {
                (pairs.iter())
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_owned())
            }
        };
        assert_eq!(
            settings(&of(&[
                ("auto_proxy", "http://p/p.pac"),
                ("http_proxy", "x:1")
            ])),
            Settings::Script(Some("http://p/p.pac".into()))
        );
        assert_eq!(settings(&of(&[("auto_proxy", "")])), Settings::Script(None));
        let all = settings(&of(&[
            ("all_proxy", "socks5h://s:1"),
            ("NO_PROXY", "a.example, .corp"),
        ]));
        assert_eq!(ways(&all, "https://b.example/"), ["socks5://s:1"]);
        assert!(ways(&all, "https://a.example/").is_empty());
        assert!(ways(&all, "https://git.corp/").is_empty());
        assert!(ways(&settings(&none), "https://b.example/").is_empty());
    }

    #[test]
    fn a_script_is_read_from_a_file_and_nothing_else_is_taken_for_one() {
        let at = std::env::temp_dir().join(format!("althar-{}.pac", std::process::id()));
        fs::write(&at, "function FindProxyForURL() { return 'DIRECT' }").unwrap();
        let address = Url::from_file_path(&at).unwrap();
        assert!(fetched(address.as_str()).unwrap().contains("DIRECT"));
        assert!(fetched(at.to_str().unwrap()).is_some());
        fs::write(&at, "<html>Sign in</html>").unwrap();
        assert_eq!(fetched(address.as_str()), None);
        let _ = fs::remove_file(at);
    }
}
