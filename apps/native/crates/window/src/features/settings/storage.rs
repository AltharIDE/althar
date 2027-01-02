//! Where Althar keeps its data, and how big each place is (`features/settings/computer/useStorage.ts`, About › Storage). The
//! paths come at once; each size comes as the runtime finishes measuring it, and Measure again asks for all anew. A
//! measure that fails is a size that couldn't be measured, not an error on the page; a Show that fails says why at its
//! row.

use std::collections::HashMap;
use std::rc::Rc;

use althar_client::Workspace;
use althar_contract::{GetStorageSizePayload, StorageSize, calls};
use serde_json::json;

use crate::host::{Hosted, StoragePlace};
use crate::model::{Scope, State};

/// How big a place is, as far as it is known; none while it is measured.
pub type Figure = Option<Result<StorageSize, ()>>;

#[derive(Default)]
struct Inner {
    figures: HashMap<StoragePlace, Figure>,
    problems: HashMap<StoragePlace, String>,
    /// Each round of measuring, so an answer to an earlier one doesn't overwrite a newer.
    round: u64,
}

pub struct StorageModel {
    workspace: Rc<Workspace>,
    host: Hosted,
    inner: State<Inner>,
}

impl StorageModel {
    pub fn new(workspace: Rc<Workspace>, host: Hosted, scope: &Scope) -> StorageModel {
        let model = StorageModel {
            workspace,
            host,
            inner: State::new(Inner::default(), scope),
        };
        model.measure(false);
        model
    }

    /// Each place, its path, how big it is and why it couldn't be opened.
    pub fn places(&self) -> Vec<(StoragePlace, String, Figure, Option<String>)> {
        let paths: HashMap<_, _> = self.host.storage_places().into_iter().collect();
        let inner = self.inner.get();
        StoragePlace::ALL
            .into_iter()
            .map(|place| {
                (
                    place,
                    paths.get(&place).cloned().unwrap_or_default(),
                    inner.figures.get(&place).cloned().flatten(),
                    inner.problems.get(&place).cloned(),
                )
            })
            .collect()
    }

    fn measure(&self, refresh: bool) {
        let round = self.inner.update(|inner| {
            inner.round += 1;
            inner.figures.clear();
            inner.round
        });
        for place in StoragePlace::ALL {
            let Ok(payload) = serde_json::from_value::<GetStorageSizePayload>(
                json!({ "place": place.as_str(), "refresh": refresh }),
            ) else {
                continue;
            };
            let sizing = self
                .workspace
                .calls()
                .call::<calls::GetStorageSize>(payload);
            let inner = self.inner.clone();
            self.inner.scope().detach(async move {
                let size = sizing.await.map_err(|_| ());
                inner.update_if(|inner| {
                    let mine = inner.round == round;
                    if mine {
                        inner.figures.insert(place, Some(size));
                    }
                    mine
                });
            });
        }
    }

    pub fn measure_again(&self) {
        self.measure(true);
    }

    /// Shows a place in the system's file manager.
    pub fn show(&self, place: StoragePlace) {
        let shown = self.host.show_storage(place);
        let inner = self.inner.clone();
        self.inner.scope().detach(async move {
            let shown = shown.await;
            inner.update(|inner| match shown {
                Ok(()) => inner.problems.remove(&place),
                Err(why) => inner.problems.insert(place, why),
            });
        });
    }
}
