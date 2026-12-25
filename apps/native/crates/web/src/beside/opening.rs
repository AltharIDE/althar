//! Opening an owner's page, in its own profile, new or where one that slept was.

use std::{
    sync::mpsc::Sender,
    sync::{Arc, Mutex},
    time::Instant,
};

use crate::{
    cookies::{Owner, partition_of},
    devices::Viewport,
    drive::logs::{CAPACITY, logs_of},
    driven::Desk,
    protocol::{PageId, Purpose},
    web::{Opening, PageEvent},
};

use super::{
    Asleep, BLANK, Beside, Held, Standing, UNSHOWN,
    hearing::{Hearing, console},
    locked,
};

impl Beside {
    /// Opens an owner's page, in its own profile, keeping what it says.
    pub(crate) fn open(
        &self,
        owner: &Owner,
        url: &str,
    ) -> Result<(PageId, Arc<Mutex<Standing>>), String> {
        self.open_from(owner, url, None)
    }

    /// Opens a page that slept where it was, its log going on from where it stood; its viewport is emulated by who wakes it.
    pub(crate) fn wake(
        &self,
        owner: &Owner,
        asleep: &Asleep,
    ) -> Result<(PageId, Arc<Mutex<Standing>>), String> {
        self.open_from(owner, &asleep.url, Some(asleep))
    }

    pub(super) fn open_from(
        &self,
        owner: &Owner,
        url: &str,
        woke: Option<&Asleep>,
    ) -> Result<(PageId, Arc<Mutex<Standing>>), String> {
        let _one = locked(&self.opening);
        if let Some((page, standing)) = self.held(&owner.id) {
            // Another opened it meanwhile; this one's address, where it has one of its own, is gone to.
            if woke.is_none() && url != BLANK {
                self.go(&owner.id, page, url);
            }
            return Ok((page, standing));
        }
        *locked(&self.opens).entry(owner.id.clone()).or_default() += 1;
        let standing = Arc::new(Mutex::new(Standing {
            url: url.to_owned(),
            loading: url != BLANK,
            scale: 1.0,
            viewport: woke.map_or(Viewport::Fit, |woke| woke.viewport),
            ..Standing::default()
        }));
        let watchers: Arc<Mutex<Vec<Sender<PageEvent>>>> = Arc::default();
        let newest: Arc<Mutex<Option<PageEvent>>> = Arc::default();
        let logs = Arc::new(Mutex::new(logs_of(
            CAPACITY,
            woke.map_or(0, |woke| woke.mark),
        )));
        let desk = Arc::new(Desk::of(self.folder_of(&owner.id)));
        if woke.is_some() {
            desk.sleeps();
        }
        desk.sites.shows(url);
        let hearing = Hearing {
            beside: self.clone(),
            owner: owner.id.clone(),
            standing: standing.clone(),
            watchers: watchers.clone(),
            newest: newest.clone(),
            logs: logs.clone(),
            desk: desk.clone(),
        };
        // The folder Electron's partition kept it in (`task-<hex>`), so what a page kept is found the same way.
        let profile = partition_of(owner)
            .trim_start_matches("persist:")
            .to_owned();
        let ways = (self.tunnels.get()).map_or_else(Vec::new, |tunnels| tunnels.ways(&owner.id));
        let page = self
            .web
            .open_through(
                Opening {
                    url: url.to_owned(),
                    width: UNSHOWN.0,
                    height: UNSHOWN.1,
                    scale: 1.0,
                    purpose: Purpose::Beside,
                    profile: Some(profile),
                    listening: Vec::new(),
                    allowed: Vec::new(),
                },
                ways,
                move |event| hearing.hear(&event),
            )
            .map_err(|why| why.words())?;
        // The page's console, kept from its start for `logs`.
        if let Some(devtools) = self.web.devtools(page) {
            console(
                devtools,
                standing.clone(),
                watchers.clone(),
                logs.clone(),
                desk.clone(),
            );
        }
        locked(&self.pages).insert(
            owner.id.clone(),
            Held {
                page,
                standing: standing.clone(),
                watchers,
                newest,
                logs,
                shown: false,
                hidden_since: Instant::now(),
                fitted: None,
                calls: 0,
                desk,
                working: false,
                works: 0,
            },
        );
        locked(&self.asleep).remove(&owner.id);
        self.tell(&owner.id, Some(page));
        Ok((page, standing))
    }
}
