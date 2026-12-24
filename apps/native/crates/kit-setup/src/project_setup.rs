//! `setup/ProjectSetup`: what a new project's setup is made of, in pieces a screen lays out. Here is what a project
//! that has repositories already reuses to clone one more ([`SetupRepositories`], which `RepositoryClone` stands
//! on): the repositories on the code hosts connected, found as it is typed, each a row to choose; a host not
//! connected yet offered where the list would be. A host that lists fewer repositories than its account has says so
//! under the list, with where it is let reach more ([`SetupLimited`]).
//!
//! The rest is in the modules under it, none with a story of its own: `pieces` has a section with how it is going
//! ([`SetupSection`]), a few choices as rows on one sheet ([`SetupPicks`], [`SetupPick`], [`SetupConnectRow`],
//! [`SetupFixed`]), the three ways its code comes in and the room under them ([`SetupWays`], [`SetupDrop`],
//! [`SetupZone`]) and what was chosen ([`SetupSource`]); `new_repository` has a new repository's owner, name and who
//! can see it ([`NewRepositoryFields`]). A `title` the web gives a cut name isn't said: the kit has no tooltip of
//! the browser's.

mod new_repository;
mod pieces;

pub use new_repository::{NewRepositoryFields, RepositoryOwner, RepositoryVisibility};
pub use pieces::{
    SetupConnectRow, SetupDrop, SetupFixed, SetupLineTone, SetupPick, SetupPicks, SetupRow,
    SetupSection, SetupSource, SetupStatus, SetupWay, SetupWays, SetupZone, clone_note,
};

use std::rc::Rc;

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _, Live},
    control::fieldset_disabled,
    control::focus_handle,
    css::{El, Module, State, el},
    forced::{self, Kind},
    foundations::{BrandMark, Icon, IconName, brands::Brand, device::device},
    observe::{Observe as _, ObservePart as _},
    primitives::{
        Button, ButtonSize, ButtonVariant, LineInput, LinkButton, Menu, MenuItem, Pressable,
        Problem, ProblemSize, Segmented, SegmentedOption, Spinner, SpinnerSize,
    },
    theme::colour,
};
use althar_words::{types::ProjectSetupText, words};
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Subscription, Window,
    base::input::{InputEditorStyle, InputEvent, InputState},
    div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/ProjectSetup/ProjectSetup.module.css");

/// A code host Althar works with, connected or not.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SetupHost {
    pub id: SharedString,
    pub name: SharedString,
    pub brand: Brand,
    /// What it calls a repository: a project, on GitLab.
    pub thing: SharedString,
    pub connected: bool,
    /// How it connects, said where it isn't yet: in the browser, or with a token.
    pub how: SharedString,
}

/// What limits a host's list: a token made for some repositories, or an app installed on some.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LimitedBy {
    Token,
    App,
}

impl LimitedBy {
    fn as_str(self) -> &'static str {
        match self {
            LimitedBy::Token => "token",
            LimitedBy::App => "app",
        }
    }
}

/// A host that lists fewer repositories than its account has.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupLimited {
    /// The host, by its id among those offered.
    pub host: SharedString,
    pub by: LimitedBy,
    /// Where it is let reach more; `None` where that isn't known.
    pub url: Option<SharedString>,
    /// The one owner a token is for, whose repositories it was given some or all of.
    pub owner: Option<SharedString>,
}

/// A repository on a connected host, to clone, or to add where it is on this computer already.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct HostedRepository {
    pub id: SharedString,
    /// Its host, by [`SetupHost::id`].
    pub host: SharedString,
    /// Who it belongs to, as the host names them, nested groups and all: northwind/platform.
    pub owner: SharedString,
    pub name: SharedString,
    pub description: Option<SharedString>,
    pub private: bool,
    /// When it was last pushed to, said: yesterday.
    pub pushed: Option<SharedString>,
    /// Named like the project.
    pub like: bool,
    /// Archived on its host: listed after the rest, to clone, said so in place of when it was pushed.
    #[serde(default)]
    pub archived: bool,
    /// Where it is on this computer already, when it is: added, not cloned.
    pub here: Option<SharedString>,
    /// Where else it is, said in place of when it was pushed: one of your projects on another computer.
    #[serde(default)]
    pub from: Option<SharedString>,
    /// Its host's mark, where its host isn't one of those offered.
    #[serde(default)]
    pub brand: Option<Brand>,
}

/// The kit's words for a project's setup, with this device named.
pub fn project_setup_text() -> ProjectSetupText {
    words().kit.setup.project_setup(device().this)
}

/// "GitHub, GitLab or Bitbucket".
pub fn list_or(names: &[&str]) -> String {
    words().kit.setup.project_setup_hosts(names)
}

type Named = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// An id under `id`.
fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

/// What the field's one subscription calls, as this frame gives it.
#[derive(Default)]
struct Listening {
    enter: Option<Then>,
    typed: Option<Named>,
    subscription: Option<Subscription>,
}

/// The repositories on the hosts connected, found as it is typed and chosen by a press.
#[derive(IntoElement)]
pub struct SetupRepositories {
    id: ElementId,
    hosts: Vec<SetupHost>,
    /// `None` while they are read.
    repositories: Option<Vec<HostedRepository>>,
    failed: Vec<SharedString>,
    limited: Vec<SetupLimited>,
    query: SharedString,
    pasted: Option<HostedRepository>,
    chosen: Vec<SharedString>,
    connecting: Option<AnyElement>,
    landing: Option<SharedString>,
    height: f32,
    actions: Option<Vec<AnyElement>>,
    on_retry: Option<Then>,
    on_query: Option<Named>,
    on_choose: Option<Named>,
    on_connect: Option<Named>,
    on_widen: Option<Widen>,
}

