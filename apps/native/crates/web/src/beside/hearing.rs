//! What a page says as it runs: its helper's events, and its DevTools' console.

use std::{
    sync::atomic::Ordering,
    sync::mpsc::Sender,
    sync::{Arc, Mutex},
    time::Duration,
};

use serde_json::{Value, json};

use crate::{
    addresses::{Refusal, sign_in_of},
    drive::logs::{LogKind, Logs},
    drive::words::dialog_of,
    driven::Desk,
    protocol::{FromHelper, PageId},
    sites,
    web::Devtools,
    web::PageEvent,
};

use super::{Asleep, BLANK, Beside, Line, Standing, host_of, locked};

/// Where a console message came from, as a line of a file: ` (app.js:12)`; nothing for a message with no place
/// (pages.ts's `sourceWords`). DevTools counts lines from 0.
pub(super) fn source_words(source: &Value, line: &Value) -> String {
    let source = source.as_str().unwrap_or("");
    let file = (source.split(['?', '#']).next())
        .and_then(|path| path.rsplit('/').find(|part| !part.is_empty()))
        .unwrap_or("");
    if file.is_empty() || source.starts_with("about:") {
        return String::new();
    }
    match line.as_u64() {
        Some(line) => format!(" ({file}:{})", line + 1),
        None => format!(" ({file})"),
    }
}

fn page_in(event: &PageEvent) -> Option<PageId> {
    match event {
        PageEvent::Said(FromHelper::Closed { page }) => Some(*page),
        _ => None,
    }
}

impl Beside {
    /// Gives a page the focus an agent's action emulated back, and a touch screen its mouse, once the dialog that held it
    /// is answered.
    pub(super) fn relax(&self, page: PageId, touch: bool) {
        let Some(devtools) = self.web.devtools(page) else {
            return;
        };
        std::thread::spawn(move || {
            let within = Duration::from_secs(10);
            let focus = json!({ "enabled": false });
            let _ = devtools.call("Emulation.setFocusEmulationEnabled", focus, within);
            if touch {
                let touches = json!({ "enabled": true, "configuration": "mobile" });
                let _ = devtools.call("Emulation.setEmitTouchEventsForMouse", touches, within);
            }
        });
    }
}

/// One page's own: what its helper says of it, put where its owner's calls, its bar and its watchers find it.
pub(super) struct Hearing {
    pub(super) beside: Beside,
    pub(super) owner: String,
    pub(super) standing: Arc<Mutex<Standing>>,
    pub(super) watchers: Arc<Mutex<Vec<Sender<PageEvent>>>>,
    pub(super) newest: Arc<Mutex<Option<PageEvent>>>,
    pub(super) logs: Arc<Mutex<Logs>>,
    pub(super) desk: Arc<Desk>,
}

