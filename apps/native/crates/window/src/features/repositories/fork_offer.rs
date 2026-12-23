//! The offer, once, to push a fork's tasks' branches to the repository it was forked from, as Althar reads its
//! repositories and its host says the person can (ADR-085; the renderer's `ForkOffer.tsx`): in the project's room, over
//! its composer, and answered in place. Its settings say it as a note of their own (`project_settings/code_view.rs`).
//! What it reads and how it is answered is the repositories' model ([`RepositoriesModel::offering`]).

use althar_kit_setup::upstream_offer::UpstreamOffer;
use gpui_kit::{App, ClickEvent, Window, prelude::FluentBuilder as _};

use super::model::{Answer, RepositoriesModel};

/// The offer, where a repository of the project has it open.
pub fn fork_offer(model: &RepositoriesModel) -> Option<UpstreamOffer> {
    let one = model.offering()?;
    let upstream = one.fork?.upstream;
    let answer = |answer: Answer| {
        let (model, id) = (model.clone(), one.id.clone());
        move |_: &ClickEvent, _: &mut Window, _: &mut App| model.answer(&id, answer)
    };
    Some(
        UpstreamOffer::new("fork-offer", upstream)
            .on_accept(answer(Answer::Upstream))
            .on_not_now(answer(Answer::NotNow))
            .when_some(model.offer_failed(), |offer, error| offer.error(error)),
    )
}
