//! The sites an owner's pages have shown, whose storage goes as the person clears it: Chromium's DevTools clear a site's by
//! its name and have no asking for every site's at once, as Electron's `clearStorageData` did.
//!
//! A frame from another site keeps its storage by the page it is in too, under a key only Chromium makes, and often runs in a
//! process of its own, whose DevTools are a session of their own under the page's ([`watches`]).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use crate::web::Devtools;

/// The file in a profile's folder that says which sites its pages have shown.
const FILE: &str = "althar-sites.json";
const WITHIN: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Known {
    /// A site's name (`https://althar.dev`), or the key a frame of it keeps its storage by, which has a `^` in it.
    sites: HashSet<String>,
    /// The file doesn't say all of them.
    unwritten: bool,
}

/// Kept in the profile's own folder, so those of an earlier launch are known.
#[derive(Default)]
pub(crate) struct Sites {
    known: Mutex<Known>,
    file: Option<PathBuf>,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

impl Sites {
    /// Those of the profile in `folder`.
    pub(crate) fn of(folder: Option<String>) -> Sites {
        let file = folder.map(|folder| PathBuf::from(folder).join(FILE));
        let kept = file.as_ref().and_then(|path| std::fs::read(path).ok());
        let sites = kept.and_then(|kept| serde_json::from_slice(&kept).ok());
        let known = Known {
            sites: sites.unwrap_or_default(),
            unwritten: false,
        };
        Sites {
            known: Mutex::new(known),
            file,
        }
    }

    /// Keeps the site of an address a page showed.
    pub(crate) fn shows(&self, address: &str) {
        let origin = url::Url::parse(address).map(|url| url.origin());
        if let Ok(origin @ url::Origin::Tuple(..)) = origin {
            self.keeps(origin.ascii_serialization());
        }
    }

    fn keeps(&self, site: String) {
        let mut known = locked(&self.known);
        known.unwritten |= known.sites.insert(site);
        self.writes(&mut known);
    }

    /// Writes them whole, beside the file and then in its place, so a full disk leaves what it said; what couldn't be written
    /// is tried again with the next site shown.
    fn writes(&self, known: &mut Known) {
        let (true, Some(file)) = (known.unwritten, &self.file) else {
            return;
        };
        let write = || -> std::io::Result<()> {
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder)?;
            }
            let beside = file.with_extension("json.new");
            std::fs::write(&beside, serde_json::to_vec(&known.sites)?)?;
            std::fs::rename(beside, file)
        };
        match write() {
            Ok(()) => known.unwritten = false,
            Err(why) => eprintln!("althar-web: the sites a page showed weren't kept: {why}"),
        }
    }

    /// Clears what each stored, by the DevTools of a page in their profile: all it can, then why one couldn't be. Blocking.
    pub(crate) fn clear(&self, devtools: &Devtools) -> Result<(), String> {
        let sites = locked(&self.known).sites.clone();
        let mut failed = Ok(());
        for site in sites {
            let (method, named) = if site.contains('^') {
                ("Storage.clearDataForStorageKey", "storageKey")
            } else {
                ("Storage.clearDataForOrigin", "origin")
            };
            let params = json!({ named: site, "storageTypes": "all" });
            if let Err(why) = devtools.call(method, params, WITHIN) {
                failed = Err(why);
            }
        }
        failed
    }
}

/// Has the page's DevTools say its frames in processes of their own, each as a session under `session`, or under the page's.
pub(crate) fn watches(devtools: &Devtools, session: Option<&str>) {
    let params = json!({
        "autoAttach": true,
        "waitForDebuggerOnStart": false,
        "flatten": true,
        "filter": [{ "type": "iframe" }],
    });
    let _ = devtools.call_in(session, "Target.setAutoAttach", params, WITHIN);
}

/// Keeps the site of what an event of the page's DevTools says a frame shows, or a frame in a process of its own.
pub(crate) fn hears(sites: &Arc<Sites>, devtools: &Devtools, event: &Value) {
    let session = event["sessionId"].as_str().map(str::to_owned);
    let asks = |session: Option<String>, frame: Value, starts: bool| {
        let (sites, devtools) = (sites.clone(), devtools.clone());
        std::thread::spawn(move || {
            let session = session.as_deref();
            if starts {
                watches(&devtools, session);
                let _ = devtools.call_in(session, "Page.enable", json!({}), WITHIN);
            }
            let key = devtools.call_in(
                session,
                "Storage.getStorageKey",
                json!({ "frameId": frame }),
                WITHIN,
            );
            match key.as_ref().ok().and_then(|key| key["storageKey"].as_str()) {
                Some(key) if key.contains('^') => sites.keeps(key.to_owned()),
                Some(key) => sites.shows(key),
                None => {}
            }
        });
    };
    let params = &event["params"];
    match event["method"].as_str() {
        Some("Page.frameNavigated") => {
            let frame = &params["frame"];
            sites.shows(frame["url"].as_str().unwrap_or(""));
            if session.is_some() || !frame["parentId"].is_null() {
                asks(session, frame["id"].clone(), false);
            }
        }
        // It may have shown its site before it was heard, so it is asked for that too.
        Some("Target.attachedToTarget") => {
            let (own, frame) = (&params["sessionId"], &params["targetInfo"]["targetId"]);
            asks(own.as_str().map(str::to_owned), frame.clone(), true);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_that_couldnt_be_written_is_with_the_next() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("task-1");
        let named = Some(folder.to_string_lossy().into_owned());
        // A file where the folder goes: nothing can be written in it.
        std::fs::write(&folder, "").unwrap();
        let sites = Sites::of(named.clone());
        sites.shows("https://one.dev/a?b");
        std::fs::remove_file(&folder).unwrap();
        sites.shows("https://two.dev/");
        sites.shows("about:blank");
        let known = Sites::of(named).known.into_inner().unwrap().sites;
        let said = ["https://one.dev", "https://two.dev"].map(str::to_owned);
        assert_eq!(known, HashSet::from(said));
    }
}