impl Hearing {
    pub(super) fn hear(&self, event: &PageEvent) {
        // What the person's browser opens, where no view of the page is there to open it.
        let mut unseen = None;
        match event {
            PageEvent::Frame { .. } => *locked(&self.newest) = Some(event.clone()),
            PageEvent::Said(FromHelper::Address {
                url,
                loading,
                can_back,
                can_forward,
                ..
            }) => {
                self.desk.sites.shows(url);
                let mut standing = locked(&self.standing);
                if !url.is_empty() {
                    standing.url = url.clone();
                }
                if standing.loading && !loading {
                    standing.loads += 1;
                }
                // A new page clears what was said of the last.
                if *loading && !standing.loading {
                    standing.line = None;
                    standing.preview_files = 0;
                }
                standing.loading = *loading;
                standing.back = *can_back;
                standing.forward = *can_forward;
            }
            PageEvent::Said(FromHelper::Title { title, .. }) => {
                locked(&self.standing).title = title.clone()
            }
            PageEvent::Said(FromHelper::Dialog {
                kind,
                message,
                default,
                ..
            }) => {
                let said = json!({ "type": kind, "message": message, "defaultPrompt": default });
                locked(&self.standing).dialog = dialog_of(&said);
            }
            PageEvent::Said(FromHelper::AskedToStay { .. }) => {
                self.desk.left_unsaved.store(true, Ordering::SeqCst);
            }
            PageEvent::Said(FromHelper::DialogClosed { page }) => {
                let mut standing = locked(&self.standing);
                let answered = standing.dialog.take().is_some();
                // An agent's answer gives the page its focus back itself.
                if answered {
                    self.beside
                        .relax(*page, standing.mobile && !standing.pointing);
                }
            }
            PageEvent::Said(FromHelper::Failed { words, url, .. }) => {
                locked(&self.standing).line = Some(Line::Failed { host: host_of(url) });
                locked(&self.logs).add(LogKind::Network, "error", &format!("{url}: {words}"));
            }
            PageEvent::Said(FromHelper::Download { name, offered, .. }) => {
                let mut standing = locked(&self.standing);
                standing.line = Some(Line::Download {
                    name: name.clone(),
                    offered: offered.is_some(),
                });
                standing.download = offered.clone();
            }
            PageEvent::Said(FromHelper::Refused { url, why, .. }) => {
                let refusal = [Refusal::File, Refusal::Scheme, Refusal::Address]
                    .into_iter()
                    .find(|refusal| refusal.as_str() == why);
                if let (Some(refusal), false) = (refusal, url == BLANK) {
                    locked(&self.standing).line = Some(Line::Refused(refusal));
                }
            }
            PageEvent::Said(FromHelper::Fetched {
                method,
                url,
                failed,
                needed,
                run,
                ..
            }) => {
                if let Some(why) = failed {
                    let said = format!("{method} {url} {why}");
                    locked(&self.logs).add(LogKind::Network, "error", &said);
                }
                let mut standing = locked(&self.standing);
                // Of the run the page shows, not another its page asks something of.
                let own = *run && host_of(url) == host_of(&standing.url);
                let tells = if failed.is_some() {
                    let stops = own && *needed;
                    if stops {
                        standing.line = Some(Line::Preview);
                    }
                    stops
                } else {
                    if own && standing.loading {
                        standing.preview_files += 1;
                    }
                    // A burst of modules needs only a few updates in the window.
                    own && standing.loading && standing.preview_files.is_multiple_of(10)
                };
                if !tells {
                    return;
                }
            }
            PageEvent::Said(FromHelper::Outside { url, from, .. }) => {
                if let Some(service) = sign_in_of(url) {
                    locked(&self.standing).line = Some(Line::SignIn(service));
                }
                unseen = Some(from.as_ref().unwrap_or(url).clone());
            }
            PageEvent::Said(FromHelper::Asked { what, host, .. }) => {
                locked(&self.standing).line = Some(Line::Asked {
                    asked: what.clone(),
                    host: host.clone(),
                });
            }
            PageEvent::Said(FromHelper::Crashed { .. }) => {
                let mut standing = locked(&self.standing);
                standing.line = Some(Line::Gone);
                standing.loading = false;
                standing.dialog = None;
            }
            PageEvent::Said(FromHelper::Closed { .. }) | PageEvent::Gone => {
                let mut pages = locked(&self.beside.pages);
                if matches!(event, PageEvent::Gone)
                    || pages
                        .get(&self.owner)
                        .is_some_and(|held| Some(held.page) == page_in(event))
                {
                    pages.remove(&self.owner);
                    // The whole helper went, not the page: it opens again where it was, as one asleep does.
                    if matches!(event, PageEvent::Gone) {
                        let mark = locked(&self.logs).mark();
                        let kept = Asleep {
                            stopped: true,
                            ..Asleep::of(&locked(&self.standing), mark)
                        };
                        locked(&self.beside.asleep).insert(self.owner.clone(), kept);
                    }
                }
            }
            _ => {}
        }
        let watched = {
            let mut watchers = locked(&self.watchers);
            watchers.retain(|watcher| watcher.send(event.clone()).is_ok());
            !watchers.is_empty()
        };
        if let (false, Some(address), Some(outside)) = (watched, unseen, self.beside.outside.get())
        {
            outside(&address);
        }
    }
}

