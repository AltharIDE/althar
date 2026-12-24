//! What pages keep, their cookies and storage, and when it goes: as one closes, as a task is settled, as Althar quits, or at
//! the person's word.

use std::{sync::Arc, time::Duration};

use serde_json::json;

use crate::{
    cookies::{CookieKeep, Moment, clears_at, owner_of_folder, owner_of_str, partition_of},
    driven::Desk,
    protocol::{PageId, ToHelper},
};

use super::{Beside, locked};

/// How long the person has pages keep their cookies and storage, now.
pub type Keep = Arc<dyn Fn() -> CookieKeep + Send + Sync>;

/// How long CEF has to let go of a page's files once it is closed.
pub(super) const LETS_GO: Duration = Duration::from_secs(2);

impl Beside {
    /// How long the person has pages keep what they keep; given once, as Althar starts, when what a quit left behind that was
    /// to go with it goes. What a task kept that was settled while Althar wasn't running goes
    /// once the runtime is there to say so ([`Beside::owners_kept`]).
    pub fn set_keep(&self, keep: Keep) {
        if self.keep.set(keep).is_err() || !clears_at(self.keeps(), Moment::Started) {
            return;
        }
        let beside = self.clone();
        std::thread::spawn(move || {
            for (folder, owner) in beside.web.profiles() {
                let owner = owner_of_folder(&owner);
                if owner.is_some_and(|owner| beside.page_of(&owner.id).is_none()) {
                    let _ = std::fs::remove_dir_all(folder);
                }
            }
        });
    }

    /// Althar quits: what its pages keep only until then goes, once the helper has let go of the files. Blocking.
    pub fn quit(&self) {
        if !clears_at(self.keeps(), Moment::Quit) {
            return;
        }
        self.web.stop_now();
        for (folder, owner) in self.web.profiles() {
            if owner_of_folder(&owner).is_some() {
                let _ = std::fs::remove_dir_all(folder);
            }
        }
    }

    /// Whether how long pages keep things is known: nothing is thrown away on a guess.
    pub fn knows_keep(&self) -> bool {
        self.keep.get().is_some()
    }

    /// How long pages keep their cookies: until the task is done, where the person's choice isn't known yet.
    pub fn keeps(&self) -> CookieKeep {
        self.keep.get().map_or(CookieKeep::Task, |keep| keep())
    }

    /// The owners whose pages kept something, for the runtime to say which are over (pages.ts's `ownersOnDisk`).
    pub fn owners_kept(&self) -> Vec<String> {
        let folders = self.web.profiles().into_iter();
        folders
            .filter_map(|(_, folder)| Some(owner_of_folder(&folder)?.id))
            .collect()
    }

    /// Tasks settled, or projects removed: their pages close and what they kept goes, unless the person has each site
    /// keep its own, which leaves both (pages.ts's `moment`).
    pub fn settle(&self, owners: &[String]) {
        if !clears_at(self.keeps(), Moment::Settled) {
            return;
        }
        for owner in owners {
            let slept = locked(&self.asleep).remove(owner);
            let held = locked(&self.pages).remove(owner);
            if let Some(held) = &held {
                self.web.close(held.page);
            }
            // One asleep has a tab too, which would open on nothing.
            if held.is_some() || slept.is_some() {
                self.tell(owner, None);
            }
            if let Some(tunnels) = self.tunnels.get() {
                tunnels.release(owner);
            }
            // What its pages kept goes with it, once CEF has let go of the files.
            if let Some(folder) = self.folder_of(owner) {
                self.throws_away(owner, folder);
            }
        }
    }

    /// Throws away what an owner's pages kept, once CEF has let go of the files, unless one is opened again meanwhile.
    pub(super) fn throws_away(&self, owner: &str, folder: String) {
        let (beside, owner) = (self.clone(), owner.to_owned());
        let opened = locked(&self.opens).get(&owner).copied();
        std::thread::spawn(move || {
            std::thread::sleep(LETS_GO);
            // Held as it goes, so a page opened then opens on what is left of it: nothing.
            let opens = locked(&beside.opens);
            if opens.get(&owner).copied() == opened {
                let _ = std::fs::remove_dir_all(folder);
            }
        });
    }

    /// How many times an owner's page was closed, one that was still to open among them.
    pub fn closes(&self, owner: &str) -> u64 {
        locked(&self.closes).get(owner).copied().unwrap_or_default()
    }

