//! A project's repository, only on this computer, put on a code host where the person asked for it (the renderer's
//! `PutOnHost`): a new repository there, drawn from its model.

use std::rc::Rc;

use althar_kit::css::{El, Module, el};
use althar_kit::foundations::BrandMark;
use althar_kit::primitives::{Button, ButtonVariant, HeadingLevel, Problem, ProblemSize};
use althar_kit_setup::project_setup::{NewRepositoryFields, RepositoryOwner, RepositoryVisibility};
use althar_kit_setup::{ConnectActions, ConnectAlign, ConnectCard, ConnectCardAlign};
use althar_words::words;
use gpui_kit::{ElementId, IntoElement as _, SharedString};

use super::put_on_host::{ErrorAt, PutOnHost};
use crate::views::brands::service_mark;

static STYLES: Module = Module::new("renderer/shared/cards/PutOnHost.module.css");

/// The form, for a repository put on the connection its model has.
pub fn put_on_host(id: impl Into<ElementId>, model: &Rc<PutOnHost>) -> El {
    let id = id.into();
    let sub = |name: &'static str| -> ElementId { (id.clone(), name).into() };
    let t = &words().app.conversation.put_on_host;
    let owner = model.owner();
    let error = model.error();
    let said_at = |at: ErrorAt| {
        error
            .as_ref()
            .filter(|error| error.at == at)
            .map(|error| SharedString::from(error.said.clone()))
    };
    let (owning, naming, hiding) = (model.clone(), model.clone(), model.clone());
    let (leaving, creating) = (model.clone(), model.clone());
    let mark = service_mark(model.brand());
    let fields = NewRepositoryFields::new(
        sub("fields"),
        model.owners().map(|owners| {
            owners
                .into_iter()
                .map(|one| RepositoryOwner {
                    id: one.id.into(),
                    name: one.name.into(),
                })
                .collect()
        }),
        owner.map(|owner| owner.id.into()),
        model.name(),
        if model.private() {
            RepositoryVisibility::Private
        } else {
            RepositoryVisibility::Public
        },
    )
    .error(said_at(ErrorAt::Name))
    .on_owner(move |id, _, _| owning.choose_owner(id))
    .on_name(move |name, _, _| naming.set_name(name))
    .on_visibility(move |to, _, _| hiding.set_private(to == RepositoryVisibility::Private));
    let actions = ConnectActions::new(sub("actions"))
        .align(ConnectAlign::Start)
        .child(
            Button::new(sub("back"), t.back)
                .variant(ButtonVariant::Quiet)
                .disabled(model.busy())
                .on_click(move |_, _, _| leaving.back()),
        )
        .child(
            Button::new(sub("create"), t.create)
                .variant(ButtonVariant::Signal)
                .busy(model.busy())
                .disabled(!model.can_create() && !model.busy())
                .on_click(move |_, _, _| creating.create()),
        );
    let note = el(&STYLES, "note")
        .tag("p")
        .element(BrandMark::new(mark).size(12.))
        .text(model.note());
    let mut parts = vec![fields.into_any_element(), note.into_any_element()];
    if let Some(said) = said_at(ErrorAt::Card) {
        parts.push(
            Problem::new(sub("error"), said)
                .size(ProblemSize::Small)
                .into_any_element(),
        );
    }
    parts.push(actions.into_any_element());
    el(&STYLES, "card").element(
        ConnectCard::new(sub("card"), model.title())
            .brand(mark)
            .align(ConnectCardAlign::Start)
            .heading_level(HeadingLevel::H4)
            .children(parts),
    )
}
