//! `chrome/QuitWork`: quit with work under way (DEV-118). It names what quitting stops, in a few words, and asks.
//! Cancel, first, has focus as it opens. Where Althar has the edge or a tray to stay in reach by, it also offers to
//! keep working in the background: the windows close and the work carries on. An update that is waiting says quitting
//! installs it now. Nothing happens until a button is pressed; with nothing at work Quit doesn't ask, so this has no
//! state for it.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    primitives::{Button, ButtonVariant, Dialog},
};
use althar_words::{types::QuitWorkText, words};
use gpui_kit::{App, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Window, div};
use serde::Deserialize;

use crate::sheet::Then;

static STYLES: Module = Module::new("chrome/QuitWork/QuitWork.module.css");

/// What quitting would stop, counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuitWorkCounts {
    /// Leads in a turn.
    pub leads: u32,
    /// Reviewers in a turn.
    pub reviews: u32,
    /// Project runs still going.
    pub runs: u32,
    /// What agents left running in the background, such as a dev server.
    pub left: u32,
    /// Terminals running something in front of their shell.
    pub terminals: u32,
}

/// What a story's JSON gives it, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuitWorkProps {
    pub work: QuitWorkCounts,
    /// Keeping the work going with the windows closed is on offer: Althar stays at the edge or in the tray.
    pub background: bool,
    /// The version of an update that is waiting to install.
    pub update: Option<SharedString>,
}

/// A part's words, given its count.
type Counted = fn(&QuitWorkText, f64) -> String;

/// The parts of what stops, in the order a person thinks of them, those there are none of left out.
pub fn stopping_parts(work: &QuitWorkCounts, t: &QuitWorkText) -> Vec<String> {
    let parts: [(u32, Counted); 5] = [
        (work.leads, QuitWorkText::leads),
        (work.reviews, QuitWorkText::reviews),
        (work.runs, QuitWorkText::runs),
        (work.left, QuitWorkText::left),
        (work.terminals, QuitWorkText::terminals),
    ];
    parts
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, say)| say(t, count.into()))
        .collect()
}

/// What the dialog says under its title: what stops, or that some may.
pub fn description(work: &QuitWorkCounts) -> String {
    let t = &words().kit.chrome.quit_work;
    let parts = stopping_parts(work, t);
    match parts.is_empty() {
        true => t.may_stop.to_owned(),
        false => t.stops(&parts.iter().map(String::as_str).collect::<Vec<_>>()),
    }
}

/// `QuitWork::new("quit", props).on_quit(…).on_background(…).on_cancel(…)`.
#[derive(IntoElement)]
pub struct QuitWork {
    id: ElementId,
    props: QuitWorkProps,
    on_quit: Option<Then>,
    on_background: Option<Then>,
    on_cancel: Option<Then>,
}

impl QuitWork {
    pub fn new(id: impl Into<ElementId>, props: QuitWorkProps) -> QuitWork {
        QuitWork {
            id: id.into(),
            props,
            on_quit: None,
            on_background: None,
            on_cancel: None,
        }
    }

    pub fn on_quit(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> QuitWork {
        self.on_quit = Some(Rc::new(on));
        self
    }

    pub fn on_background(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> QuitWork {
        self.on_background = Some(Rc::new(on));
        self
    }

    /// Cancel, Escape or a click outside.
    pub fn on_cancel(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> QuitWork {
        self.on_cancel = Some(Rc::new(on));
        self
    }
}

fn press(on: &Option<Then>) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
    let on = on.clone();
    move |_, window, cx| {
        if let Some(on) = &on {
            on(window, cx);
        }
    }
}

impl RenderOnce for QuitWork {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.quit_work;
        let id = self.id;
        let props = self.props;
        let cancel = self.on_cancel.clone();
        let mut actions = vec![
            Button::new((id.clone(), "cancel"), t.cancel)
                .variant(ButtonVariant::Quiet)
                .on_click(press(&self.on_cancel))
                .into_any_element(),
        ];
        if props.background {
            actions.push(
                Button::new((id.clone(), "background"), t.background)
                    .on_click(press(&self.on_background))
                    .into_any_element(),
            );
        }
        actions.push(
            Button::new((id.clone(), "quit"), t.quit)
                .variant(ButtonVariant::Danger)
                .on_click(press(&self.on_quit))
                .into_any_element(),
        );
        Dialog::new(id.clone(), t.title, move |window, cx| {
            if let Some(cancel) = &cancel {
                cancel(window, cx);
            }
        })
        .description(description(&props.work))
        .width(if props.background { 520. } else { 440. })
        .actions(actions)
        // `{update !== undefined && <p>}` is `false` without one, which isn't null: the dialog's body is there, empty.
        .child(match props.update {
            // `<p className={s.update}>`
            Some(update) => el(&STYLES, "update")
                .tag("p")
                .text(t.update(&update))
                .into_any_element(),
            None => div().into_any_element(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::Role;

    use super::*;
    use crate::offline::harness;

    fn asked(work: QuitWorkCounts, background: bool) -> QuitWorkProps {
        QuitWorkProps {
            work,
            background,
            update: None,
        }
    }

    /// It names what quitting stops, in the order a person thinks of them.
    #[test]
    fn names_what_quitting_stops_in_the_order_a_person_thinks_of_them() {
        let t = &words().kit.chrome.quit_work;
        let work = QuitWorkCounts {
            terminals: 1,
            leads: 2,
            ..QuitWorkCounts::default()
        };
        let parts = [t.leads(2.), t.terminals(1.)];
        assert_eq!(stopping_parts(&work, t), parts);
        assert_eq!(
            description(&work).to_string(),
            t.stops(&[&parts[0], &parts[1]])
        );
    }

    /// Where nothing could be counted, it says it may stop work.
    #[test]
    fn says_it_may_stop_work_where_nothing_could_be_counted() {
        let t = &words().kit.chrome.quit_work;
        assert_eq!(
            description(&QuitWorkCounts::default()).to_string(),
            t.may_stop
        );
    }

    /// Going on in the background is offered only where it can, Cancel first, and each answer is heard.
    #[test]
    fn offers_to_keep_working_only_where_althar_stays_in_reach_with_cancel_first() {
        let t = &words().kit.chrome.quit_work;
        for (background, answers) in [
            (false, vec![t.cancel, t.quit]),
            (true, vec![t.cancel, t.background, t.quit]),
        ] {
            let heard = Rc::<RefCell<Vec<&str>>>::default();
            let hears = heard.clone();
            let mut app = harness::app();
            let cx = harness::open(&mut app, move |_, _| {
                let says = |what: &'static str| {
                    let heard = hears.clone();
                    move |_: &mut Window, _: &mut App| heard.borrow_mut().push(what)
                };
                QuitWork::new("quit", asked(QuitWorkCounts::default(), background))
                    .on_cancel(says("cancel"))
                    .on_background(says("background"))
                    .on_quit(says("quit"))
                    .into_any_element()
            });
            let named: Vec<String> = harness::nodes(cx)
                .iter()
                .filter(|node| node.node.role() == Role::Button)
                .filter_map(|node| node.node.label().map(str::to_string))
                .filter(|name| answers.contains(&name.as_str()))
                .collect();
            assert_eq!(named, answers);
            let quit = harness::node(cx, Role::Button, t.quit);
            harness::click(harness::middle(&quit), cx);
            assert_eq!(*heard.borrow(), ["quit"]);
        }
    }
}