type Widen = Rc<dyn Fn(&SetupLimited, &mut Window, &mut App)>;

impl SetupRepositories {
    pub fn new(
        id: impl Into<ElementId>,
        hosts: Vec<SetupHost>,
        repositories: Option<Vec<HostedRepository>>,
        height: f32,
    ) -> SetupRepositories {
        SetupRepositories {
            id: id.into(),
            hosts,
            repositories,
            failed: Vec::new(),
            limited: Vec::new(),
            query: SharedString::default(),
            pasted: None,
            chosen: Vec::new(),
            connecting: None,
            landing: None,
            height,
            actions: None,
            on_retry: None,
            on_query: None,
            on_choose: None,
            on_connect: None,
            on_widen: None,
        }
    }

    /// The hosts whose repositories couldn't be read, by id.
    pub fn failed(mut self, failed: Vec<SharedString>) -> SetupRepositories {
        self.failed = failed;
        self
    }

    /// The hosts that list fewer than their account has: said under the list, with where each is let reach more.
    pub fn limited(mut self, limited: Vec<SetupLimited>) -> SetupRepositories {
        self.limited = limited;
        self
    }

    /// Where a host is let reach more was asked for: its page opens, and its list is read again.
    pub fn on_widen(
        mut self,
        on: impl Fn(&SetupLimited, &mut Window, &mut App) + 'static,
    ) -> SetupRepositories {
        self.on_widen = Some(Rc::new(on));
        self
    }

    pub fn query(mut self, query: impl Into<SharedString>) -> SetupRepositories {
        self.query = query.into();
        self
    }

    /// A repository a pasted URL names: shown alone, in place of those found.
    pub fn pasted(mut self, pasted: Option<HostedRepository>) -> SetupRepositories {
        self.pasted = pasted;
        self
    }

    /// The one chosen, or each of several.
    pub fn chosen(mut self, chosen: Vec<SharedString>) -> SetupRepositories {
        self.chosen = chosen;
        self
    }

    /// A host being connected, in place: its walk, in the room the list had.
    pub fn connecting(mut self, connecting: Option<AnyElement>) -> SetupRepositories {
        self.connecting = connecting;
        self
    }

    /// Where the one chosen lands, said on its row in place of when it was pushed: ~/code/kestrel-web.
    pub fn landing(mut self, landing: Option<SharedString>) -> SetupRepositories {
        self.landing = landing;
        self
    }

    /// What is done with the one chosen, at the end of the last row.
    pub fn actions(mut self, actions: Vec<AnyElement>) -> SetupRepositories {
        self.actions = Some(actions);
        self
    }

