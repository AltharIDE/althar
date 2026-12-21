//! `setup/Runtimes`: the agents on this machine that Althar can run, and where each stands.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    foundations::{Brand, BrandMark, Icon, IconName, RuntimeState, device::device},
    primitives::{
        ActionButton, Button, ButtonVariant, Flush, Problem, ProblemSize, Spinner, SpinnerSize,
    },
};
use althar_words::{types::Pinned, words};
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::said::Said;

static STYLES: Module = Module::new("setup/Runtimes/Runtimes.module.css");

/// A download of one version from its maker's own address, rather than a latest release on GitHub: who from, and which.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PinnedDownload {
    pub from: SharedString,
    pub version: SharedString,
}

/// A runtime on this machine, and where it stands. What a row can say depends on its state, so a state reads only the
/// fields it needs (the web's union is one record here, read by `state`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeEntry {
    pub id: SharedString,
    pub name: SharedString,
    /// Its mark. Without one, a plug.
    #[serde(default)]
    pub brand: Option<Brand>,
    #[serde(default)]
    pub version: Option<SharedString>,
    /// False where it has no instructions of its own to open (`on_help`).
    #[serde(default)]
    pub guide: Option<bool>,
    pub state: RuntimeState,
    /// Ready: who it is signed in as, and on what.
    #[serde(default)]
    pub account: Option<SharedString>,
    /// Signed out: tasks held until it can run again.
    #[serde(default)]
    pub waiting: Option<f64>,
    /// Out of usage: when its allowance comes back.
    #[serde(default)]
    pub resets: Option<SharedString>,
    /// Out of usage: where its work goes until then.
    #[serde(default)]
    pub moves_to: Option<SharedString>,
    /// Missing, or installing: about how big the download is.
    #[serde(default)]
    pub download: Option<SharedString>,
    /// Missing: the one version it fetches, from its maker.
    #[serde(default)]
    pub pinned: Option<PinnedDownload>,
    /// Missing: why the last download didn't finish.
    #[serde(default)]
    pub failed: Option<SharedString>,
    /// Missing: its maker publishes no build for this device.
    #[serde(default)]
    pub no_build: Option<bool>,
    /// Outdated: the oldest version Althar works with.
    #[serde(default)]
    pub needs: Option<SharedString>,
    /// Unchecked: why Althar couldn't check it.
    #[serde(default)]
    pub why: Option<SharedString>,
    /// What goes under its row: its accounts, where it has them.
    #[serde(skip)]
    pub detail: Option<Said>,
}

type ById = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type Add = Rc<dyn Fn(&mut Window, &mut App)>;

/// The agent runtimes on this machine, each with who it is signed in as or what it needs: a row each, saying what is
/// true and offering the one thing that would change it.
#[derive(IntoElement)]
pub struct Runtimes {
    id: ElementId,
    /// What the list is, for a screen reader: Agents on this Mac.
    label: SharedString,
    runtimes: Vec<RuntimeEntry>,
    on_sign_in: Option<ById>,
    on_cancel: Option<ById>,
    on_check: Option<ById>,
    on_help: Option<ById>,
    on_install: Option<ById>,
    on_add: Option<Add>,
    style: StyleRefinement,
}

