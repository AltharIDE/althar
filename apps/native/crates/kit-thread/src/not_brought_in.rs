//! `thread/NotBroughtIn`: what was picked to bring in from other tools and didn't come in, said in the project's
//! conversation, where it stays: each by name and why; Try again where another try could bring it in. Tried, a new
//! line says what still didn't come in, if anything.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    primitives::{LinkButton, Problem, ProblemSize},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};

use crate::part::{IntoEl, lazy};

static STYLES: Module = Module::new("thread/NotBroughtIn/NotBroughtIn.module.css");

/// What didn't come in: its name, and why (empty where all of it is down to one reason, which the error says).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Missed {
    pub name: String,
    pub why: String,
}

/// Trying again: under way, or done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tried {
    Trying,
    Tried,
}

type OnTryAgain = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct NotBroughtIn {
    id: ElementId,
    title: SharedString,
    missed: Vec<Missed>,
    on_try_again: Option<OnTryAgain>,
    tried: Option<Tried>,
    error: Option<SharedString>,
}

impl NotBroughtIn {
    /// `title` says what it is: Not everything picked from other tools came in.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> NotBroughtIn {
        NotBroughtIn {
            id: id.into(),
            title: title.into(),
            missed: Vec::new(),
            on_try_again: None,
            tried: None,
            error: None,
        }
    }

    /// What didn't come in, by name, and why.
    pub fn missed(mut self, missed: Vec<Missed>) -> NotBroughtIn {
        self.missed = missed;
        self
    }

    /// Try again, where another try could bring something in; left out where none could.
    pub fn on_try_again(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> NotBroughtIn {
        self.on_try_again = Some(Rc::new(on));
        self
    }

    pub fn tried(mut self, tried: Option<Tried>) -> NotBroughtIn {
        self.tried = tried;
        self
    }

    /// Why trying again didn't go through, in a line.
    pub fn error(mut self, error: Option<impl Into<SharedString>>) -> NotBroughtIn {
        self.error = error.map(Into::into).filter(|error| !error.is_empty());
        self
    }
}

impl RenderOnce for NotBroughtIn {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for NotBroughtIn {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let t = words().kit.thread.not_brought_in;
        let id = self.id;
        let mut line = el(&STYLES, "line")
            .tag("p")
            .child(el(&STYLES, "title").tag("span").text(self.title));
        if let Some(on) = self.on_try_again {
            line = match self.tried {
                None => {
                    let link: ElementId = (id.clone(), "try-again").into();
                    line.element(lazy(move |_, _| {
                        LinkButton::new(link, t.try_again)
                            .on_click(move |_, window, cx| on(window, cx))
                    }))
                }
                Some(tried) => line.child(El::new().tag("span").text(match tried {
                    Tried::Trying => t.trying,
                    Tried::Tried => t.tried,
                })),
            };
        }
        let mut missed = el(&STYLES, "missed").when(self.tried == Some(Tried::Trying), |missed| {
            missed.attr("data-busy", "")
        });
        missed = missed.child(line);
        if !self.missed.is_empty() {
            let mut list = el(&STYLES, "list")
                .tag("ul")
                .on(div().id((id.clone(), "list")).role(Role::List))
                .observed();
            for (at, one) in self.missed.into_iter().enumerate() {
                let item = El::new()
                    .tag("li")
                    .on(div()
                        .id((id.clone(), format!("item-{at}")))
                        .role(Role::ListItem))
                    .observed();
                list = list.child(if one.why.is_empty() {
                    item.child(el(&STYLES, "name").tag("span").text(one.name))
                } else {
                    item.child(el(&STYLES, "name").tag("span").text(t.named(&one.name)))
                        .text(format!(" {}", one.why))
                });
            }
            missed = missed.child(list);
        }
        if let Some(error) = self.error {
            missed = missed.element(lazy(move |_, _| {
                Problem::new((id, "error"), error).size(ProblemSize::Small)
            }));
        }
        missed
    }
}
