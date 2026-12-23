//! The run a page beside its conversation shows, in the pane's line (`PageView.tsx`): stopped, with Run again; asked for
//! again, and on its way; or not started, with asking its lead. The page goes on to the new run once it answers.

use std::collections::HashMap;
use std::rc::Rc;

use althar_kit::foundations::IconName;
use althar_web::beside::{Line, PageState};
use althar_web_view::{Act, AskLead, Over, PagePane};
use althar_window::features::browser::again::{GoesOn, PageAgain, RunLine, Shows};
use althar_window::features::browser::opener::PageRun;
use althar_words::words;
use gpui_kit::{App, Context, Global, SharedString};

use crate::conversation::{Conversation, Weak};

/// A page's run, as its pane and what opens the page share it.
#[derive(Clone)]
pub struct PageRuns {
    pub again: Rc<PageAgain>,
    conversation: Weak,
}

/// Each page's run, by whose page it is.
#[derive(Default)]
struct All(HashMap<String, PageRuns>);

impl Global for All {}

fn shows(state: Option<&PageState>) -> Shows<'_> {
    Shows {
        address: state.map_or("", |state| &state.address),
        failed: state.and_then(|state| match &state.line {
            Some(Line::Failed { host }) => Some(host.as_str()),
            _ => None,
        }),
        tunnelled: state.is_some_and(|state| state.preview_files.is_some()),
    }
}

impl PageRuns {
    /// A new pane's, for `owner`'s page beside `conversation`.
    pub fn made(conversation: &Conversation, owner: &str, cx: &mut App) -> PageRuns {
        let runs = PageRuns {
            again: Rc::default(),
            conversation: conversation.downgrade(),
        };
        let all = cx.default_global::<All>();
        all.0.insert(owner.to_owned(), runs.clone());
        runs
    }

    /// Those of the page `owner` has beside its conversation.
    pub fn of(owner: &str, cx: &App) -> Option<PageRuns> {
        cx.try_global::<All>()?.0.get(owner).cloned()
    }

    /// Runs `run` again where it ran, the page showing it starting at once.
    pub fn runs_again(&self, run: PageRun, at: &str, cx: &mut App) {
        let Some(shown) = self.conversation.upgrade() else {
            return;
        };
        shown.with_runs(cx, |runs| {
            let launches = runs.map_or(&[][..], |runs| runs.launches);
            self.again.asks(run.clone(), at, launches);
        });
        let going = shown.runs_again(&run.opened, cx);
        let (again, conversation) = (self.again.clone(), self.conversation.clone());
        cx.spawn(async move |cx| {
            if !going.await {
                again.refused(&run.opened.id);
                cx.update(|cx| {
                    if let Some(pane) = conversation.upgrade().and_then(|shown| shown.pane(cx)) {
                        pane.update(cx, |_, cx| cx.notify());
                    }
                });
            }
        })
        .detach();
    }

    fn asks_lead(&self, host: &str, cx: &mut App) {
        if let Some(shown) = self.conversation.upgrade() {
            shown.asks_lead(&words().app.projects.page_view.ask_words(host), cx);
        }
        self.again.lets_be();
    }

    /// The line over what the page says, as its run stands now.
    fn over(&self, state: Option<&PageState>, cx: &App) -> Option<Over> {
        let said = &words().app.projects.page_view;
        let shown = self.conversation.upgrade()?;
        let stands = shown.with_runs(cx, |runs| self.again.line(shows(state), runs?))?;
        let action = |label: &'static str, does: Act| (SharedString::from(label), does);
        let me = self.clone();
        Some(match stands {
            RunLine::Starting => Over {
                icon: IconName::Reload,
                words: said.run_starting.into(),
                actions: Vec::new(),
                on_dismiss: None,
            },
            RunLine::Stopped { run, at } => {
                let address = state.map(|state| state.address.clone()).unwrap_or_default();
                Over {
                    icon: IconName::Stop,
                    words: said.run_stopped(at.as_deref()).into(),
                    actions: vec![action(
                        said.run_again,
                        Rc::new(move |_, cx| me.runs_again(run.clone(), &address, cx)),
                    )],
                    on_dismiss: None,
                }
            }
            RunLine::NotStarted { at, .. } => {
                let (host, lets_be) = (at.unwrap_or_default(), self.again.clone());
                let conversation = self.conversation.clone();
                Over {
                    icon: IconName::Stop,
                    words: said.run_not_started.into(),
                    actions: (shown.has_lead())
                        .then(|| {
                            let asks: Act = Rc::new(move |_, cx| me.asks_lead(&host, cx));
                            action(said.ask_lead, asks)
                        })
                        .into_iter()
                        .collect(),
                    on_dismiss: Some(Rc::new(move |_, cx| {
                        lets_be.lets_be();
                        if let Some(pane) = conversation.upgrade().and_then(|shown| shown.pane(cx))
                        {
                            pane.update(cx, |_, cx| cx.notify());
                        }
                    })),
                }
            }
        })
    }

    /// Whether the lead may have served the page: none of the conversation's runs answered there.
    fn is_no_runs(&self, state: &PageState, cx: &App) -> bool {
        self.conversation.upgrade().is_some_and(|shown| {
            shown.has_lead()
                && shown.with_runs(cx, |runs| {
                    runs.is_some_and(|runs| self.again.run(shows(Some(state)), runs).is_none())
                })
        })
    }

    /// The pane, saying how its run stands, and going on to the run started again as the conversation hears of it.
    pub fn on(&self, pane: PagePane, cx: &mut Context<PagePane>) -> PagePane {
        let (over, offers, asks, hears) = (self.clone(), self.clone(), self.clone(), self.clone());
        let again = self.again.clone();
        let hear = move |pane: &mut PagePane, cx: &mut Context<PagePane>| {
            let Some(shown) = hears.conversation.upgrade() else {
                return;
            };
            let goes = shown.with_runs(cx, |runs| hears.again.moves(runs?.launches));
            if let Some(GoesOn::To { address, run }) = goes {
                hears.again.opened(Some(&run));
                pane.goes(&address, cx);
            }
            cx.notify();
        };
        match self.conversation.upgrade() {
            Some(Conversation::Task(thread)) => {
                cx.observe(&thread, move |pane, _, cx| hear(pane, cx))
                    .detach();
            }
            Some(Conversation::Project(project)) => {
                if let Some(talk) = project.read(cx).talk().cloned() {
                    cx.observe(&talk, move |pane, _, cx| hear(pane, cx))
                        .detach();
                }
            }
            None => {}
        }
        pane.overs(Rc::new(move |state, cx| over.over(state, cx)))
            .says_address(Rc::new(move |state| again.at_worker(shows(Some(state)))))
            .on_ask_lead(AskLead {
                offers: Rc::new(move |state, cx| offers.is_no_runs(state, cx)),
                asks: Rc::new(move |host, _, cx| asks.asks_lead(host, cx)),
            })
    }
}
