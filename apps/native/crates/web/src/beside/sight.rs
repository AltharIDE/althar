//! Whether a page is on show: one shown is laid out for its view, one hidden for its viewport, whole, and those hidden
//! longest go to sleep.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde_json::json;

use crate::{
    cookies::owner_of_str,
    devices::{browser_agent, device_of, mobile_agent},
    protocol::{PageId, ToHelper},
};

use super::{Asleep, Beside, Fitted, Standing, UNSHOWN, locked};

/// How many pages whose conversations aren't on show are kept awake; past them, those hidden longest sleep
/// (pages.ts's `KEPT_HIDDEN`).
pub const KEPT_HIDDEN: usize = 3;

impl Beside {
    /// Whether an owner's conversation is on show: a page shown is kept awake, and one asleep wakes where it was; a
    /// page hidden may go to sleep, past the few kept.
    pub fn shown(&self, owner: &str, shown: bool) {
        let asleep = locked(&self.asleep).get(owner).cloned();
        if let (true, Some(asleep), Some(named)) = (shown, asleep, owner_of_str(owner))
            && self.page_of(owner).is_none()
            && let Ok((page, standing)) = self.wake(&named, &asleep)
        {
            self.emulates(page, standing);
        }
        let told = locked(&self.pages).get_mut(owner).map(|held| {
            if held.shown && !shown {
                held.hidden_since = Instant::now();
            }
            held.shown = shown;
            held.page
        });
        // Hidden, a page draws nothing and its timers slow, as a hidden view's in Electron.
        if let Some(page) = told {
            self.web.send(ToHelper::Shown { page, shown });
            if !shown {
                self.unseen(owner, page);
            } else {
                self.seen(owner, page);
            }
        }
        self.sleep();
    }

    /// Lays a page no conversation shows out at its viewport's own size, whole, for an agent to read and picture
    /// (pages.ts's `unseen`), until it is shown again.
    pub(super) fn unseen(&self, owner: &str, page: PageId) {
        let Some((_, standing)) = self.held(owner) else {
            return;
        };
        let (size, scale) = {
            let mut standing = locked(&standing);
            let scale = (
                standing.viewport,
                std::mem::replace(&mut standing.scale, 1.0),
            );
            let size = device_of(standing.viewport).map_or(UNSHOWN, |device| {
                (device.width as u32, device.height as u32)
            });
            (size, scale)
        };
        let hidden = (size.0, size.1, 1.0);
        let before = self.web.size_of(page);
        if let Some(held) = locked(&self.pages).get_mut(owner) {
            // Hidden twice, it is as it was the first time.
            let (size, scale) = match held.fitted {
                Some(first) => (Some(first.size), first.scale),
                None => (before, scale),
            };
            held.fitted = size.map(|size| Fitted {
                size,
                scale,
                hidden,
            });
        }
        self.web.resize(page, size.0, size.1, 1.0);
        self.emulates(page, standing);
    }

    /// Lays a page shown again out as it was before it was hidden: its view, there all along, says its size only as that
    /// changes. One its view has given a size since keeps that.
    pub(super) fn seen(&self, owner: &str, page: PageId) {
        let fitted = (locked(&self.pages).get_mut(owner)).and_then(|held| held.fitted.take());
        let (Some(fitted), Some((_, standing))) = (fitted, self.held(owner)) else {
            return;
        };
        if self.web.size_of(page) != Some(fitted.hidden) {
            return;
        }
        {
            let mut standing = locked(&standing);
            let (viewport, scale) = fitted.scale;
            if standing.viewport == viewport {
                standing.scale = scale;
            }
        }
        let (width, height, dots) = fitted.size;
        self.web.resize(page, width, height, dots);
        self.emulates(page, standing);
    }

    /// Emulates its viewport on a thread of its own: it asks the page's DevTools.
    pub(super) fn emulates(&self, page: PageId, standing: Arc<Mutex<Standing>>) {
        let beside = self.clone();
        std::thread::spawn(move || {
            let _ = beside.emulate(page, &standing);
        });
    }

    /// Whether an owner's page is asleep.
    pub fn is_asleep(&self, owner: &str) -> bool {
        locked(&self.asleep).contains_key(owner)
    }

