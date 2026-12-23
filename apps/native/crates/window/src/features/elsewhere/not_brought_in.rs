//! What was picked to bring in from other tools and didn't come in, as the project's conversation says it (the
//! renderer's `features/elsewhere/NotBroughtInOf.tsx`): each by name and why. Try again brings in what another try
//! could, said under way at once; the runtime says in a new line what still didn't come in, and twice is once, so a
//! second press brings nothing twice.
//!
//! Drawn with the kit's `NotBroughtIn` (`shared/thread/cards_view`). The offer is what the runtime's line carries (`Offer`
//! of `shared/thread`, its `bring_in` kind), given here as it is read from it.

use std::rc::Rc;

use althar_client::{Workspace, command_id};
use althar_contract::{BringInPayload, NoticeItemContentOfferBringIn, calls};

use crate::model::{Scope, State};

/// Something that didn't come in, by name, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Missed {
    pub name: String,
    pub why: String,
}

/// The runtime's line of what didn't come in.
#[derive(Clone, Debug, PartialEq)]
pub struct BringInOffer {
    pub project_id: String,
    pub missed: Vec<Missed>,
    pub worktrees: Vec<String>,
    pub setups: Vec<String>,
    pub conversations: Vec<String>,
}

impl From<&NoticeItemContentOfferBringIn> for BringInOffer {
    fn from(offer: &NoticeItemContentOfferBringIn) -> BringInOffer {
        BringInOffer {
            project_id: offer.project_id.clone(),
            missed: (offer.missed.iter())
                .map(|one| Missed {
                    name: one.name.clone(),
                    why: one.why.clone(),
                })
                .collect(),
            worktrees: offer.worktrees.clone(),
            setups: offer.setups.clone(),
            conversations: offer.conversations.clone(),
        }
    }
}

/// How trying again stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tried {
    Trying,
    Tried,
}

#[derive(Clone, Default)]
struct Trying {
    tried: Option<Tried>,
    error: Option<String>,
}

pub struct NotBroughtInOf {
    workspace: Rc<Workspace>,
    offer: BringInOffer,
    scope: Scope,
    trying: State<Trying>,
}

impl NotBroughtInOf {
    pub fn new(workspace: Rc<Workspace>, offer: BringInOffer, scope: &Scope) -> NotBroughtInOf {
        NotBroughtInOf {
            workspace,
            offer,
            scope: scope.clone(),
            trying: State::new(Trying::default(), scope),
        }
    }

    pub fn missed(&self) -> &[Missed] {
        &self.offer.missed
    }

    /// Whether another try could bring anything in: Try again is offered then.
    pub fn can_try_again(&self) -> bool {
        self.offer.worktrees.len() + self.offer.setups.len() + self.offer.conversations.len() > 0
    }

    pub fn tried(&self) -> Option<Tried> {
        self.trying.get().tried
    }

    /// Why trying again didn't go through.
    pub fn error(&self) -> Option<String> {
        self.trying.get().error.clone()
    }

    pub fn try_again(&self) {
        self.trying.set(Trying {
            tried: Some(Tried::Trying),
            error: None,
        });
        let send = self
            .workspace
            .calls()
            .call::<calls::BringIn>(BringInPayload {
                command_id: command_id(),
                conversations: self.offer.conversations.clone(),
                project_id: self.offer.project_id.clone(),
                setups: self.offer.setups.clone(),
                steps: Vec::new(),
                worktrees: self.offer.worktrees.clone(),
                ..Default::default()
            });
        let trying = self.trying.clone();
        self.scope.detach(async move {
            trying.set(match send.await {
                Ok(_) => Trying {
                    tried: Some(Tried::Tried),
                    error: None,
                },
                // Not gone through: Try again stands again, with why.
                Err(failed) => Trying {
                    tried: None,
                    error: Some(failed.words()),
                },
            });
        });
    }
}
