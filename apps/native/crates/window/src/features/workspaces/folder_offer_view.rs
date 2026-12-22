//! A folder in a WSL distro, offered on New project as a project there, drawn (the renderer's `WslFolderOffer.tsx`): where
//! the folder is, its distro's setup step by step once it runs, and what to do with it instead.

use std::rc::Rc;

use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{Icon, IconName};
use althar_kit::primitives::{Button, ButtonSize, ButtonVariant, LinkButton, Problem, ProblemSize};
use althar_kit_setup::project_setup::{SetupLineTone, SetupSource, SetupZone};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, IntoElement as _, Window};

use super::connect_view::{OpensPage, term};
use super::folder_offer::FolderOffer;
use super::steps_view::Steps;
use crate::shared::words::device;

static STYLES: Module = Module::new("renderer/features/workspaces/WslFolderOffer.module.css");

type Press = Rc<dyn Fn(&mut Window, &mut App)>;

/// The offer, in the folders' place. `another` asks for another folder; `keep` keeps this one on this PC.
pub fn folder_offer(offer: &Rc<FolderOffer>, opens: OpensPage, another: Press, keep: Press) -> El {
    let t = &words().app.connections.wsl;
    let shown = offer.shown();
    let (name, folder, going) = (&shown.name, &offer.folder, shown.setup.is_some());
    let said = El::new().tag("span").text(t.folder.in_distro(name));
    let mut source = SetupSource::new(
        "wsl-folder",
        Icon::new(IconName::Folder).size(18.),
        folder.name.clone(),
        folder.place.clone(),
    )
    .line(SetupLineTone::Fine, IconName::Terminal, said);
    if !shown.busy {
        let another = another.clone();
        source = source.on_change(move |window, cx| another(window, cx));
    }
    let line = |said: String| el(&STYLES, "offerLine").tag("p").text(said);
    let mut body = el(&STYLES, "offer").element(source);
    body = match &shown.setup {
        Some(setup) => body.child(Steps::new(opens).draw(setup)),
        None => body.child(
            el(&STYLES, "offerHead")
                .child(
                    el(&STYLES, "offerTitle")
                        .tag("p")
                        .text(t.folder.title(name)),
                )
                .child(line(match &shown.elsewhere {
                    Some(target) => t.folder.elsewhere(target),
                    None => t.folder.line(name, shown.saved, &folder.place),
                })),
        ),
    };
    if shown.version_one {
        // WSL's command that moves a distro to WSL 2, which a workspace needs: typed, not words.
        let command = format!("wsl --set-version {name} 2");
        body = body
            .child(line(t.form.version_one(name)))
            .child(term(">", command));
    }
    if let Some(problem) = shown.problem {
        body = body.element(Problem::new("offer-problem", problem).size(ProblemSize::Small));
    }
    if shown.elsewhere.is_none() {
        let acts = offer.clone();
        let button = shown.act.map(|act| {
            Button::new("offer-act", act.label)
                .variant(ButtonVariant::Signal)
                .size(ButtonSize::Small)
                .busy(act.busy)
                .disabled(act.disabled)
                .on_click(move |_, _, _| acts.act())
        });
        let row = el(&STYLES, "offerActions")
            .when_some(button, El::element)
            .when(!shown.busy, |row| {
                row.element(
                    Button::new("offer-another", t.folder.another)
                        .variant(ButtonVariant::Quiet)
                        .size(ButtonSize::Small)
                        .on_click(move |_, window, cx| another(window, cx)),
                )
            });
        body = body.child(row);
    }
    if !shown.busy && !going {
        body = body.child(
            el(&STYLES, "offerHere").tag("p").element(
                LinkButton::new("offer-here", t.folder.here(device().this))
                    .on_click(move |_, window, cx| keep(window, cx)),
            ),
        );
    }
    El::new().element(SetupZone::new().child(body.into_any_element()))
}
