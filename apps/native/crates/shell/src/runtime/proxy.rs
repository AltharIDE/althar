//! The proxy the runtime's own network goes through: the one Chromium's network found for it under Electron
//! (net/proxy_resolution/proxy_config_service_linux.cc), given to Node in the variables it follows with
//! `--use-env-proxy`, `HTTP_PROXY`, `HTTPS_PROXY` and `NO_PROXY`.
//!
//! On Linux, a desktop that keeps its settings in GSettings, GNOME and those built on it, says the proxy there, and its
//! word is final, as it was for Chromium; elsewhere the environment says it. KDE's own settings (`kioslaverc`), macOS's
//! (`SCDynamicStoreCopyProxies`) and Windows' (`WinHttpGetIEProxyConfigForCurrentUser`) aren't read yet: there, the
//! environment's proxy is followed, and the system's only where the person also set it there.
//!
//! Calls to code hosts and trackers don't go this way, but by the app's own client ([`super::fetching`]), as they went by
//! Chromium's. This is for what else the runtime asks of the network.
//!
//! Some of what Chromium did, Node can't: a proxy chosen by a script (PAC, WPAD), a SOCKS proxy, and signing in to a
//! proxy as the system's own account (NTLM, Kerberos). A script's or a SOCKS proxy's setting is followed as the
//! environment says instead. And where only an http proxy is named, Node sends https through it as well, where Chromium
//! went direct.
//!
//! The variables are the runtime's alone. What it starts inherits the person's own, as under Electron: the app tells the
//! runtime what it changed (`give_back`), and the runtime puts each back as it starts (apps/desktop's pipeParent.ts),
//! after Node has read them; all but `NO_PROXY`, which Node's fetch reads on each call, and which only gains the names of
//! this computer here.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::SystemTime;

use super::ToRuntime;

/// Where nothing goes through a proxy: this computer, by each name it has. `[::1]` is how Node's fetch matches the IPv6
/// one, `::1` how everything else does.
const LOOPBACK: [&str; 4] = ["localhost", "127.0.0.1", "::1", "[::1]"];

/// The variables Node's proxy is read from, both cases of each: Node reads the lower case one first, curl and git only
/// that one, and other tools the upper.
const HTTP: [&str; 2] = ["http_proxy", "HTTP_PROXY"];
const HTTPS: [&str; 2] = ["https_proxy", "HTTPS_PROXY"];
const BYPASS: [&str; 2] = ["no_proxy", "NO_PROXY"];

/// What the system's own settings say, where the shell reads them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum System {
    /// No proxy: everything goes direct, whatever the environment says.
    Direct,
    /// These proxies, for http and for https, and the hosts that go direct.
    Manual {
        http: Option<String>,
        https: Option<String>,
        bypass: Vec<String>,
    },
    /// What Node can't follow: a proxy script, or a SOCKS proxy alone. The environment says instead.
    Unfollowed,
}

/// The proxy found: for http and for https, and the hosts that go direct. None of either is direct.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Proxy {
    pub http: Option<String>,
    pub https: Option<String>,
    pub bypass: Vec<String>,
}

