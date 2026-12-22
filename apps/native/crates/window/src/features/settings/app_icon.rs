//! The app's icon, as Settings shows and changes it (`useAppIcon.ts`). A new choice shows at once; one the app can't
//! keep, still the latest, goes back to the last kept, and the view says so. Where there is no Dock there is none to
//! choose.

use std::rc::Rc;

use crate::host::{AppIconChoice, Hosted};
use crate::model::{Scope, State};

struct Inner {
    icon: String,
    /// The newest choice that was kept, and which it was.
    kept: (String, u64),
    made: u64,
    failed: bool,
}

pub struct AppIconModel {
    host: Hosted,
    state: State<Inner>,
}

impl AppIconModel {
    /// None where there is no Dock to show it in.
    pub fn new(host: Hosted, scope: &Scope) -> Option<Rc<AppIconModel>> {
        let icon = host.app_icon()?;
        let kept = (icon.clone(), 0);
        let inner = Inner {
            icon,
            kept,
            made: 0,
            failed: false,
        };
        Some(Rc::new(AppIconModel {
            host,
            state: State::new(inner, scope),
        }))
    }

    /// The icons offered now, a season's only until it ends, and the one chosen: the first, Cobalt, once a season's
    /// chosen is over.
    pub fn now(&self) -> (Vec<AppIconChoice>, Option<AppIconChoice>) {
        let offered = self.host.app_icons();
        let icon = self.state.read(|state| state.icon.clone());
        let chosen = (offered.iter())
            .find(|one| one.id == icon)
            .or_else(|| offered.first())
            .cloned();
        (offered, chosen)
    }

    pub fn failed(&self) -> bool {
        self.state.read(|state| state.failed)
    }

    pub fn choose(&self, icon: &str) {
        let made = self.state.update(|state| {
            state.made += 1;
            state.icon = icon.to_owned();
            state.failed = false;
            state.made
        });
        let (keeping, state, icon) = (
            self.host.set_app_icon(icon),
            self.state.clone(),
            icon.to_owned(),
        );
        self.state.scope().detach(async move {
            let kept = keeping.await;
            state.update(|state| {
                if kept {
                    if made > state.kept.1 {
                        state.kept = (icon, made);
                    }
                } else if state.made == made {
                    state.icon = state.kept.0.clone();
                    state.failed = true;
                }
            });
        });
    }
}