    pub fn on_retry(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SetupRepositories {
        self.on_retry = Some(Rc::new(on));
        self
    }

    pub fn on_query(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> SetupRepositories {
        self.on_query = Some(Rc::new(on));
        self
    }

    pub fn on_choose(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> SetupRepositories {
        self.on_choose = Some(Rc::new(on));
        self
    }

    pub fn on_connect(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> SetupRepositories {
        self.on_connect = Some(Rc::new(on));
        self
    }
}

/// The repositories shown: those a query finds on the host picked, those named like the project first and the
/// archived last; or the one a pasted URL names, alone.
pub fn shown<'a>(
    repositories: &'a [HostedRepository],
    pasted: Option<&'a HostedRepository>,
    only: &str,
    query: &str,
) -> Vec<&'a HostedRepository> {
    let sought: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let listed: Vec<&HostedRepository> = match pasted {
        Some(pasted) => vec![pasted],
        None => repositories
            .iter()
            .filter(|one| {
                let said = format!(
                    "{}/{} {}",
                    one.owner,
                    one.name,
                    one.description.as_deref().unwrap_or("")
                )
                .to_lowercase();
                (only == "all" || one.host == only) && sought.iter().all(|word| said.contains(word))
            })
            .collect(),
    };
    let part =
        |keep: fn(&HostedRepository) -> bool| listed.iter().copied().filter(move |one| keep(one));
    part(|one| one.like && !one.archived)
        .chain(part(|one| !one.like && !one.archived))
        .chain(part(|one| one.archived))
        .collect()
}

impl RenderOnce for SetupRepositories {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = project_setup_text();
        let id = self.id;
        let theme = cx.theme().tokens;
        let hosts = self.hosts;
        let connected: Vec<&SetupHost> = hosts.iter().filter(|host| host.connected).collect();
        let away: Vec<&SetupHost> = hosts.iter().filter(|host| !host.connected).collect();
        let only_pick =
            window.use_keyed_state((id.clone(), "only"), cx, |_, _| SharedString::from("all"));
        let picked_only = only_pick.read(cx).clone();
        let only: SharedString =
            if picked_only == "all" || connected.iter().any(|host| host.id == picked_only) {
                picked_only
            } else {
                "all".into()
            };
        let listing = !connected.is_empty()
            || self
                .repositories
                .as_ref()
                .is_some_and(|all| !all.is_empty());
        let walking = self.connecting.is_some();

        // The field, kept across frames; what a consumer says the query is goes in it.
        let find_words: SharedString = if listing {
            t.find.clone().into()
        } else {
            t.find_unconnected.clone().into()
        };
        let find = window.use_keyed_state((id.clone(), "find"), cx, |window, cx| {
            InputState::new(window, cx)
                .placeholder(find_words.clone())
                .default_value(self.query.clone())
        });
        // In a form being sent, the field takes nothing.
        let off = fieldset_disabled(cx);
        find.update(cx, |input, cx| input.set_disabled(off, cx));
        // What it finds changes as a host connects.
        let asks = window.use_keyed_state((id.clone(), "asks"), cx, |_, _| find_words.clone());
        if *asks.read(cx) != find_words {
            asks.update(cx, |asks, _| *asks = find_words.clone());
            let words = find_words.clone();
            find.update(cx, |input, cx| input.set_placeholder(words, window, cx));
        }
        find.update(cx, |input, _| {
            input.set_editor_style(InputEditorStyle {
                foreground: colour(theme.t_1),
                muted_foreground: colour(theme.t_3),
                caret: colour(theme.t_1),
                selection: colour(theme.selection),
                ..InputEditorStyle::default()
            });
        });
        let given = window.use_keyed_state((id.clone(), "given"), cx, |_, _| self.query.clone());
        if *given.read(cx) != self.query {
            given.update(cx, |given, _| *given = self.query.clone());
            if find.read(cx).value() != self.query {
                let query = self.query.clone();
                find.update(cx, |input, cx| input.set_value(query, window, cx));
            }
        }
        let query: SharedString = find.read(cx).value();
        let field_focus: FocusHandle = find.read(cx).focus_handle(cx);

        let empty = Vec::new();
        let all = self.repositories.as_ref().unwrap_or(&empty);
        let rows = shown(all, self.pasted.as_ref(), &only, &query);
        let host_of = |host: &str| hosts.iter().find(|one| one.id == host);

        // Return in the field chooses the first shown.
        let listening =
            window.use_keyed_state((id.clone(), "listening"), cx, |_, _| Listening::default());
        let first = rows.first().map(|one| one.id.clone());
        let enter: Option<Then> = match (&self.on_choose, first) {
            (Some(on_choose), Some(first)) => {
                let on_choose = on_choose.clone();
                Some(Rc::new(move |window: &mut Window, cx: &mut App| {
                    on_choose(&first, window, cx)
                }))
            }
            _ => None,
        };
        let on_query = self.on_query.clone();
        listening.update(cx, |listening, _| {
            listening.enter = enter;
            listening.typed = on_query;
        });
        if listening.read(cx).subscription.is_none() {
            let weak = listening.downgrade();
            let subscription = window.subscribe(&find, cx, move |find, event, window, cx| {
                let Some(listening) = weak.upgrade() else {
                    return;
                };
                match event {
                    InputEvent::Change => {
                        let typed = listening.read(cx).typed.clone();
                        if let Some(typed) = typed {
                            let value = find.read(cx).value();
                            typed(&value, window, cx);
                        }
                        window.refresh();
                    }
                    InputEvent::PressEnter { .. } => {
                        let enter = listening.read(cx).enter.clone();
                        if let Some(enter) = enter {
                            enter(window, cx);
                        }
                    }
                    _ => {}
                }
            });
            listening.update(cx, |listening, _| {
                listening.subscription = Some(subscription)
            });
        }

        // Each row's focus, so the arrows walk them and up out of them to the field.
        let row_ids: Vec<ElementId> = rows
            .iter()
            .map(|one| sub(&id, format!("row-{}", one.id)))
            .collect();
        let handles: Rc<Vec<FocusHandle>> = Rc::new(
            row_ids
                .iter()
                .map(|row| focus_handle(row, window, cx))
                .collect(),
        );

        let failed_names: Vec<&str> = self
            .failed
            .iter()
            .filter_map(|failed| host_of(failed).map(|host| host.name.as_ref()))
            .collect();
        let unread = (!walking && !failed_names.is_empty()).then(|| {
            let mut words = El::new()
                .tag("span")
                .text(format!("{} ", t.read_failed(&list_or(&failed_names))));
            if let Some(on_retry) = self.on_retry.clone() {
                words = words.inline(
                    LinkButton::new(sub(&id, "retry"), t.try_again.clone())
                        .on_click(move |_, window, cx| on_retry(window, cx)),
                );
            }
            Problem::new(sub(&id, "unread"), words)
                .size(ProblemSize::Small)
                .into_any_element()
        });

        let height = format!("{}px", self.height);
        let pasted = self.pasted.is_some();
        let body: El = if let Some(connecting) = self.connecting {
            el(&STYLES, "walk").element(connecting)
        } else if !listing && !pasted {
            el(&STYLES, "connectHosts")
                .style("min-height", height.clone())
                .children(hosts.iter().enumerate().map(|(at, host)| {
                    let mut connect =
                        Button::new(sub(&id, format!("connect-{}", host.id)), t.connect.clone())
                            .size(ButtonSize::Small)
                            .variant(if at == 0 {
                                ButtonVariant::Signal
                            } else {
                                ButtonVariant::Default
                            })
                            .aria_label(t.connect_named(&t.connect, &host.name));
                    if let Some(on_connect) = self.on_connect.clone() {
                        let host = host.id.clone();
                        connect =
                            connect.on_click(move |_, window, cx| on_connect(&host, window, cx));
                    }
                    el(&STYLES, "connectHost")
                        .glyph(BrandMark::new(host.brand).size(26.))
                        .child(
                            el(&STYLES, "connectHostName")
                                .tag("span")
                                .text(host.name.clone()),
                        )
                        .child(
                            el(&STYLES, "connectHostNote")
                                .tag("span")
                                .text(host.how.clone()),
                        )
                        .element(connect)
                }))
        } else if self.repositories.is_none() && !pasted {
            el(&STYLES, "reposQuiet")
                .tag("p")
                .style("height", height.clone())
                .on(div().id(sub(&id, "reading")).role(Role::Status))
                .finish(|host| {
                    host.aria(Aria {
                        live: Some(Live::Polite),
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
                })
                .element(Spinner::new(sub(&id, "spinner")).size(SpinnerSize::Small))
                .text(t.reading.clone())
        } else if rows.is_empty() {
            el(&STYLES, "reposQuiet")
                .tag("p")
                .style("height", height.clone())
                .text(if query.trim().is_empty() {
                    t.empty.clone()
                } else {
                    t.none(query.trim())
                })
        } else {
            let field = field_focus.clone();
            el(&STYLES, "repoList")
                .tag("ul")
                .style("height", height.clone())
                .on(div()
                    .id(sub(&id, "list"))
                    .role(Role::List)
                    .aria_label(t.ways.clone()))
                .observed()
                .children(rows.iter().enumerate().map(|(at, one)| {
                    let host = host_of(&one.host);
                    let mark = host.map(|host| host.brand).or(one.brand);
                    let on = self.chosen.contains(&one.id);
                    let act = if on {
                        t.chosen.clone()
                    } else if one.here.is_none() {
                        t.clone_row.clone()
                    } else {
                        t.add.clone()
                    };
                    let path = format!("{}/{}", one.owner, one.name);
                    let (walk, to_field) = (handles.clone(), field.clone());
                    let choose = self.on_choose.clone();
                    let chosen = one.id.clone();
                    let (root, pointer) = Pressable {
                        on_click: choose.map(|choose| -> althar_kit::primitives::ClickHandler {
                            Rc::new(move |_, window, cx| choose(&chosen, window, cx))
                        }),
                        pressed: Some(on),
                        focus: Some(handles[at].clone()),
                        ..Pressable::new(
                            row_ids[at].clone(),
                            t.act_on(&act, &path).into(),
                            forced::take(Kind::new("button")),
                        )
                    }
                    .build(window, cx);
                    let root = root.on_key_down(move |event, window, cx| {
                        let to = match event.keystroke.key.as_str() {
                            "down" => walk.get(at + 1).cloned(),
                            "up" if at == 0 => Some(to_field.clone()),
                            "up" => walk.get(at - 1).cloned(),
                            _ => return,
                        };
                        if let Some(to) = to {
                            window.focus(&to, cx);
                        }
                        cx.stop_propagation();
                    });
                    let facts = el(&STYLES, "repoFacts")
                        .tag("span")
                        .when_some(
                            one.description.clone().filter(|about| !about.is_empty()),
                            |facts, about| {
                                facts.child(
                                    el(&STYLES, "about")
                                        .tag("span")
                                        .attr("title", about.clone())
                                        .text(about),
                                )
                            },
                        )
                        .map(|facts| {
                            let landing = self.landing.clone().filter(|_| on);
                            if let Some(here) = &one.here {
                                facts.child(el(&STYLES, "mono").tag("span").text(t.here_note(here)))
                            } else if let (Some(from), None) = (&one.from, &landing) {
                                facts.child(
                                    el(&STYLES, "from")
                                        .tag("span")
                                        .attr("title", from.clone())
                                        .glyph(Icon::new(IconName::Computer).size(11.))
                                        .text(from.clone()),
                                )
                            } else if let Some(landing) = landing {
                                // Keyed by the place, so a place changed lands again.
                                facts.child(
                                    el(&STYLES, "mono landing")
                                        .tag("span")
                                        .attr("title", landing.clone())
                                        .on(div()
                                            .id(sub(&id, format!("landing-{}-{landing}", one.id))))
                                        .finish(|host| host.part("mono").into_any_element())
                                        .glyph(Icon::new(IconName::Folder).size(11.))
                                        .text(landing),
                                )
                            } else if one.archived {
                                facts.child(El::new().tag("span").text(t.archived.clone()))
                            } else if let Some(pushed) = &one.pushed {
                                facts.child(El::new().tag("span").text(pushed.clone()))
                            } else {
                                facts
                            }
                        });
                    let class = match (one.like, on) {
                        (true, true) => "repo repoLike repoOn",
                        (true, false) => "repo repoLike",
                        (false, true) => "repo repoOn",
                        (false, false) => "repo",
                    };
                    el(&STYLES, "")
                        .tag("li")
                        .on(div()
                            .id(sub(&id, format!("item-{}", one.id)))
                            .role(Role::ListItem))
                        .observed()
                        .child(
                            el(&STYLES, class)
                                .tag("button")
                                .attr("aria-pressed", if on { "true" } else { "false" })
                                .attr("data-row", "")
                                .id(row_ids[at].clone())
                                .pointer(pointer)
                                .disabled(off)
                                .on(root)
                                .finish(move |host| {
                                    host.aria(Aria {
                                        disabled: off,
                                        ..Aria::default()
                                    })
                                    .observe()
                                    .into_any_element()
                                })
                                .child(
                                    el(&STYLES, "repoMark")
                                        .tag("span")
                                        .when_some(mark, |part, mark| {
                                            part.glyph(BrandMark::new(mark).size(20.))
                                        }),
                                )
                                .child(
                                    el(&STYLES, "repoMain")
                                        .tag("span")
                                        .child(
                                            el(&STYLES, "repoName")
                                                .tag("span")
                                                .child(
                                                    el(&STYLES, "repoPath")
                                                        .tag("span")
                                                        .attr(
                                                            "title",
                                                            format!("{}/{}", one.owner, one.name),
                                                        )
                                                        .child(
                                                            el(&STYLES, "owner")
                                                                .tag("span")
                                                                .text(format!("{}/", one.owner)),
                                                        )
                                                        .text(one.name.clone()),
                                                )
                                                .when(one.private, |name| {
                                                    name.glyph(Icon::new(IconName::Lock).size(11.))
                                                })
                                                .when(one.like, |name| {
                                                    name.child(
                                                        el(&STYLES, "likeTag")
                                                            .tag("span")
                                                            .text(t.like.clone()),
                                                    )
                                                }),
                                        )
                                        .child(facts),
                                )
                                .child(
                                    el(&STYLES, if on { "repoAct repoActOn" } else { "repoAct" })
                                        .tag("span")
                                        .child(
                                            El::new()
                                                .tag("svg")
                                                .on(div()
                                                    .id(sub(&id, format!("act-{}-{on}", one.id))))
                                                // The tick comes in as its row is chosen (`@keyframes chosen`):
                                                // the part the capture follows. Its turn (`rotate(-20deg)`) isn't
                                                // drawn, and takes its growing with it: it fades in alone.
                                                .finish(move |host| match on {
                                                    true => {
                                                        host.part("repoAct svg").into_any_element()
                                                    }
                                                    false => host.into_any_element(),
                                                })
                                                .element(
                                                    Icon::new(if on {
                                                        IconName::Check
                                                    } else if one.here.is_none() {
                                                        IconName::Download
                                                    } else {
                                                        IconName::Plus
                                                    })
                                                    .size(12.),
                                                ),
                                        )
                                        .text(act),
                                ),
                        )
                }))
        };

        let bar = (!walking).then(|| {
            let focused = field_focus.contains_focused(window, cx);
            let (walk, label_focus) = (handles.clone(), field_focus.clone());
            let field_host = div()
                .id(sub(&id, "searchbox"))
                .role(Role::SearchInput)
                .aria_label(t.find.clone())
                .when(!query.is_empty(), |field| field.aria_value(query.clone()))
                .aria_placeholder(find_words.clone())
                .when(!off, |field| field.track_focus(&field_focus))
                .capture_key_down(move |event, window, cx| {
                    if event.keystroke.key == "down"
                        && let Some(row) = walk.first()
                    {
                        window.focus(row, cx);
                        cx.stop_propagation();
                    }
                });
            el(&STYLES, "reposBar")
                .child(
                    el(&STYLES, "find")
                        .tag("label")
                        .state(State::FocusWithin, focused)
                        .on(div()
                            .id(sub(&id, "find-label"))
                            .on_click(move |_, window, cx| window.focus(&label_focus, cx)))
                        .child(
                            El::new()
                                .tag("svg")
                                .styling(Icon::new(IconName::Search).size(14.)),
                        )
                        .child(
                            El::new()
                                .tag("input")
                                .attr("type", "search")
                                .disabled(off)
                                .on(field_host)
                                .observed()
                                .element(LineInput::new(&find).spell_check(false)),
                        ),
                )
                .when(connected.len() > 1, |bar| {
                    let pick = only_pick.clone();
                    bar.element(
                        Segmented::new(
                            sub(&id, "which"),
                            std::iter::once(SegmentedOption::new("all", t.all.clone()))
                                .chain(connected.iter().map(|host| {
                                    SegmentedOption::new(host.id.clone(), host.name.clone())
                                }))
                                .collect(),
                            Some(only.clone()),
                        )
                        .label(t.which.clone())
                        .on_change(move |value, window, cx| {
                            pick.update(cx, |pick, _| *pick = value);
                            window.refresh();
                        }),
                    )
                })
                .when(listing && !away.is_empty(), |bar| {
                    let mut menu = Menu::new(
                        sub(&id, "connect-host"),
                        Button::new(sub(&id, "connect"), t.connect.clone()).icon(IconName::Plus),
                        t.connect_host.clone(),
                    );
                    for host in &away {
                        let mut item = MenuItem::new(host.name.clone())
                            .lead(BrandMark::new(host.brand).size(14.));
                        if let Some(on_connect) = self.on_connect.clone() {
                            let host = host.id.clone();
                            item =
                                item.on_select(move |_, window, cx| on_connect(&host, window, cx));
                        }
                        menu = menu.child(item);
                    }
                    bar.element(menu)
                })
        });

        let limited: Vec<El> = self
            .limited
            .into_iter()
            .filter(|_| !walking)
            .filter_map(|one| {
                let host = hosts
                    .iter()
                    .find(|host| host.id == one.host && host.connected)?;
                let mut words = El::new().tag("span").text(format!(
                    "{} ",
                    t.limited(&host.name, one.by.as_str(), one.owner.as_deref())
                ));
                if let (Some(_), Some(on_widen)) = (&one.url, self.on_widen.clone()) {
                    let widen = t.widen(one.by.as_str());
                    words = words.inline(
                        LinkButton::new(sub(&id, format!("widen-{}", one.host)), widen)
                            .on_click(move |_, window, cx| on_widen(&one, window, cx)),
                    );
                }
                Some(
                    el(&STYLES, "limited")
                        .tag("p")
                        .child(
                            El::new()
                                .tag("svg")
                                .styling(Icon::new(IconName::Info).size(13.)),
                        )
                        .child(words),
                )
            })
            .collect();

        let has_actions = self.actions.is_some();
        let (unread_alone, unread_foot) = if has_actions {
            (None, unread)
        } else {
            (unread, None)
        };
        el(&STYLES, "repos")
            .children(bar)
            .child(body)
            .when_some(unread_alone, |repos, unread| repos.element(unread))
            .children(limited)
            .when_some(self.actions.filter(|_| !walking), |repos, actions| {
                let mut row = el(&STYLES, "reposActions");
                for action in actions {
                    row = row.element(action);
                }
                repos.child(
                    el(&STYLES, "reposFoot")
                        .when_some(unread_foot, |foot, unread| foot.element(unread))
                        .child(row),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::{observe::Node, primitives::Button};
    use gpui_kit::{
        IntoElement as _, ParentElement as _, Role, Styled as _, TestAppContext, VisualTestContext,
        accesskit::Toggled, div, px,
    };
    use serde_json::{Value, json};

    use super::{HostedRepository, SetupHost, SetupRepositories, SetupSection, shown};
    use crate::harness::{Count, app, click, frame, keys, nodes, open};

    /// A section's title is painted and named in the capitals its class asks for.
    #[test]
    fn a_sections_title_is_in_capitals() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            SetupSection::new("issues", "Issues").into_any_element()
        });
        assert!(lines(cx).contains(&"ISSUES".to_owned()));
        let heading = of_role(cx, Role::Heading);
        assert_eq!(heading[0].node.label(), Some("ISSUES"));
    }

    /// A fact longer than its room wraps in it, and never widens the page it is on.
    #[test]
    fn a_fact_wraps_in_the_room_it_has() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let said = "On GitHub, at kestrel/api and kestrel/web. Tasks open pull requests there.";
            div()
                .w(px(240.))
                .child(super::SetupFixed::new(div(), said))
                .into_any_element()
        });
        assert!(lines(cx).len() > 1, "{:?}", lines(cx));
    }

    fn github() -> Value {
        json!({ "id": "github", "name": "GitHub", "brand": "github", "thing": "repository", "connected": true, "how": "With a token" })
    }

    fn gitlab() -> Value {
        json!({ "id": "gitlab", "name": "GitLab", "brand": "gitlab", "thing": "project", "connected": false, "how": "With a token" })
    }

    fn repository(owner: &str, name: &str, more: Value) -> Value {
        let mut one = json!({
            "id": format!("gh:{owner}/{name}"),
            "host": "github",
            "owner": owner,
            "name": name,
            "description": null,
            "private": false,
            "pushed": null,
            "like": false,
            "here": null,
        });
        one.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        one
    }

    fn repositories() -> Value {
        json!([
            repository("kestrel", "api", json!({})),
            repository("kestrel", "web", json!({})),
            repository("you", "dotfiles", json!({})),
        ])
    }

    /// What the list is given, as the web's `list` gives it: two hosts, three repositories, nothing typed.
    #[derive(Clone)]
    struct Given {
        hosts: Value,
        repositories: Option<Value>,
        query: &'static str,
        failed: Vec<&'static str>,
        pasted: Option<Value>,
        chosen: Vec<&'static str>,
        landing: Option<&'static str>,
        connecting: Option<&'static str>,
        actions: bool,
        retries: bool,
        limited: Vec<Value>,
    }

    impl Default for Given {
        fn default() -> Given {
            Given {
                hosts: json!([github(), gitlab()]),
                repositories: Some(repositories()),
                query: "",
                failed: Vec::new(),
                pasted: None,
                chosen: Vec::new(),
                landing: None,
                connecting: None,
                actions: false,
                retries: false,
                limited: Vec::new(),
            }
        }
    }

    #[derive(Clone, Default)]
    struct Heard {
        chosen: Rc<RefCell<Vec<String>>>,
        typed: Rc<RefCell<Vec<String>>>,
        connected: Rc<RefCell<Vec<String>>>,
        retried: Count,
        widened: Rc<RefCell<Vec<String>>>,
    }

    fn list<'a>(
        app: &'a mut TestAppContext,
        given: Given,
        heard: &Heard,
    ) -> &'a mut VisualTestContext {
        let heard = heard.clone();
        open(app, move |_, _| {
            let given = given.clone();
            let hosts: Vec<SetupHost> = serde_json::from_value(given.hosts).expect("the hosts");
            let all: Option<Vec<HostedRepository>> = given
                .repositories
                .map(|all| serde_json::from_value(all).expect("the repositories"));
            let pasted: Option<HostedRepository> = given
                .pasted
                .map(|one| serde_json::from_value(one).expect("the pasted one"));
            let (chosen, typed, connected, retried) = (
                heard.chosen.clone(),
                heard.typed.clone(),
                heard.connected.clone(),
                heard.retried.clone(),
            );
            let mut list = SetupRepositories::new("repos", hosts, all, 240.)
                .query(given.query)
                .failed(given.failed.iter().map(|one| (*one).into()).collect())
                .pasted(pasted)
                .chosen(given.chosen.iter().map(|one| (*one).into()).collect())
                .landing(given.landing.map(Into::into))
                .connecting(
                    given
                        .connecting
                        .map(|words| div().child(words).into_any_element()),
                )
                .on_query(move |query, _, _| typed.borrow_mut().push(query.to_string()))
                .on_choose(move |id, _, _| chosen.borrow_mut().push(id.to_string()))
                .on_connect(move |id, _, _| connected.borrow_mut().push(id.to_string()));
            let widened = heard.widened.clone();
            list = list
                .limited(
                    serde_json::from_value(Value::Array(given.limited)).expect("what limits them"),
                )
                .on_widen(move |one, _, _| widened.borrow_mut().push(one.host.to_string()));
            if given.retries {
                list = list.on_retry(move |_, _| retried.bump());
            }
            if given.actions {
                list = list.actions(vec![Button::new("clone", "Clone it").into_any_element()]);
            }
            list.into_any_element()
        })
    }

    fn lines(cx: &mut VisualTestContext) -> Vec<String> {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect()
        })
    }

    fn words_in(node: &Node, lines: &[String]) -> String {
        lines[node.lines.clone()].join(" ")
    }

    fn of_role(cx: &mut VisualTestContext, role: Role) -> Vec<Node> {
        nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == role)
            .collect()
    }

    fn button(cx: &mut VisualTestContext, name: &str) -> Option<Node> {
        of_role(cx, Role::Button)
            .into_iter()
            .find(|node| node.node.label() == Some(name))
    }

    /// The rows' names, down the list.
    fn rows(cx: &mut VisualTestContext) -> Vec<String> {
        of_role(cx, Role::Button)
            .iter()
            .filter_map(|node| node.node.label().map(str::to_owned))
            .filter(|name| {
                ["Add ", "Clone ", "Chosen "]
                    .iter()
                    .any(|act| name.starts_with(act))
            })
            .collect()
    }

    /// A test app whose fields take keys, as the plays' harness makes one.
    fn typing_app() -> TestAppContext {
        let app = app();
        app.update(gpui_kit::base::init);
        app
    }

    fn matching() -> Value {
        json!([
            repository(
                "kestrel",
                "archive",
                json!({ "description": "Customer API", "archived": true, "like": true })
            ),
            repository(
                "kestrel",
                "web",
                json!({ "description": "Customer API tools", "from": "Office Linux" })
            ),
            repository(
                "kestrel",
                "api",
                json!({ "description": "Customer API", "like": true, "private": true, "here": "~/code/api" })
            ),
            repository("other", "api", json!({ "description": "Customer API" })),
        ])
    }

    #[test]
    fn sorts_matching_projects_first_keeps_archived_repositories_last_and_moves_focus_with_the_keys()
     {
        let all: Vec<HostedRepository> = serde_json::from_value(matching()).unwrap();
        let ids: Vec<&str> = shown(&all, None, "all", "KESTREL api")
            .iter()
            .map(|one| one.id.as_ref())
            .collect();
        assert_eq!(
            ids,
            ["gh:kestrel/api", "gh:kestrel/web", "gh:kestrel/archive"]
        );
        let given = Given {
            repositories: Some(matching()),
            query: "KESTREL api",
            ..Given::default()
        };
        let heard = Heard::default();
        let mut app = typing_app();
        let cx = list(&mut app, given.clone(), &heard);
        assert_eq!(
            rows(cx),
            [
                "Add kestrel/api",
                "Clone kestrel/web",
                "Clone kestrel/archive"
            ]
        );
        let painted = lines(cx);
        let said = |name: &str, cx: &mut VisualTestContext| {
            words_in(&button(cx, name).expect("the row"), &painted)
        };
        assert!(said("Add kestrel/api", cx).contains("At ~/code/api"));
        assert!(said("Clone kestrel/web", cx).contains("Office Linux"));
        assert!(said("Clone kestrel/archive", cx).contains("Archived"));
        // Down from the field and down again, then back up to the field, where Return chooses the first.
        let field = of_role(cx, Role::SearchInput).remove(0);
        click(field.bounds.center(), cx);
        keys("down down up up enter", cx);
        assert_eq!(*heard.chosen.borrow(), ["gh:kestrel/api"]);
        cx.simulate_keystrokes("x");
        frame(cx);
        assert_eq!(*heard.typed.borrow(), ["KESTREL apix"]);
        // Where the walk went is read by what Return presses: the second row, two down from the field.
        let heard = Heard::default();
        let mut app = typing_app();
        let cx = list(&mut app, given, &heard);
        let field = of_role(cx, Role::SearchInput).remove(0);
        click(field.bounds.center(), cx);
        keys("down down enter", cx);
        assert_eq!(*heard.chosen.borrow(), ["gh:kestrel/web"]);
    }

    #[test]
    fn offers_host_connection_for_an_empty_account_and_makes_its_walk_the_only_active_setup() {
        let mut away = github();
        away["connected"] = json!(false);
        let heard = Heard::default();
        let mut app = app();
        let cx = list(
            &mut app,
            Given {
                hosts: json!([away, gitlab()]),
                repositories: Some(json!([])),
                ..Given::default()
            },
            &heard,
        );
        let field = of_role(cx, Role::SearchInput).remove(0);
        assert_eq!(field.node.placeholder(), Some("Paste a repository’s URL"));
        let connect = button(cx, "Connect GitLab").expect("Connect GitLab");
        click(connect.bounds.center(), cx);
        assert_eq!(*heard.connected.borrow(), ["gitlab"]);

        let mut app = crate::harness::app();
        let cx = list(
            &mut app,
            Given {
                connecting: Some("Waiting for GitLab"),
                failed: vec!["github"],
                actions: true,
                ..Given::default()
            },
            &Heard::default(),
        );
        let painted = lines(cx).join(" ");
        assert!(painted.contains("Waiting for GitLab"), "{painted}");
        assert!(of_role(cx, Role::SearchInput).is_empty());
        assert!(button(cx, "Clone it").is_none());
        assert!(!painted.contains("couldn’t be read"), "{painted}");
    }

    #[test]
    fn distinguishes_reading_a_failed_host_read_and_a_search_with_no_matches_and_offers_retry() {
        let mut app = app();
        let cx = list(
            &mut app,
            Given {
                repositories: None,
                ..Given::default()
            },
            &Heard::default(),
        );
        let painted = lines(cx);
        let status = of_role(cx, Role::Status).remove(0);
        assert_eq!(words_in(&status, &painted), "Reading your repositories…");

        let heard = Heard::default();
        let mut app = crate::harness::app();
        let cx = list(
            &mut app,
            Given {
                failed: vec!["github", "gone"],
                retries: true,
                query: " no-match ",
                actions: true,
                ..Given::default()
            },
            &heard,
        );
        let painted = lines(cx).join(" ");
        assert!(painted.contains("None match “no-match”."), "{painted}");
        assert!(
            painted.contains("GitHub’s repositories couldn’t be read"),
            "{painted}"
        );
        let again = button(cx, "Try again").expect("Try again");
        click(again.bounds.center(), cx);
        assert_eq!(heard.retried.get(), 1);
        assert!(button(cx, "Clone it").is_some_and(|button| button.visible));

        let mut app = crate::harness::app();
        let cx = list(
            &mut app,
            Given {
                repositories: Some(json!([])),
                query: "   ",
                ..Given::default()
            },
            &Heard::default(),
        );
        assert!(lines(cx).join(" ").contains("Nothing on these hosts yet."));
    }

    #[test]
    fn shows_a_pasted_repository_despite_the_search_and_replaces_its_remote_location_with_the_chosen_destination()
     {
        let pasted = repository(
            "kestrel",
            "office",
            json!({ "from": "Office Linux", "brand": "gitlab", "host": "other" }),
        );
        let mut app = app();
        let cx = list(
            &mut app,
            Given {
                pasted: Some(pasted),
                query: "unrelated query",
                chosen: vec!["gh:kestrel/office"],
                landing: Some("~/code/office"),
                ..Given::default()
            },
            &Heard::default(),
        );
        let painted = lines(cx);
        let row = button(cx, "Chosen kestrel/office").expect("the chosen row");
        assert!(words_in(&row, &painted).contains("~/code/office"));
        assert!(!painted.join(" ").contains("Office Linux"));
        assert_eq!(of_role(cx, Role::ListItem).len(), 1);
    }

    #[test]
    fn shows_each_of_several_chosen_as_chosen_and_the_one_alone_as_one_does() {
        let heard = Heard::default();
        let mut app = app();
        let cx = list(
            &mut app,
            Given {
                chosen: vec!["gh:kestrel/api", "gh:you/dotfiles"],
                ..Given::default()
            },
            &heard,
        );
        let pressed = |name: &str, cx: &mut VisualTestContext| {
            button(cx, name).expect("the row").node.toggled()
        };
        assert_eq!(pressed("Chosen kestrel/api", cx), Some(Toggled::True));
        assert_eq!(pressed("Chosen you/dotfiles", cx), Some(Toggled::True));
        assert_eq!(pressed("Clone kestrel/web", cx), Some(Toggled::False));
        let row = button(cx, "Chosen kestrel/api").unwrap();
        click(row.bounds.center(), cx);
        assert_eq!(*heard.chosen.borrow(), ["gh:kestrel/api"]);

        let mut app = crate::harness::app();
        let cx = list(
            &mut app,
            Given {
                chosen: vec!["gh:kestrel/web"],
                ..Given::default()
            },
            &Heard::default(),
        );
        let chosen: Vec<String> = rows(cx)
            .into_iter()
            .filter(|name| name.starts_with("Chosen "))
            .collect();
        assert_eq!(chosen, ["Chosen kestrel/web"]);
    }

    #[test]
    fn says_a_host_lists_only_what_it_was_given_with_where_it_reaches_more() {
        let limited = |by: &str, url: Value, owner: Value| json!({ "host": "github", "by": by, "url": url, "owner": owner });
        let url = json!("https://github.com/settings/installations");
        let said = |one: Vec<Value>| {
            let heard = Heard::default();
            let mut app = app();
            app.update(gpui_kit::base::init);
            let given = Given {
                limited: one,
                ..Given::default()
            };
            let cx = list(&mut app, given, &heard);
            let words = lines(cx).join(" ");
            let buttons: Vec<String> = of_role(cx, Role::Button)
                .iter()
                .filter_map(|node| node.node.label().map(str::to_string))
                .collect();
            if let Some(widen) = of_role(cx, Role::Button).iter().find(|node| {
                matches!(
                    node.node.label(),
                    Some("Give it more" | "Install it on more")
                )
            }) {
                click(widen.bounds.center(), cx);
                assert_eq!(*heard.widened.borrow(), ["github"]);
            }
            (words, buttons)
        };

        let (words, buttons) = said(vec![limited("token", url.clone(), Value::Null)]);
        assert!(words.contains("Only the repositories your GitHub token was given are listed."));
        assert!(buttons.iter().any(|one| one == "Give it more"));
        let (words, buttons) = said(vec![limited("app", url.clone(), Value::Null)]);
        assert!(words.contains("GitHub app is installed on"));
        assert!(buttons.iter().any(|one| one == "Install it on more"));
        // A token for one owner says whose.
        let (words, _) = said(vec![limited("token", url, json!("balazs"))]);
        assert!(words.contains("balazs’s repositories"));
        // Where it isn't known where it reaches more, it is said alone; a host not connected says nothing.
        let (words, buttons) = said(vec![
            limited("token", Value::Null, Value::Null),
            json!({ "host": "gitlab", "by": "token", "url": null, "owner": null }),
        ]);
        assert!(!buttons.iter().any(|one| one == "Give it more"));
        assert!(!words.contains("your GitLab token"));
    }
}