/// What the runtime's environment says of the proxy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProxyEnv {
    /// Whether Node follows the variables (`--use-env-proxy`): only where a proxy was found, so with none its network
    /// goes direct, as Chromium's did, whatever the environment says.
    pub follow: bool,
    /// Each variable as the runtime has it: its value, or none.
    pub set: Vec<(&'static str, Option<String>)>,
    /// The person's own value of each of those that differs and isn't `NO_PROXY`, for the runtime to give back.
    pub give_back: Vec<(&'static str, Option<String>)>,
}

/// A variable as Chromium read one: as named, else in the other case.
fn either(env: &dyn Fn(&str) -> Option<String>, lower: &str) -> Option<String> {
    env(lower)
        .or_else(|| env(&lower.to_ascii_uppercase()))
        .filter(|value| !value.trim().is_empty())
}

/// A proxy as Node takes one, a URL: one named without its scheme is an http proxy, as Chromium read it. None for one
/// Node can't use, a SOCKS proxy.
fn as_url(said: &str) -> Option<String> {
    let said = said.trim();
    match said.split_once("://") {
        Some((scheme, _))
            if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") =>
        {
            Some(said.to_owned())
        }
        Some(_) => None,
        None => Some(format!("http://{said}")),
    }
}

/// The hosts a list names, however it separates them.
fn hosts(list: &str) -> Vec<String> {
    list.split([',', ' ', '\t', '\n'])
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The proxy the environment says, as Chromium read it: `all_proxy` for everything, else `http_proxy` and
/// `https_proxy` each for its own, and `no_proxy`'s hosts direct.
fn from_environment(env: &dyn Fn(&str) -> Option<String>) -> Proxy {
    let bypass = either(env, "no_proxy")
        .map(|list| hosts(&list))
        .unwrap_or_default();
    if let Some(all) = either(env, "all_proxy") {
        let all = as_url(&all);
        return Proxy {
            http: all.clone(),
            https: all,
            bypass,
        };
    }
    Proxy {
        http: either(env, "http_proxy").and_then(|said| as_url(&said)),
        https: either(env, "https_proxy").and_then(|said| as_url(&said)),
        bypass,
    }
}

/// The proxy the runtime's network goes through: the system's, where it says one; else the environment's.
pub fn found(env: &dyn Fn(&str) -> Option<String>, system: Option<System>) -> Proxy {
    match system {
        Some(System::Direct) => Proxy::default(),
        Some(System::Manual {
            http,
            https,
            bypass,
        }) => Proxy {
            http: http.as_deref().and_then(as_url),
            https: https.as_deref().and_then(as_url),
            bypass,
        },
        Some(System::Unfollowed) | None => from_environment(env),
    }
}

/// The hosts Node goes to direct: those `proxy` says, the person's own (`env`), and this computer.
fn passing(proxy: &Proxy, env: &dyn Fn(&str) -> Option<String>) -> String {
    let mut bypass: Vec<String> = Vec::new();
    let theirs = BYPASS
        .iter()
        .filter_map(|name| env(name))
        .flat_map(|list| hosts(&list));
    for host in proxy
        .bypass
        .iter()
        .cloned()
        .chain(theirs)
        .chain(LOOPBACK.map(str::to_owned))
    {
        if !bypass.contains(&host) {
            bypass.push(host);
        }
    }
    bypass.join(",")
}

/// What the runtime's environment says of `proxy`, beside the person's own (`env`).
pub fn runtime_env(proxy: &Proxy, env: &dyn Fn(&str) -> Option<String>) -> ProxyEnv {
    if proxy.http.is_none() && proxy.https.is_none() {
        return ProxyEnv::default();
    }
    let bypass = passing(proxy, env);
    let mut set = Vec::new();
    for (names, value) in [
        (HTTP, proxy.http.clone()),
        (HTTPS, proxy.https.clone()),
        (BYPASS, Some(bypass)),
    ] {
        for name in names {
            set.push((name, value.clone()));
        }
    }
    let give_back = set
        .iter()
        .filter(|(name, _)| !BYPASS.contains(name))
        .filter(|(name, value)| env(name) != *value)
        .map(|(name, _)| (*name, env(name)))
        .collect();
    ProxyEnv {
        follow: true,
        set,
        give_back,
    }
}

/// What the system's settings say of the proxy, where the shell reads them; none where it reads only the environment.
pub fn system(env: &dyn Fn(&str) -> Option<String>) -> Option<System> {
    // macOS (`SCDynamicStoreCopyProxies`), Windows (`WinHttpGetIEProxyConfigForCurrentUser`) and KDE (`kioslaverc`)
    // aren't read for the runtime yet: the environment says.
    gsettings(&gsettings_listed(env)?)
}

/// The proxy the desktop's settings say, read again as they change, to tell a runtime that runs: Node reads the one it is
/// started with once. None where the runtime's is the environment's, which never changes.
pub struct Changing {
    /// Where the desktop keeps its settings: looked at instead of asking `gsettings` each time.
    kept_in: Vec<PathBuf>,
    written: Vec<Option<SystemTime>>,
    said: ToRuntime,
}

impl Changing {
    pub fn here() -> Option<Changing> {
        let env = |name: &str| std::env::var(name).ok();
        if !cfg!(target_os = "linux") || !keeps_gsettings(&env) {
            return None;
        }
        let config = env("XDG_CONFIG_HOME")
            .filter(|folder| !folder.is_empty())
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(env("HOME")?).join(".config")))?;
        let kept_in = vec![
            config.join("dconf/user"),
            config.join("glib-2.0/settings/keyfile"),
        ];
        Some(Changing {
            written: written(&kept_in),
            kept_in,
            said: said_now(&env),
        })
    }

    /// What is said now.
    pub fn now(&mut self) -> ToRuntime {
        let written = written(&self.kept_in);
        if written != self.written {
            self.written = written;
            self.said = said_now(&|name| std::env::var(name).ok());
        }
        self.said.clone()
    }
}