/// Hears a page's DevTools on threads of their own: its console and what its scripts throw, for `logs`, a file it was
/// kept from following, for its bar, and each new document.
pub(super) fn console(
    devtools: Devtools,
    standing: Arc<Mutex<Standing>>,
    watchers: Arc<Mutex<Vec<Sender<PageEvent>>>>,
    logs: Arc<Mutex<Logs>>,
    desk: Arc<Desk>,
) {
    let (events, hearing) = (devtools.events(), devtools.clone());
    std::thread::spawn(move || {
        for event in events {
            sites::hears(&desk.sites, &hearing, &event);
            match event["method"].as_str() {
                // A link to a file on this computer, which Chromium keeps a page from following: said under
                // the bar, as an address refused is (pages.ts's `console-message`).
                Some("Log.entryAdded") => {
                    let entry = &event["params"]["entry"];
                    let (level, text) = (
                        entry["level"].as_str().unwrap_or(""),
                        entry["text"].as_str().unwrap_or(""),
                    );
                    if crate::guards::blocked_file(level, text) {
                        locked(&standing).line = Some(Line::Refused(Refusal::File));
                        locked(&watchers)
                            .retain(|watcher| watcher.send(PageEvent::Changed).is_ok());
                    }
                    let from = source_words(&entry["url"], &entry["lineNumber"]);
                    locked(&logs).add(LogKind::Console, level, &format!("{text}{from}"));
                }
                Some("Page.frameNavigated") => {
                    let frame = &event["params"]["frame"];
                    // A new document: the refs of a snapshot of the last name nothing in it.
                    if frame["parentId"].is_null() && event["sessionId"].is_null() {
                        desk.documents.fetch_add(1, Ordering::SeqCst);
                    }
                }
                Some("Runtime.consoleAPICalled") => {
                    let level = event["params"]["type"].as_str().unwrap_or("log").to_owned();
                    let text: Vec<String> = event["params"]["args"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|arg| {
                            arg["value"]
                                .as_str()
                                .map(str::to_owned)
                                .or_else(|| arg["description"].as_str().map(str::to_owned))
                                .unwrap_or_else(|| arg["value"].to_string())
                        })
                        .collect();
                    let at = &event["params"]["stackTrace"]["callFrames"][0];
                    let from = source_words(&at["url"], &at["lineNumber"]);
                    let said = format!("{}{from}", text.join(" "));
                    locked(&logs).add(LogKind::Console, &level, &said);
                }
                Some("Runtime.exceptionThrown") => {
                    let details = &event["params"]["exceptionDetails"];
                    let text = details["exception"]["description"]
                        .as_str()
                        .or(details["text"].as_str())
                        .unwrap_or("");
                    let from = source_words(&details["url"], &details["lineNumber"]);
                    locked(&logs).add(LogKind::Console, "error", &format!("{text}{from}"));
                }
                _ => {}
            }
        }
    });
    let enable = devtools;
    std::thread::spawn(move || {
        let _ = enable.call("Runtime.enable", json!({}), Duration::from_secs(10));
        let _ = enable.call("Page.enable", json!({}), Duration::from_secs(10));
        let _ = enable.call("Log.enable", json!({}), Duration::from_secs(10));
        sites::watches(&enable, None);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_the_line_of_the_file_a_console_message_came_from() {
        let said = |url: &str, line: Value| source_words(&json!(url), &line);
        assert_eq!(
            said("http://localhost/js/app.js?v=2", json!(11)),
            " (app.js:12)"
        );
        assert_eq!(said("http://localhost/", Value::Null), " (localhost)");
        assert_eq!(said("about:blank", json!(3)), "");
        assert_eq!(said("", json!(3)), "");
    }
}