    /// Closes the pages hidden longest, past the few kept, remembering where each was (pages.ts's `sleep`). Asleep, a
    /// page isn't closed for the person: it opens again where it was, its profile as it was.
    pub(super) fn sleep(&self) {
        let mut pages = locked(&self.pages);
        let mut hidden: Vec<(String, Instant)> = pages
            .iter()
            .filter(|(_, held)| !held.shown && held.calls == 0)
            .map(|(owner, held)| (owner.clone(), held.hidden_since))
            .collect();
        hidden.sort_by_key(|(_, since)| *since);
        let sleeping = hidden.len().saturating_sub(KEPT_HIDDEN);
        for (owner, _) in hidden.into_iter().take(sleeping) {
            if let Some(held) = pages.remove(&owner) {
                let mark = locked(&held.logs).mark();
                let kept = Asleep::of(&locked(&held.standing), mark);
                locked(&self.asleep).insert(owner, kept);
                self.web.close(held.page);
            }
        }
    }

    /// Lays the page out at its viewport's size and draws it at its scale, as pages.ts's `emulate` does: a device's
    /// size, with a mobile browser's touch and user agent for a phone or a tablet, drawn `scale` smaller where the
    /// window's place for it is smaller than the device; or as the view is (`fit`), the emulation cleared.
    pub(crate) fn emulate(
        &self,
        page: PageId,
        standing: &Arc<Mutex<Standing>>,
    ) -> Result<(), String> {
        let (viewport, scale, was_mobile, emulating, pointing) = {
            let standing = locked(standing);
            (
                standing.viewport,
                standing.scale,
                standing.mobile,
                standing.emulating.clone(),
                standing.pointing,
            )
        };
        let device = device_of(viewport);
        let key = device.map(|_| format!("{}:{scale:.4}", viewport.as_str()));
        if key == emulating && (device.is_some() || !was_mobile) {
            return Ok(());
        }
        let devtools = self.web.devtools(page).ok_or("the page closed")?;
        let within = Duration::from_secs(10);
        let version = devtools.call("Browser.getVersion", json!({}), within)?;
        let agent = browser_agent(version["userAgent"].as_str().unwrap_or(""));
        let mobile = device.is_some_and(|device| device.mobile);
        {
            let mut standing = locked(standing);
            standing.emulating = key;
            standing.mobile = mobile;
        }
        let Some(device) = device else {
            devtools.call("Emulation.clearDeviceMetricsOverride", json!({}), within)?;
            devtools.call(
                "Emulation.setTouchEmulationEnabled",
                json!({ "enabled": false }),
                within,
            )?;
            devtools.call(
                "Emulation.setEmitTouchEventsForMouse",
                json!({ "enabled": false }),
                within,
            )?;
            devtools.call(
                "Emulation.setUserAgentOverride",
                json!({ "userAgent": agent }),
                within,
            )?;
            if was_mobile {
                self.web.send(ToHelper::Move {
                    page,
                    to: "reload".into(),
                });
            }
            return Ok(());
        };
        devtools.call(
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width": device.width, "height": device.height, "deviceScaleFactor": 0, "mobile": device.mobile,
                "scale": scale, "screenWidth": device.width, "screenHeight": device.height,
            }),
            within,
        )?;
        devtools.call(
            "Emulation.setTouchEmulationEnabled",
            json!({ "enabled": device.mobile, "maxTouchPoints": if device.mobile { 5 } else { 0 } }),
            within,
        )?;
        devtools.call(
            "Emulation.setEmitTouchEventsForMouse",
            // The person points with a mouse, on a phone's viewport too.
            json!({ "enabled": device.mobile && !pointing, "configuration": "mobile" }),
            within,
        )?;
        let chrome = version["product"]
            .as_str()
            .unwrap_or("")
            .trim_start_matches("Chrome/")
            .to_owned();
        let user_agent = if device.mobile {
            mobile_agent(&chrome, device)
        } else {
            agent
        };
        devtools.call(
            "Emulation.setUserAgentOverride",
            json!({ "userAgent": user_agent }),
            within,
        )?;
        // A site reads the agent as it serves the page: a change between a phone's and a computer's is seen from the
        // next load.
        if device.mobile != was_mobile {
            self.web.send(ToHelper::Move {
                page,
                to: "reload".into(),
            });
        }
        Ok(())
    }
}