/// When each file was last written; none for one that isn't there.
fn written(files: &[PathBuf]) -> Vec<Option<SystemTime>> {
    files
        .iter()
        .map(|file| {
            std::fs::metadata(file)
                .and_then(|file| file.modified())
                .ok()
        })
        .collect()
}

fn said_now(env: &dyn Fn(&str) -> Option<String>) -> ToRuntime {
    said(&found(env, system(env)), env)
}

/// What a running runtime is told of `proxy`.
fn said(proxy: &Proxy, env: &dyn Fn(&str) -> Option<String>) -> ToRuntime {
    ToRuntime::Proxy {
        http: proxy.http.clone(),
        https: proxy.https.clone(),
        bypass: passing(proxy, env),
    }
}

/// What GSettings lists of the proxy, on a desktop that keeps it there; none elsewhere, or where it can't be asked.
pub(crate) fn gsettings_listed(env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    if !cfg!(target_os = "linux") || !keeps_gsettings(env) {
        return None;
    }
    let listed = Command::new("gsettings")
        .args(["list-recursively", "org.gnome.system.proxy"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    Some(String::from_utf8_lossy(&listed.stdout).into_owned())
}

/// A setting's value as GSettings lists it, a GVariant's text.
pub(crate) fn gsetting<'a>(listed: &'a str, schema: &str, key: &str) -> Option<&'a str> {
    listed.lines().find_map(|line| {
        let rest = line.strip_prefix(schema)?.strip_prefix(' ')?;
        rest.strip_prefix(key)?.strip_prefix(' ')
    })
}

/// Whether the desktop keeps its proxy in GSettings, as Chromium decided it (`base::nix::GetDesktopEnvironment`).
fn keeps_gsettings(env: &dyn Fn(&str) -> Option<String>) -> bool {
    const KEEPERS: [&str; 6] = ["GNOME", "Unity", "X-Cinnamon", "Pantheon", "Deepin", "UKUI"];
    match env("XDG_CURRENT_DESKTOP") {
        Some(desktops) => desktops
            .split(':')
            .any(|desktop| KEEPERS.contains(&desktop)),
        None => {
            env("GNOME_DESKTOP_SESSION_ID").is_some()
                || env("DESKTOP_SESSION").is_some_and(|session| session.starts_with("gnome"))
        }
    }
}

/// The proxy GSettings says, from what `gsettings list-recursively org.gnome.system.proxy` prints, as Chromium read it:
/// `mode` none, manual or auto; for manual, each scheme's host and port, one for all where `use-same-proxy`, and
/// `ignore-hosts`. None where it says nothing that can be read.
fn gsettings(listed: &str) -> Option<System> {
    let value = |schema: &str, key: &str| gsetting(listed, schema, key);
    let text = |schema: &str, key: &str| {
        value(schema, key).and_then(|said| strings(said).into_iter().next())
    };
    let base = "org.gnome.system.proxy";
    let proxy = |scheme: &str| -> Option<String> {
        let schema = format!("{base}.{scheme}");
        let host = text(&schema, "host").filter(|host| !host.is_empty())?;
        let port = value(&schema, "port")
            .and_then(|port| port.trim().parse::<u16>().ok())
            .filter(|port| *port != 0);
        Some(match port {
            Some(port) => format!("{host}:{port}"),
            None => host,
        })
    };
    match text(base, "mode")?.as_str() {
        "none" => Some(System::Direct),
        "manual" => {
            let http = proxy("http");
            let same = value(base, "use-same-proxy").is_some_and(|same| same.trim() == "true");
            let https = if same && http.is_some() {
                http.clone()
            } else {
                proxy("https")
            };
            if http.is_none() && https.is_none() {
                return Some(System::Unfollowed);
            }
            Some(System::Manual {
                http,
                https,
                bypass: value(base, "ignore-hosts").map(strings).unwrap_or_default(),
            })
        }
        _ => Some(System::Unfollowed),
    }
}