    /// Closes an owner's page at the person's word: it isn't kept asleep, and its watchers hear it gone.
    pub fn close(&self, owner: &str) {
        *locked(&self.closes).entry(owner.to_owned()).or_default() += 1;
        locked(&self.asleep).remove(owner);
        let held = locked(&self.pages).remove(owner);
        if let Some(held) = held {
            if clears_at(self.keeps(), Moment::Closed) {
                // Kept only until it closes: what it kept goes first, which only a page of its can do.
                let (beside, owner) = (self.clone(), owner.to_owned());
                let opened = locked(&self.opens).get(&owner).copied();
                std::thread::spawn(move || {
                    let _ = beside.forgets(held.page, &held.desk);
                    beside.web.close(held.page);
                    // And what an earlier launch's pages kept, unless it was opened again meanwhile.
                    let folder = beside.folder_of(&owner);
                    std::thread::sleep(LETS_GO);
                    // Held as it goes, so a page opened then opens on what is left of it: nothing.
                    let opens = locked(&beside.opens);
                    if let Some(folder) = folder.filter(|_| opens.get(&owner).copied() == opened) {
                        let _ = std::fs::remove_dir_all(folder);
                    }
                });
            } else {
                self.web.close(held.page);
            }
            self.tell(owner, None);
        } else if clears_at(self.keeps(), Moment::Closed)
            && let Some(folder) = self.folder_of(owner)
        {
            // Asleep, or stopped with the helper: what it kept goes all the same, unless it is opened again meanwhile.
            self.throws_away(owner, folder);
        }
        if let Some(tunnels) = self.tunnels.get() {
            tunnels.release(owner);
        }
    }

    /// Clears what an owner's pages kept (cookies, storage, cache) at the person's word, and loads its page again
    /// (pages.ts's `clear`). Blocking: it asks the page's DevTools.
    pub fn clear(&self, owner: &str) -> Result<(), String> {
        let open = locked(&self.pages)
            .get(owner)
            .map(|held| (held.page, held.desk.clone()));
        let Some((page, desk)) = open else {
            // None of its own open: its folder goes whole.
            let _opens = locked(&self.opens);
            return match self.folder_of(owner).map(std::fs::remove_dir_all) {
                Some(Err(why)) if why.kind() != std::io::ErrorKind::NotFound => {
                    Err(why.to_string())
                }
                _ => Ok(()),
            };
        };
        self.forgets(page, &desk)?;
        self.web.send(ToHelper::Move {
            page,
            to: "reload".into(),
        });
        Ok(())
    }

    /// Clears what every page beside a conversation kept, at the person's word (pages.ts's `clearAll`): each open page's
    /// through its DevTools, loaded again after, and the folder whole of every one with no page open. Blocking.
    pub fn clear_all(&self) -> Result<(), String> {
        let open: Vec<String> = locked(&self.pages).keys().cloned().collect();
        let mut failed = Ok(());
        for owner in open {
            // One closed meanwhile has its folder below.
            if let Err(why) = self.clear(&owner)
                && self.page_of(&owner).is_some()
            {
                failed = Err(why);
            }
        }
        // Held as they go, so a page opened then opens on what is left of it: nothing.
        let _opens = locked(&self.opens);
        for (folder, name) in self.web.profiles() {
            if owner_of_folder(&name).is_some_and(|owner| self.page_of(&owner.id).is_none())
                && let Err(why) = std::fs::remove_dir_all(folder)
                && why.kind() != std::io::ErrorKind::NotFound
            {
                failed = Err(why.to_string());
            }
        }
        failed
    }

    /// The folder of an owner's profile.
    pub(super) fn folder_of(&self, owner: &str) -> Option<String> {
        let owner = owner_of_str(owner)?;
        self.web
            .profile_dir(partition_of(&owner).trim_start_matches("persist:"))
    }

    /// Clears what a page's profile keeps: its cookies and cache, and what the sites it has shown stored. Blocking.
    pub(super) fn forgets(&self, page: PageId, desk: &Desk) -> Result<(), String> {
        let devtools = self.web.devtools(page).ok_or("the page closed")?;
        let within = Duration::from_secs(10);
        devtools.call("Network.clearBrowserCookies", json!({}), within)?;
        devtools.call("Network.clearBrowserCache", json!({}), within)?;
        self.web.send(ToHelper::ForgetSignIns { page });
        desk.sites.clear(&devtools)
    }
}