impl Runtimes {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        runtimes: Vec<RuntimeEntry>,
    ) -> Runtimes {
        Runtimes {
            id: id.into(),
            label: label.into(),
            runtimes,
            on_sign_in: None,
            on_cancel: None,
            on_check: None,
            on_help: None,
            on_install: None,
            on_add: None,
            style: StyleRefinement::default(),
        }
    }

    /// Opens a runtime's own sign-in.
    pub fn on_sign_in(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Runtimes {
        self.on_sign_in = Some(Rc::new(on));
        self
    }

    /// Stops waiting on a sign-in that was opened.
    pub fn on_cancel(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Runtimes {
        self.on_cancel = Some(Rc::new(on));
        self
    }

    /// Looks again, after installing or updating.
    pub fn on_check(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Runtimes {
        self.on_check = Some(Rc::new(on));
        self
    }

    /// Opens the runtime's own instructions, to install or update it.
    pub fn on_help(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Runtimes {
        self.on_help = Some(Rc::new(on));
        self
    }

    /// Downloads a missing runtime Althar can fetch. Without it, no such button.
    pub fn on_install(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Runtimes {
        self.on_install = Some(Rc::new(on));
        self
    }

    /// Adds another agent. Without it, no such row.
    pub fn on_add(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Runtimes {
        self.on_add = Some(Rc::new(on));
        self
    }
}

impl Styled for Runtimes {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The handlers a row's parts call.
#[derive(Clone, Default)]
pub(crate) struct Handlers {
    pub(crate) on_sign_in: Option<ById>,
    pub(crate) on_cancel: Option<ById>,
    pub(crate) on_check: Option<ById>,
    pub(crate) on_help: Option<ById>,
    pub(crate) on_install: Option<ById>,
}

/// A press that hands on a runtime's id.
fn by_id(
    on: &ById,
    runtime: &SharedString,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let (on, runtime) = (on.clone(), runtime.clone());
    move |_, window, cx| on(&runtime, window, cx)
}

impl RenderOnce for Runtimes {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let handlers = Handlers {
            on_sign_in: self.on_sign_in,
            on_cancel: self.on_cancel,
            on_check: self.on_check,
            on_help: self.on_help,
            on_install: self.on_install,
        };
        let mut list = el(&STYLES, "list")
            .tag("ul")
            .on(div()
                .id((self.id.clone(), "list"))
                .role(Role::List)
                .aria_label(self.label))
            .observed();
        for runtime in self.runtimes {
            list = list.child(row(&self.id, runtime, &handlers));
        }
        let on_add = self.on_add;
        el(&STYLES, "runtimes")
            .id(self.id.clone())
            .refine(&self.style)
            .child(list)
            .when_some(on_add, |root, on_add| {
                // `.add { align-self: flex-start; margin-left: calc(44px - var(--action-pad)) }`: set as `className`
                // would, in px (the kit's `ActionButton` takes no consumer class from outside the kit): 44 - 8.
                root.element(
                    ActionButton::new((self.id.clone(), "add"), words().kit.setup.runtimes.add)
                        .icon(IconName::Plus)
                        .self_start()
                        .ml(px(36.))
                        .on_click(move |_, window, cx| on_add(window, cx)),
                )
            })
    }
}

/// A row's parts: its line, a note under it, its actions, and whether it calls for the person.
pub(crate) struct Parts {
    pub(crate) line: El,
    pub(crate) note: Option<String>,
    pub(crate) actions: Vec<gpui_kit::AnyElement>,
    pub(crate) calls: bool,
}

fn row(id: &ElementId, r: RuntimeEntry, h: &Handlers) -> El {
    let row_id: ElementId = (id.clone(), r.id.clone()).into();
    let Parts {
        line,
        note,
        actions,
        calls,
    } = parts(&row_id, &r, h);
    let mark = match r.brand {
        Some(brand) => el(&STYLES, "mark")
            .tag("span")
            .element(BrandMark::new(brand).size(16.)),
        None => el(&STYLES, "mark")
            .tag("span")
            .element(Icon::new(IconName::Plug).size(15.)),
    };
    let mut body = el(&STYLES, "body")
        .tag("span")
        .child(el(&STYLES, "name").tag("span").text(r.name.clone()))
        .child(if calls {
            line.class(&STYLES, "calls")
        } else {
            line
        });
    if let Some(note) = note {
        body = body.child(el(&STYLES, "note").tag("span").text(note));
    }
    if let Some(detail) = r.detail {
        body = body.child(detail.into(el(&STYLES, "detail").tag("span")));
    }
    let mut li = el(&STYLES, "row")
        .tag("li")
        .on(div().id(row_id).role(Role::ListItem))
        .observed()
        .child(mark)
        .child(body);
    if !actions.is_empty() {
        let mut span = el(&STYLES, "actions").tag("span");
        for action in actions {
            span = span.element(action);
        }
        li = li.child(span);
    }
    li
}

fn line() -> El {
    el(&STYLES, "line").tag("span")
}

fn spinner(row_id: &ElementId) -> Spinner {
    Spinner::new((row_id.clone(), "spinner")).size(SpinnerSize::Small)
}

fn problem(row_id: &ElementId, words: SharedString) -> Problem {
    Problem::new((row_id.clone(), "problem"), words).size(ProblemSize::Small)
}

/// What a row says and offers, by state. `calls` when something waits on you.
pub(crate) fn parts(row_id: &ElementId, r: &RuntimeEntry, h: &Handlers) -> Parts {
    let t = words().kit.setup.runtimes;
    let none = || Parts {
        line: line(),
        note: None,
        actions: Vec::new(),
        calls: false,
    };
    let help = |label: &'static str| -> Option<gpui_kit::AnyElement> {
        let on = h.on_help.as_ref()?;
        (r.guide != Some(false)).then(|| {
            ActionButton::new((row_id.clone(), "help"), label)
                .icon(IconName::External)
                .on_click(by_id(on, &r.id))
                .into_any_element()
        })
    };
    let check = || -> Option<gpui_kit::AnyElement> {
        let on = h.on_check.as_ref()?;
        Some(
            ActionButton::new((row_id.clone(), "check"), t.check)
                .flush(Flush::End)
                .on_click(by_id(on, &r.id))
                .into_any_element(),
        )
    };
    match r.state {
        RuntimeState::Ready => {
            let said = [
                r.account.clone(),
                r.version.as_ref().map(|v| format!("v{v}").into()),
            ]
            .into_iter()
            .flatten()
            .filter(|s: &SharedString| !s.is_empty())
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .join(" · ");
            Parts {
                line: line().text(said),
                ..none()
            }
        }
        RuntimeState::Checking => Parts {
            line: line().element(spinner(row_id)).text(t.checking),
            ..none()
        },
        RuntimeState::SigningIn => Parts {
            line: line().element(spinner(row_id)).text(t.signing_in(&r.name)),
            actions: h
                .on_cancel
                .as_ref()
                .map(|on| {
                    Button::new((row_id.clone(), "cancel"), t.cancel)
                        .variant(ButtonVariant::Quiet)
                        .on_click(by_id(on, &r.id))
                        .into_any_element()
                })
                .into_iter()
                .collect(),
            ..none()
        },
        RuntimeState::SignedOut => {
            let waiting = r.waiting.filter(|n| *n != 0.).map(|n| t.waiting(n));
            Parts {
                line: line().text(match &waiting {
                    Some(waiting) => format!("{} · {waiting}", t.signed_out),
                    None => t.signed_out.to_string(),
                }),
                calls: waiting.is_some(),
                actions: h
                    .on_sign_in
                    .as_ref()
                    .map(|on| {
                        Button::new((row_id.clone(), "sign-in"), t.sign_in)
                            .variant(if waiting.is_some() {
                                ButtonVariant::Signal
                            } else {
                                ButtonVariant::Default
                            })
                            .on_click(by_id(on, &r.id))
                            .into_any_element()
                    })
                    .into_iter()
                    .collect(),
                ..none()
            }
        }
        RuntimeState::OutOfUsage => {
            let resets = r.resets.clone().unwrap_or_default();
            let then = match &r.moves_to {
                Some(to) => t.moves_to(to),
                None => t.waits.to_string(),
            };
            Parts {
                line: line().text(format!("{} · {then}", t.out_of_usage(&resets))),
                ..none()
            }
        }
        RuntimeState::Missing => {
            if r.no_build == Some(true) {
                return Parts {
                    line: line().text(t.no_build(device().this)),
                    ..none()
                };
            }
            // Where Althar can fetch it, the button does; the agent's own instructions stay beside it.
            let fetch = match (&r.download, &h.on_install) {
                (Some(_), Some(on)) => Some(
                    Button::new(
                        (row_id.clone(), "download"),
                        if r.failed.is_none() {
                            t.download
                        } else {
                            t.try_again
                        },
                    )
                    .on_click(by_id(on, &r.id))
                    .into_any_element(),
                ),
                _ => None,
            };
            let note = match (&fetch, &r.download) {
                (Some(_), Some(size)) => Some(match &r.pinned {
                    None => t.download_note(&r.name, size),
                    Some(pinned) => t.pinned_note(
                        &r.name,
                        size,
                        &Pinned {
                            from: &pinned.from,
                            version: &pinned.version,
                        },
                    ),
                }),
                _ => None,
            };
            let mut actions = Vec::new();
            actions.extend(help(t.install));
            match fetch {
                Some(fetch) => actions.push(fetch),
                None => actions.extend(check()),
            }
            Parts {
                line: match &r.failed {
                    None => line().text(t.missing(device().this)),
                    Some(failed) => line().element(problem(row_id, failed.clone())),
                },
                note,
                actions,
                calls: false,
            }
        }
        RuntimeState::Installing => Parts {
            line: line()
                .element(spinner(row_id))
                .text(t.installing(&r.name, r.download.as_deref().unwrap_or_default())),
            ..none()
        },
        RuntimeState::Outdated => {
            let mut actions = Vec::new();
            actions.extend(help(t.update));
            actions.extend(check());
            Parts {
                line: line().text(t.outdated(
                    r.version.as_deref().unwrap_or_default(),
                    r.needs.as_deref().unwrap_or_default(),
                )),
                actions,
                ..none()
            }
        }
        RuntimeState::Unchecked => Parts {
            line: line().element(problem(row_id, r.why.clone().unwrap_or_default())),
            actions: check().into_iter().collect(),
            ..none()
        },
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{IntoElement, Role};
    use serde_json::json;

    use super::{RuntimeEntry, Runtimes};
    use crate::harness::{app, frame, nodes, open};

    fn entries(runtimes: serde_json::Value) -> Vec<RuntimeEntry> {
        serde_json::from_value(runtimes).expect("the rows read")
    }

    /// The words the last frame painted, one line each.
    fn painted(cx: &mut gpui_kit::VisualTestContext) -> Vec<String> {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect()
        })
    }

    fn buttons(cx: &mut gpui_kit::VisualTestContext) -> Vec<String> {
        nodes(cx)
            .iter()
            .filter(|node| node.node.role() == Role::Button)
            .filter_map(|node| node.node.label().map(str::to_owned))
            .collect()
    }

    #[test]
    fn says_one_task_waits_for_an_agent_signed_out() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Runtimes::new(
                "runtimes",
                "Agents on this Mac",
                entries(json!([{ "id": "codex", "name": "Codex", "state": "signed-out", "waiting": 1 }])),
            )
            .into_any_element()
        });
        assert!(
            painted(cx)
                .iter()
                .any(|line| line == "Signed out · 1 task waits for it")
        );
    }

    #[test]
    fn says_its_work_waits_for_the_reset_when_no_other_agent_takes_it() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Runtimes::new(
                "runtimes",
                "Agents on this Mac",
                entries(json!([{ "id": "claude-code", "name": "Claude Code", "state": "out-of-usage", "resets": "16:00" }])),
            )
            .into_any_element()
        });
        let lines = painted(cx).join(" ");
        assert!(lines.contains("Out of usage until 16:00 · its work waits for the reset"));
    }

    #[test]
    fn says_where_a_pinned_download_comes_from_and_which_version() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Runtimes::new(
                "runtimes",
                "Agents on this Mac",
                entries(json!([{
                    "id": "opencode", "name": "OpenCode", "state": "missing", "download": "38 MB",
                    "pinned": { "from": "opencode.ai", "version": "1.4.2" },
                }])),
            )
            .on_install(|_, _, _| {})
            .into_any_element()
        });
        assert!(
            painted(cx)
                .iter()
                .any(|line| line == "OpenCode 1.4.2, from opencode.ai, about 38 MB.")
        );
    }

    #[test]
    fn says_there_is_no_build_for_this_device_and_offers_nothing() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Runtimes::new(
                "runtimes",
                "Agents on this Mac",
                entries(json!([{
                    "id": "antigravity", "name": "Google Antigravity", "state": "missing",
                    "guide": false, "noBuild": true,
                }])),
            )
            .on_check(|_, _, _| {})
            .on_help(|_, _, _| {})
            .on_install(|_, _, _| {})
            .into_any_element()
        });
        assert!(painted(cx).join(" ").contains("No build for this"));
        assert!(buttons(cx).is_empty());
    }

    #[test]
    fn offers_only_to_check_again_for_an_agent_it_can_neither_fetch_nor_point_to_instructions_for()
    {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Runtimes::new(
                "runtimes",
                "Agents on this Mac",
                entries(
                    json!([{ "id": "amp", "name": "Amp", "state": "missing", "guide": false }]),
                ),
            )
            .on_check(|_, _, _| {})
            .on_help(|_, _, _| {})
            .into_any_element()
        });
        assert_eq!(buttons(cx), ["Check again"]);
    }
}