/// The strings a GVariant's text holds, in order: `'one'`, or `['one', "two's"]`, each quoted either way, with its
/// escapes.
pub(crate) fn strings(said: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut chars = said.chars();
    while let Some(next) = chars.next() {
        if next != '\'' && next != '"' {
            continue;
        }
        let mut text = String::new();
        while let Some(char) = chars.next() {
            match char {
                '\\' => {
                    if let Some(escaped) = chars.next() {
                        text.push(match escaped {
                            'n' => '\n',
                            't' => '\t',
                            other => other,
                        });
                    }
                }
                quote if quote == next => break,
                other => text.push(other),
            }
        }
        found.push(text);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        move |name: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        }
    }

    const GNOME: &str = "\
org.gnome.system.proxy autoconfig-url ''
org.gnome.system.proxy ignore-hosts ['localhost', '127.0.0.0/8', '::1', '*.corp.example']
org.gnome.system.proxy mode 'manual'
org.gnome.system.proxy use-same-proxy false
org.gnome.system.proxy.ftp host ''
org.gnome.system.proxy.ftp port 0
org.gnome.system.proxy.http authentication-password ''
org.gnome.system.proxy.http authentication-user ''
org.gnome.system.proxy.http enabled false
org.gnome.system.proxy.http host 'proxy.corp.example'
org.gnome.system.proxy.http port 3128
org.gnome.system.proxy.http use-authentication false
org.gnome.system.proxy.https host 'secure.corp.example'
org.gnome.system.proxy.https port 0
org.gnome.system.proxy.socks host ''
org.gnome.system.proxy.socks port 0
";

    #[test]
    fn reads_the_proxy_gnome_keeps_as_chromium_did() {
        assert_eq!(
            gsettings(GNOME),
            Some(System::Manual {
                http: Some("proxy.corp.example:3128".into()),
                https: Some("secure.corp.example".into()),
                bypass: vec![
                    "localhost".into(),
                    "127.0.0.0/8".into(),
                    "::1".into(),
                    "*.corp.example".into()
                ],
            })
        );
        let same = GNOME.replace("use-same-proxy false", "use-same-proxy true");
        assert!(matches!(
            gsettings(&same),
            Some(System::Manual { https: Some(https), .. }) if https == "proxy.corp.example:3128"
        ));
        assert_eq!(
            gsettings(&GNOME.replace("'manual'", "'none'")),
            Some(System::Direct)
        );
        assert_eq!(
            gsettings(&GNOME.replace("'manual'", "'auto'")),
            Some(System::Unfollowed)
        );
        let socks_alone = GNOME
            .replace("'proxy.corp.example'", "''")
            .replace("'secure.corp.example'", "''")
            .replace("socks host ''", "socks host 'socks.corp.example'");
        assert_eq!(gsettings(&socks_alone), Some(System::Unfollowed));
        assert_eq!(gsettings("No such schema “org.gnome.system.proxy”"), None);
        assert_eq!(
            strings(r#"['it\'s', "a \"b\"", @as]"#),
            vec!["it's".to_owned(), "a \"b\"".to_owned()]
        );
    }

    #[test]
    fn asks_gsettings_only_on_a_desktop_that_keeps_its_proxy_there() {
        assert!(keeps_gsettings(&env_of(&[(
            "XDG_CURRENT_DESKTOP",
            "ubuntu:GNOME"
        )])));
        assert!(keeps_gsettings(&env_of(&[(
            "XDG_CURRENT_DESKTOP",
            "X-Cinnamon"
        )])));
        assert!(!keeps_gsettings(&env_of(&[("XDG_CURRENT_DESKTOP", "KDE")])));
        assert!(!keeps_gsettings(&env_of(&[(
            "XDG_CURRENT_DESKTOP",
            "sway"
        )])));
        assert!(keeps_gsettings(&env_of(&[(
            "DESKTOP_SESSION",
            "gnome-xorg"
        )])));
        assert!(!keeps_gsettings(&env_of(&[])));
    }

    #[test]
    fn reads_the_environments_proxy_as_chromium_did() {
        let env = env_of(&[
            ("https_proxy", "http://secure:8443"),
            ("HTTP_PROXY", "plain:3128"),
            ("NO_PROXY", "intranet, .corp.example"),
        ]);
        assert_eq!(
            found(&env, None),
            Proxy {
                http: Some("http://plain:3128".into()),
                https: Some("http://secure:8443".into()),
                bypass: vec!["intranet".into(), ".corp.example".into()],
            }
        );
        // `all_proxy` is for everything; a SOCKS proxy Node can't use, so that scheme goes direct.
        let all = env_of(&[
            ("ALL_PROXY", "http://all:1"),
            ("http_proxy", "http://plain:2"),
        ]);
        assert_eq!(found(&all, None).https.as_deref(), Some("http://all:1"));
        assert_eq!(
            found(&env_of(&[("all_proxy", "socks5://s:1080")]), None),
            Proxy::default()
        );
        // The system's word is final where it says one, direct included; a script it says isn't followed.
        assert_eq!(found(&env, Some(System::Direct)), Proxy::default());
        assert_eq!(found(&env, Some(System::Unfollowed)), found(&env, None));
    }

    #[test]
    fn gives_the_runtime_the_proxy_and_back_what_the_person_had() {
        let env = env_of(&[("HTTPS_PROXY", "http://theirs:1"), ("no_proxy", "intranet")]);
        let proxy = found(
            &env,
            Some(System::Manual {
                http: Some("system:3128".into()),
                https: Some("system:3128".into()),
                bypass: vec!["*.corp.example".into(), "localhost".into()],
            }),
        );
        let given = runtime_env(&proxy, &env);
        assert!(given.follow);
        let set = |name: &str| {
            given
                .set
                .iter()
                .find(|(key, _)| *key == name)
                .and_then(|(_, value)| value.clone())
        };
        for name in ["http_proxy", "HTTP_PROXY", "https_proxy", "HTTPS_PROXY"] {
            assert_eq!(set(name).as_deref(), Some("http://system:3128"), "{name}");
        }
        for name in ["no_proxy", "NO_PROXY"] {
            assert_eq!(
                set(name).as_deref(),
                Some("*.corp.example,localhost,intranet,127.0.0.1,::1,[::1]"),
                "{name}"
            );
        }
        assert_eq!(
            given.give_back,
            vec![
                ("http_proxy", None),
                ("HTTP_PROXY", None),
                ("https_proxy", None),
                ("HTTPS_PROXY", Some("http://theirs:1".into())),
            ]
        );

        // The environment's own proxy: nothing to give back but the case it didn't say.
        let theirs = env_of(&[("HTTPS_PROXY", "http://theirs:1")]);
        let given = runtime_env(&found(&theirs, None), &theirs);
        assert!(given.follow);
        assert_eq!(given.give_back, vec![("https_proxy", None)]);

        // None: Node doesn't follow the variables, and they stay as they are.
        assert_eq!(runtime_env(&Proxy::default(), &theirs), ProxyEnv::default());
    }

    #[test]
    fn a_running_runtime_is_told_the_proxy_now_or_that_there_is_none() {
        let env = env_of(&[("no_proxy", "corp.example")]);
        let manual = System::Manual {
            http: None,
            https: Some("proxy:3128".into()),
            bypass: vec!["*.lan".into()],
        };
        assert_eq!(
            said(&found(&env, Some(manual)), &env).to_json(),
            serde_json::json!({
                "type": "proxy",
                "http": null,
                "https": "http://proxy:3128",
                "bypass": "*.lan,corp.example,localhost,127.0.0.1,::1,[::1]",
            })
        );
        let none = said(&found(&env, Some(System::Direct)), &env).to_json();
        assert_eq!(
            (&none["http"], &none["https"]),
            (&serde_json::Value::Null, &serde_json::Value::Null)
        );
    }
}
