//! What the person does with an owner's page from its bar, and what the bar says of it.

use crate::{
    addresses::{FrameKind, Refusal, outside_of, refusal_of, sign_in_of, typed_address},
    cookies::owner_of_str,
    devices::Viewport,
    protocol::ToHelper,
};

use super::{BLANK, Beside, Line, PageState, locked};

/// Where the person sends a page from its bar (page.ts's `PageMove`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageMove {
    Back,
    Forward,
    Reload,
    Stop,
}

impl Beside {
    /// How an owner's page stands, as its bar shows it; `None` where none is open.
    pub fn state(&self, owner: &str) -> Option<PageState> {
        let pages = locked(&self.pages);
        let Some(held) = pages.get(owner) else {
            let asleep = locked(&self.asleep);
            let kept = asleep.get(owner)?;
            return Some(PageState {
                address: if kept.url == BLANK {
                    String::new()
                } else {
                    kept.url.clone()
                },
                title: kept.title.clone(),
                loading: false,
                back: false,
                forward: false,
                viewport: kept.viewport,
                // Asleep, it says nothing: it opens again as it is gone to.
                line: kept.stopped.then_some(Line::Gone),
                working: false,
                pointing: false,
                preview_files: None,
            });
        };
        let standing = locked(&held.standing);
        Some(PageState {
            address: if standing.url == BLANK {
                String::new()
            } else {
                standing.url.clone()
            },
            title: standing.title.clone(),
            loading: standing.loading,
            back: standing.back,
            forward: standing.forward,
            viewport: standing.viewport,
            line: standing.line.clone(),
            working: held.working,
            pointing: standing.pointing,
            preview_files: (self.tunnels.get())
                .and_then(|tunnels| tunnels.run_of(&standing.url))
                .map(|_| standing.preview_files),
        })
    }

    /// Opens what the person typed, or a link they pressed, beside an owner's conversation (pages.ts's `open`): the
    /// owner's page goes there, opened first where it has none, or its line says why not. `false` for no owner.
    pub fn person_open(&self, owner: &str, address: &str) -> Result<bool, String> {
        let Some(named) = owner_of_str(owner) else {
            return Ok(false);
        };
        let Some(address) = self.through(owner, address) else {
            // A run whose tunnel can't be made didn't answer.
            if self.held(owner).is_none() {
                self.open(&named, BLANK)?;
            }
            let host = "localhost".to_owned();
            self.say(owner, Some(Line::Failed { host }));
            return Ok(true);
        };
        let typed = typed_address(&address);
        let verdict = typed
            .as_deref()
            .map(|typed| (refusal_of(typed, FrameKind::Top), sign_in_of(typed)));
        let goes = match (&typed, verdict) {
            (Some(typed), Some((None, None))) => Some(typed.clone()),
            _ => None,
        };
        let there = self.held(owner);
        let opened_already = there.is_some();
        let held = match there {
            Some(held) => held,
            None => self.open(&named, goes.as_deref().unwrap_or(BLANK))?,
        };
        match (typed, verdict) {
            (None, _) | (_, None) => self.say(owner, Some(Line::Refused(Refusal::Address))),
            (_, Some((Some(refusal), _))) => self.say(owner, Some(Line::Refused(refusal))),
            (Some(typed), Some((None, Some(service)))) => {
                self.goes_outside(&typed);
                self.say(owner, Some(Line::SignIn(service)));
            }
            (Some(typed), Some((None, None))) => {
                locked(&held.1).line = None;
                // Where it is already, it loads again: what didn't answer may have started since.
                if opened_already {
                    self.go(owner, held.0, &typed);
                }
                self.changed(owner);
            }
        }
        Ok(true)
    }

    /// [`Beside::person_open`] for an address asked for as the owner's page had been closed `closes` times
    /// ([`Beside::closes`]), its engine fetched since: not opened where it was closed meanwhile, as no one would see it
    /// and it would keep the helper running.
    pub fn person_open_after(
        &self,
        owner: &str,
        address: &str,
        closes: u64,
    ) -> Result<bool, String> {
        if self.closes(owner) != closes {
            return Ok(false);
        }
        self.person_open(owner, address)
    }

    /// Sends an owner's page back, forward, to load again or to stop loading (pages.ts's `going`).
    pub fn person_move(&self, owner: &str, to: PageMove) {
        let Some((page, standing)) = self.held(owner) else {
            // What drew it stopped: loaded again, it opens where it was.
            let stopped = locked(&self.asleep)
                .get(owner)
                .is_some_and(|asleep| asleep.stopped);
            if stopped && to == PageMove::Reload {
                self.shown(owner, true);
                self.tell(owner, self.page_of(owner));
            }
            return;
        };
        let to = match to {
            PageMove::Back => "back",
            PageMove::Forward => "forward",
            PageMove::Reload => "reload",
            PageMove::Stop => "stop",
        };
        self.web.send(ToHelper::Move {
            page,
            to: to.into(),
        });
        let cleared = {
            let mut standing = locked(&standing);
            let clears = matches!(
                standing.line,
                Some(Line::Failed { .. } | Line::Preview | Line::Gone)
            );
            if clears {
                standing.line = None;
            }
            clears
        };
        if cleared {
            self.changed(owner);
        }
    }

    /// Lays an owner's page out at a viewport's size (pages.ts's `viewport`), drawn `scale` smaller where its place in
    /// the window is smaller than the device. Blocking: it asks the page's DevTools.
    pub fn set_viewport(&self, owner: &str, viewport: Viewport, scale: f64) {
        let Some((page, standing)) = self.held(owner) else {
            return;
        };
        {
            let mut standing = locked(&standing);
            standing.viewport = viewport;
            standing.scale = scale;
        }
        self.changed(owner);
        let _ = self.emulate(page, &standing);
    }

    /// Takes the line under an owner's page's bar away.
    pub fn dismiss(&self, owner: &str) {
        self.say(owner, None);
    }

    /// The address the person's browser opens for an owner's page: the page's own, or, with a refused download, the
    /// download's, which is then done with (pages.ts's `outside`).
    pub fn outside(&self, owner: &str, download: bool) -> Option<String> {
        let (_, standing) = self.held(owner)?;
        let address = {
            let mut standing = locked(&standing);
            if download {
                standing.line = None;
                standing.download.take()
            } else {
                Some(standing.url.clone())
            }
        };
        if download {
            self.changed(owner);
        }
        address.and_then(|address| outside_of(&address))
    }
}
