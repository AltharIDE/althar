//! A push the lead asked the person for, in the task's thread (the renderer's `shared/cards/PushRequestOf.tsx`): what
//! would go up, and Push, which pushes up to the head it shows and nothing newer, as pushing from the task's outputs does.
//! Where the branch changed since, the runtime shows what is on it now, and Push pushes that; or why that can't go up, with
//! no Push. Its pull request opens on its host.

use std::rc::Rc;

use althar_contract::PushRequestItemContent;

/// What the card's buttons go to.
pub trait PushRequestActions {
    fn on_push(&self, head: &str, url: &str);
    /// Opens its pull request, on its host.
    fn on_open(&self, url: &str);
}

/// A push asked for, and what its buttons do.
pub struct PushRequestOf {
    request: PushRequestItemContent,
    actions: Rc<dyn PushRequestActions>,
}

impl PushRequestOf {
    pub fn new(
        request: PushRequestItemContent,
        actions: Rc<dyn PushRequestActions>,
    ) -> PushRequestOf {
        PushRequestOf { request, actions }
    }

    pub fn request(&self) -> &PushRequestItemContent {
        &self.request
    }

    /// Pushes up to the head it shows and nothing newer.
    pub fn push(&self) {
        self.actions.on_push(&self.request.head, &self.request.url);
    }

    pub fn open(&self) {
        self.actions.on_open(&self.request.url);
    }
}
