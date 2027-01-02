//! The tunnels the pages beside the conversations reach runs on workers through (ADR-100; `workerTunnels.ts`): one for
//! each run, a loopback origin of its own on this computer that answers only a request carrying its secret
//! ([`loopback`]), made the first time a page opens the run. The page loads the tunnel's own address, so it goes back,
//! forward and reloads as on any page.
//!
//! A tunnel belongs to the pages that opened it, by their owners, and lasts as long as one of them may come back to it,
//! asleep or awake: it closes once every one of them has closed for good. Its secret goes only with what one of those
//! pages asks of it, and, for the page going there, only where Althar sent it there or where the tunnel's own document
//! sent it on: a site elsewhere that sends the page there gets nothing added, and is refused. The helper adds it, which
//! sees each request ([`carries`]); the window tells it the tunnels a page opened.

use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};

use url::Url;

pub mod loopback;

use loopback::{Loopback, Worker};

/// The scheme a run on a worker is at, as the runtime gives its address (`workerPreviewAddress`).
pub const WORKER_PREVIEW_SCHEME: &str = "althar-preview";

/// A run on a worker, and where on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub project_id: String,
    pub launch_id: String,
    pub path: String,
}

fn id(text: &str, prefix: &str) -> bool {
    text.strip_prefix(prefix).is_some_and(|rest| {
        rest.len() == 32
            && rest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

/// The run an address on a worker is of; `None` for any other address (`workerPreviewTarget`).
pub fn target_of(address: &str) -> Option<Target> {
    let url = Url::parse(address).ok()?;
    if url.scheme() != WORKER_PREVIEW_SCHEME
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let (launch_id, project_id) = url.host_str()?.split_once('.')?;
    if !id(launch_id, "proc_") || !id(project_id, "proj_") {
        return None;
    }
    let path = match url.path() {
        "" => "/",
        path => path,
    };
    let query = url.query().map(|query| format!("?{query}"));
    Some(Target {
        project_id: project_id.to_owned(),
        launch_id: launch_id.to_owned(),
        path: format!("{path}{}", query.unwrap_or_default()),
    })
}

/// A tunnel as the helper knows it: requests to `host` carry `secret`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Way {
    pub host: String,
    pub secret: String,
}

struct Tunnel {
    target: Target,
    local: Arc<Loopback>,
    /// The owners whose pages opened it.
    owners: HashSet<String>,
}

/// Opens the way to a run on its worker.
type Reach = Box<dyn Fn(&Target) -> Arc<dyn Worker> + Send + Sync>;

/// Every tunnel open, by its run.
pub struct Tunnels {
    reach: Reach,
    open: Mutex<HashMap<String, Tunnel>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

impl Tunnels {
    pub fn new(reach: impl Fn(&Target) -> Arc<dyn Worker> + Send + Sync + 'static) -> Tunnels {
        Tunnels {
            reach: Box::new(reach),
            open: Mutex::default(),
        }
    }

    /// The address an owner's page loads for a run's: its tunnel's, made where there is none yet.
    pub fn reach(&self, owner: &str, target: &Target) -> io::Result<String> {
        let mut open = locked(&self.open);
        if !open.contains_key(&target.launch_id) {
            let local = Arc::new(Loopback::open((self.reach)(target))?);
            open.insert(
                target.launch_id.clone(),
                Tunnel {
                    target: target.clone(),
                    local,
                    owners: HashSet::new(),
                },
            );
        }
        let tunnel = open
            .get_mut(&target.launch_id)
            .ok_or_else(|| io::Error::other("no tunnel"))?;
        tunnel.owners.insert(owner.to_owned());
        Ok(format!("{}{}", tunnel.local.origin, target.path))
    }

    /// The tunnels an owner's page opened, which its requests may carry the secrets of.
    pub fn ways(&self, owner: &str) -> Vec<Way> {
        let mut ways: Vec<Way> = (locked(&self.open).values())
            .filter(|tunnel| tunnel.owners.contains(owner))
            .map(|tunnel| Way {
                host: tunnel.local.host.clone(),
                secret: tunnel.local.secret.clone(),
            })
            .collect();
        ways.sort_by(|a, b| a.host.cmp(&b.host));
        ways
    }

    /// The run a page's address is of, where the page is on a tunnel.
    pub fn run_of(&self, address: &str) -> Option<Target> {
        let host = host_of(address)?;
        (locked(&self.open).values())
            .find(|tunnel| tunnel.local.host == host)
            .map(|tunnel| tunnel.target.clone())
    }

    /// An owner's page closed for good: the tunnels no other page opened close with it.
    pub fn release(&self, owner: &str) {
        // Closed once the list is let go: a tunnel closing waits on its own threads' list.
        let _gone: Vec<Tunnel> = {
            let mut open = locked(&self.open);
            for tunnel in open.values_mut() {
                tunnel.owners.remove(owner);
            }
            let over: Vec<String> = (open.iter())
                .filter(|(_, tunnel)| tunnel.owners.is_empty())
                .map(|(run, _)| run.clone())
                .collect();
            over.iter().filter_map(|run| open.remove(run)).collect()
        };
    }
}

/// An address's host with its port, as a tunnel is known by.
pub fn host_of(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

/// What the helper knows of a request a page makes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Asked<'a> {
    pub url: &'a str,
    /// The page itself goes there, rather than a part of it or something it reads.
    pub main_frame: bool,
    /// The address of the frame that asks, and the referrer, where there is one.
    pub frame: Option<&'a str>,
    pub referrer: Option<&'a str>,
    /// The host Althar sent the page to, while it is still going there.
    pub sent: Option<&'a str>,
}

/// The secret a page's request carries: to a tunnel the page opened, from a document of the tunnel's own, or the page
/// going there as Althar sent it.
pub fn carries<'a>(ways: &'a [Way], asked: &Asked<'_>) -> Option<&'a str> {
    let host = host_of(asked.url)?;
    let way = ways.iter().find(|way| way.host == host)?;
    let from = asked
        .frame
        .and_then(host_of)
        .or_else(|| asked.referrer.and_then(host_of));
    let own = from.as_deref() == Some(&*host);
    let sent = asked.main_frame && asked.sent == Some(&*host);
    (own || sent).then_some(way.secret.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUN: &str = "althar-preview://proc_0123456789abcdef0123456789abcdef.proj_0123456789abcdef0123456789abcdef";

    struct Nowhere;

    impl Worker for Nowhere {
        fn open(&self) -> Result<loopback::WorkerSocket, loopback::OpenFailed> {
            Err(loopback::OpenFailed::default())
        }
        fn whole(&self, _: &str, _: &str) -> Option<Result<loopback::Whole, loopback::OpenFailed>> {
            None
        }
    }

    #[test]
    fn a_run_on_a_worker_is_known_by_its_address_alone() {
        let target = target_of(&format!("{RUN}/a/b?c=1#d")).expect("a run");
        assert_eq!(target.launch_id, "proc_0123456789abcdef0123456789abcdef");
        assert_eq!(target.path, "/a/b?c=1");
        assert_eq!(target_of(RUN).expect("a run").path, "/");
        for address in [
            "http://localhost:3000/",
            "althar-preview://proc_1.proj_1/",
            &format!("{RUN}.more/"),
            &format!("{RUN}:80/"),
            &RUN.replace("://", "://me@"),
        ] {
            assert_eq!(target_of(address), None, "{address}");
        }
    }

    #[test]
    fn a_tunnel_is_made_once_and_closes_as_every_page_that_opened_it_has() {
        let tunnels = Tunnels::new(|_| Arc::new(Nowhere));
        let target = target_of(&format!("{RUN}/a")).expect("a run");
        let first = tunnels.reach("task-1", &target).expect("a tunnel");
        assert!(first.starts_with("http://127.0.0.1:") && first.ends_with("/a"));
        assert_eq!(tunnels.reach("task-2", &target).expect("the same"), first);
        assert_eq!(tunnels.ways("task-1"), tunnels.ways("task-2"));
        assert_eq!(tunnels.ways("task-3"), []);
        assert_eq!(tunnels.run_of(&first), Some(target));
        let host = host_of(&first).unwrap();
        tunnels.release("task-1");
        assert!(std::net::TcpStream::connect(&host).is_ok(), "still open");
        tunnels.release("task-2");
        assert_eq!(tunnels.run_of(&first), None);
        // The listener goes with its thread, a moment after.
        let by = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::net::TcpStream::connect(&host).is_ok() {
            assert!(std::time::Instant::now() < by, "it never closed");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    #[test]
    fn its_secret_goes_with_what_its_own_page_asks_and_where_althar_sent_it() {
        let ways = [Way {
            host: "127.0.0.1:4000".into(),
            secret: "s".into(),
        }];
        let to = Asked {
            url: "http://127.0.0.1:4000/x",
            ..Asked::default()
        };
        let own = Some("http://127.0.0.1:4000/");
        let site = Some("https://site.example/");
        let given = |asked: Asked<'_>| carries(&ways, &asked).is_some();
        assert!(given(Asked { frame: own, ..to }));
        assert!(given(Asked {
            referrer: own,
            main_frame: true,
            ..to
        }));
        assert!(given(Asked {
            main_frame: true,
            sent: Some("127.0.0.1:4000"),
            ..to
        }));
        assert!(!given(to), "asked from nowhere");
        assert!(!given(Asked { frame: site, ..to }));
        assert!(!given(Asked {
            main_frame: true,
            referrer: site,
            ..to
        }));
        assert!(
            !given(Asked {
                sent: Some("127.0.0.1:4000"),
                frame: site,
                ..to
            }),
            "a part of a site's page isn't the page going there"
        );
        assert!(!given(Asked {
            url: "http://127.0.0.1:4001/",
            frame: own,
            ..to
        }));
    }
}
