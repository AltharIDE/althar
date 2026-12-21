//! `setup/RepositoryMap`: where a project's repositories are, and where their work goes, as modules: the folders on
//! this device down the left, each a card with a round picture that opens the repository's own page, fanning into
//! the code hosts their work is pushed to on the right, each host at the middle of its own. Folders are grouped by
//! their host, so no two wires cross; those whose work stays here come last, with no wire. A host Althar isn't
//! connected to has its wires dashed and the way to connect it, or to sign in again, on its card. A folder being read
//! waits at the foot until its repositories are known. The cards are all one height, so the wires are drawn from
//! where they are, not measured.
//!
//! The wires are the web's `<svg>`, drawn as one picture ([`Picture`]). The lit wire's fade (`.litPath`'s opacity,
//! over `--fast`) and a wire's fade as its folder arrives (`.fresh`) aren't drawn: a wire is lit, or there, at once.

use std::{cell::Cell, collections::HashSet, rc::Rc};

use althar_kit::{
    ActiveTheme,
    control::focus_handle,
    css::{Module, el},
    forced::{self, Kind},
    foundations::{
        BrandMark, Icon, IconName,
        brands::Brand,
        device::device,
        picture::{Picture, css},
        vocabulary::{ChangeTarget, HostReach},
    },
    primitives::{
        Button, ButtonSize, ButtonVariant, Path, Pressable, Spinner, SpinnerSize, SpinnerTone,
        VisuallyHidden, spoken_path,
    },
    slot::Slotted,
    theme::colour,
};
use althar_words::{types::RepositoryMapText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/RepositoryMap/RepositoryMap.module.css");

/// Where a repository's work goes: the host, by its id among the hosts, and its path there.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MapRemote {
    pub host: SharedString,
    pub path: SharedString,
}

/// The fork a repository is: the repository it forks, on the same host, by its path there, where its changes go, and
/// whether its host says the person can push to the repository it forks.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapFork {
    pub upstream: SharedString,
    pub target: ChangeTarget,
    #[serde(default)]
    pub can_push: Option<bool>,
}

/// One of the project's repositories, as this device has it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapRepository {
    pub id: SharedString,
    pub name: SharedString,
    /// Where it is on this device, as the person reads it: ~/code/kestrel-app. Without it, it isn't on this device.
    #[serde(default, rename = "where")]
    pub place: Option<SharedString>,
    /// Without it, the work stays here.
    #[serde(default)]
    pub remote: Option<MapRemote>,
    #[serde(default)]
    pub fork: Option<MapFork>,
}

/// A code host the repositories' work goes to.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapHost {
    pub id: SharedString,
    /// GitHub; or a host Althar doesn't know, by its address.
    pub name: SharedString,
    #[serde(default)]
    pub brand: Option<Brand>,
    /// A company's own server, by its address, where the name alone would say the hosted service.
    #[serde(default)]
    pub instance: Option<SharedString>,
    pub reach: HostReach,
    /// Who Althar is signed in as there.
    #[serde(default)]
    pub account: Option<SharedString>,
}

/// A folder being read, before the repositories in it are known.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ReadingFolder {
    pub id: SharedString,
    pub name: SharedString,
    #[serde(rename = "where")]
    pub place: SharedString,
}

/// What a story's JSON gives the map beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepositoryMapProps {
    pub repositories: Vec<MapRepository>,
    pub hosts: Vec<MapHost>,
    /// Folders being read, waiting under the repositories.
    pub reading: Vec<ReadingFolder>,
    /// A repository whose card takes the focus as the map is drawn: the one whose page the person came back from.
    pub focused: Option<SharedString>,
}

/// A folder's card, and the gap under it.
const MODULE: f32 = 54.;
const GAP: f32 = 8.;
const ROW: f32 = MODULE + GAP;
/// A host's card, a little taller than a folder's.
const HOST: f32 = 64.;
/// The wires' width, between the two columns.
const WIRES: f32 = 104.;
/// How far in from the wires' ends their ends are drawn, so a dot isn't cut in half.
const END: f32 = 4.;

/// The kit's words, with this device named.
pub fn repository_map_text() -> RepositoryMapText {
    words().kit.setup.repository_map(device().this)
}

/// A host's words under its name: who Althar is there, or that it isn't.
fn reach_words(host: &MapHost, t: &RepositoryMapText) -> String {
    match host.reach {
        HostReach::Connected => t.reach.connected(host.account.as_deref()),
        HostReach::NotConnected => t.reach.not_connected.clone(),
        HostReach::SignInAgain => t.reach.sign_in_again.clone(),
        HostReach::Unknown => t.reach.unknown.clone(),
    }
}

/// Where a repository's work goes, in words, for those who can't see the wires.
pub fn goes_words(repository: &MapRepository, hosts: &[MapHost], t: &RepositoryMapText) -> String {
    let Some(remote) = &repository.remote else {
        return t.stays_here.clone();
    };
    let host = hosts
        .iter()
        .find(|host| host.id == remote.host)
        .map_or(remote.host.as_ref(), |host| host.name.as_ref());
    let Some(fork) = &repository.fork else {
        return t.goes(&remote.path, host);
    };
    let upstream_branches =
        fork.target == ChangeTarget::UpstreamBranch && fork.can_push != Some(false);
    t.fork_goes(
        if upstream_branches {
            &fork.upstream
        } else {
            &remote.path
        },
        if fork.target == ChangeTarget::Fork {
            &remote.path
        } else {
            &fork.upstream
        },
        host,
    )
}

/// Where each host's card sits: at the middle of its folders, and never over the one above it.
pub fn host_tops(wanted: &[f32]) -> Vec<f32> {
    let mut floor = 0.;
    wanted
        .iter()
        .map(|want| {
            let top = want.max(0.).max(floor);
            floor = top + HOST + GAP;
            top
        })
        .collect()
}

/// The middle of the card at `index`, from the map's top.
fn middle(index: usize) -> f32 {
    index as f32 * ROW + MODULE / 2.
}

/// How the map is laid out: its folders in the order drawn, each host that has some with where its card sits, and
/// the map's height.
pub struct Layout<'a> {
    pub ordered: Vec<&'a MapRepository>,
    pub groups: Vec<(&'a MapHost, Vec<&'a MapRepository>, f32)>,
    pub height: f32,
}

/// By the host each goes to, in the order the hosts come, so their wires don't cross; those that stay here last.
pub fn layout<'a>(
    repositories: &'a [MapRepository],
    hosts: &'a [MapHost],
    reading: usize,
) -> Layout<'a> {
    let groups: Vec<(&MapHost, Vec<&MapRepository>)> = hosts
        .iter()
        .filter_map(|host| {
            let theirs: Vec<&MapRepository> = repositories
                .iter()
                .filter(|repository| {
                    repository
                        .remote
                        .as_ref()
                        .is_some_and(|remote| remote.host == host.id)
                })
                .collect();
            (!theirs.is_empty()).then_some((host, theirs))
        })
        .collect();
    let placed: HashSet<&SharedString> = groups
        .iter()
        .flat_map(|(_, theirs)| theirs.iter().map(|one| &one.id))
        .collect();
    let ordered: Vec<&MapRepository> = groups
        .iter()
        .flat_map(|(_, theirs)| theirs.iter().copied())
        .chain(repositories.iter().filter(|one| !placed.contains(&one.id)))
        .collect();
    let at = |repository: &MapRepository| {
        ordered
            .iter()
            .position(|one| std::ptr::eq(*one, repository))
            .unwrap_or(0)
    };
    let wanted: Vec<f32> = groups
        .iter()
        .map(|(_, theirs)| {
            let sum: f32 = theirs.iter().map(|one| middle(at(one))).sum();
            sum / theirs.len() as f32 - HOST / 2.
        })
        .collect();
    let tops = host_tops(&wanted);
    let cards = ordered.len() + reading;
    let height = tops
        .iter()
        .map(|top| top + HOST)
        .fold((cards as f32 * ROW - GAP).max(0.), f32::max);
    let groups = groups
        .into_iter()
        .zip(tops)
        .map(|((host, theirs), top)| (host, theirs, top))
        .collect();
    Layout {
        ordered,
        groups,
        height,
    }
}

type Named = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// The cards on the map, and those that weren't on it before they last changed: they arrive, as a clone or a folder
/// added does.
#[derive(Default)]
struct OnMap {
    key: String,
    ids: HashSet<SharedString>,
    arrived: HashSet<SharedString>,
}

/// Where a project's repositories are, and where their work goes.
#[derive(IntoElement)]
pub struct RepositoryMap {
    id: ElementId,
    props: RepositoryMapProps,
    on_open: Option<Named>,
    on_connect: Option<Named>,
    style: StyleRefinement,
}

impl RepositoryMap {
    pub fn new(id: impl Into<ElementId>, props: RepositoryMapProps) -> RepositoryMap {
        RepositoryMap {
            id: id.into(),
            props,
            on_open: None,
            on_connect: None,
            style: StyleRefinement::default(),
        }
    }

    /// Opens a repository's own page. Without it, a folder's card is only said.
    pub fn on_open(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> RepositoryMap {
        self.on_open = Some(Rc::new(on));
        self
    }

    /// Connects a host, or signs in to it again. Without it, there is no way to here.
    pub fn on_connect(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> RepositoryMap {
        self.on_connect = Some(Rc::new(on));
        self
    }
}

impl Styled for RepositoryMap {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// An id under `id`.
fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

/// A number as a document writes it.
fn n(value: f32) -> String {
    format!("{value}")
}

impl RenderOnce for RepositoryMap {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = repository_map_text();
        let id = self.id;
        let RepositoryMapProps {
            repositories,
            hosts,
            reading,
            focused,
        } = &self.props;
        let Layout {
            ordered,
            groups,
            height,
        } = layout(repositories, hosts, reading.len());

        // The folder pointed at or focused, where it opens: its wire is lit, to its host.
        let lit = window.use_keyed_state((id.clone(), "lit"), cx, |_, _| None::<SharedString>);
        let pointed = lit.read(cx).clone();

        let shown: Vec<SharedString> = repositories
            .iter()
            .map(|one| one.id.clone())
            .chain(reading.iter().map(|one| one.id.clone()))
            .collect();
        let key = shown.join("\n");
        let on_map = window.use_keyed_state((id.clone(), "on-map"), cx, |_, _| OnMap {
            key: key.clone(),
            ids: shown.iter().cloned().collect(),
            arrived: HashSet::new(),
        });
        if on_map.read(cx).key != key {
            on_map.update(cx, |on_map, _| {
                let arrived = shown
                    .iter()
                    .filter(|id| !on_map.ids.contains(*id))
                    .cloned()
                    .collect();
                *on_map = OnMap {
                    key: key.clone(),
                    ids: shown.iter().cloned().collect(),
                    arrived,
                };
            });
        }
        let arrived = on_map.read(cx).arrived.clone();

        // Back from a repository's page, its card has the focus again.
        let was_focused =
            window.use_keyed_state((id.clone(), "focused"), cx, |_, _| None::<SharedString>);
        if *was_focused.read(cx) != *focused {
            was_focused.update(cx, |was, _| *was = focused.clone());
            if let Some(focused) = focused
                && self.on_open.is_some()
            {
                focus_handle(&sub(&id, format!("open-{focused}")), window, cx).focus(window, cx);
            }
        }

        let theme = cx.theme().tokens;
        let mut lit_now = None;
        let slots: Vec<_> = ordered
            .iter()
            .map(|repository| {
                let goes = goes_words(repository, hosts, &t);
                // How many of its path's folders gave way, which its name says as the web's does.
                let out = window
                    .use_keyed_state(sub(&id, format!("out-{}", repository.id)), cx, |_, _| {
                        Rc::new(Cell::new(0_usize))
                    })
                    .read(cx)
                    .clone();
                let line = match &repository.place {
                    None => el(&STYLES, "line away")
                        .tag("span")
                        .text(t.elsewhere.clone()),
                    Some(place) => el(&STYLES, "line").tag("span").element(
                        Path::new(sub(&id, format!("path-{}", repository.id)), place.clone())
                            .telling(out.clone()),
                    ),
                };
                let inner = |module: althar_kit::css::El| {
                    module
                        .child(
                            el(&STYLES, "disc")
                                .tag("span")
                                .element(Icon::new(IconName::Folder).size(14.)),
                        )
                        .child(
                            el(&STYLES, "words")
                                .tag("span")
                                .child(
                                    el(&STYLES, "name")
                                        .tag("span")
                                        .text(repository.name.clone()),
                                )
                                .child(line),
                        )
                };
                let module = match &self.on_open {
                    None => inner(el(&STYLES, "module")),
                    Some(on_open) => {
                        let open_id = sub(&id, format!("open-{}", repository.id));
                        let name = format!(
                            "{} {}",
                            repository.name,
                            match &repository.place {
                                None => t.elsewhere.clone(),
                                Some(place) => spoken_path(place, out.get()),
                            }
                        );
                        let focus = focus_handle(&open_id, window, cx);
                        let (on_open, opened) = (on_open.clone(), repository.id.clone());
                        let (lit, hovered) = (lit.clone(), repository.id.clone());
                        let over = pointed.as_ref() == Some(&repository.id);
                        if over || focus.is_focused(window) {
                            lit_now = Some(repository.id.clone());
                        }
                        let (root, pointer) = Pressable {
                            on_click: Some(Rc::new(move |_, window, cx| {
                                on_open(&opened, window, cx)
                            })),
                            description: Some(goes.clone().into()),
                            focus: Some(focus),
                            slot: Slotted {
                                on_hover: Some(Rc::new(move |over: &bool, window, cx| {
                                    let to = over.then(|| hovered.clone());
                                    lit.update(cx, |lit, _| {
                                        if *over || lit.as_ref() == Some(&hovered) {
                                            *lit = to;
                                        }
                                    });
                                    window.refresh();
                                })),
                                ..Slotted::default()
                            },
                            ..Pressable::new(
                                open_id.clone(),
                                name.into(),
                                forced::take(Kind::new("button")),
                            )
                        }
                        .build(window, cx);
                        inner(
                            el(&STYLES, "module opens")
                                .tag("button")
                                .attr("data-repository", repository.id.clone())
                                .id(open_id)
                                .pointer(pointer)
                                .on(root)
                                .observed(),
                        )
                        .child(
                            el(&STYLES, "go")
                                .tag("svg")
                                .styling(Icon::new(IconName::Chevron).size(12.)),
                        )
                    }
                };
                el(
                    &STYLES,
                    if arrived.contains(&repository.id) {
                        "slot arrives"
                    } else {
                        "slot"
                    },
                )
                .tag("li")
                .on(div()
                    .id(sub(&id, format!("slot-{}", repository.id)))
                    .role(Role::ListItem))
                .observed()
                .child(module)
                // What the wires draw, said: where its work goes.
                .element(VisuallyHidden::new(goes))
            })
            .collect();
        let waiting = reading.iter().map(|folder| {
            el(
                &STYLES,
                if arrived.contains(&folder.id) {
                    "slot arrives"
                } else {
                    "slot"
                },
            )
            .tag("li")
            .attr("aria-busy", "true")
            .on(div()
                .id(sub(&id, format!("slot-{}", folder.id)))
                .role(Role::ListItem))
            .observed()
            .child(
                el(&STYLES, "module reading")
                    .child(
                        el(&STYLES, "disc").tag("span").element(
                            Spinner::new(sub(&id, format!("reading-{}", folder.id)))
                                .size(SpinnerSize::Small)
                                .tone(SpinnerTone::OnFill),
                        ),
                    )
                    .child(
                        el(&STYLES, "words")
                            .tag("span")
                            .child(el(&STYLES, "name").tag("span").text(folder.name.clone()))
                            .child(el(&STYLES, "line").tag("span").element(Path::new(
                                sub(&id, format!("path-{}", folder.id)),
                                folder.place.clone(),
                            ))),
                    )
                    .child(
                        el(&STYLES, "readingNote")
                            .tag("span")
                            .text(t.reading.clone()),
                    ),
            )
        });

        // The wires, as the web's `<svg>` draws them.
        let wires = (!groups.is_empty()).then(|| {
            let (live, faint) = (css(colour(theme.wire_live)), css(colour(theme.wire)));
            let (paper, ink) = (css(colour(theme.paper)), css(colour(theme.t_2)));
            let mut doc = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#,
                w = n(WIRES),
                h = n(height),
            );
            for (host, theirs, top) in &groups {
                let to = top + HOST / 2.;
                let dashed = host.reach != HostReach::Connected;
                let stroke = if dashed { &faint } else { &live };
                for repository in theirs {
                    let index = ordered
                        .iter()
                        .position(|one| std::ptr::eq(*one, *repository))
                        .unwrap_or(0);
                    let from = middle(index);
                    let d = format!(
                        "M {} {} C {} {}, {} {}, {} {}",
                        n(END),
                        n(from),
                        n(WIRES / 2.),
                        n(from),
                        n(WIRES / 2.),
                        n(to),
                        n(WIRES - END),
                        n(to)
                    );
                    doc.push_str(&format!(
                        r#"<path d="{d}" fill="none" stroke="{stroke}" stroke-width="1.25"{dash}/>"#,
                        dash = if dashed { r#" stroke-dasharray="4 4""# } else { "" },
                    ));
                    if lit_now.as_ref() == Some(&repository.id) {
                        doc.push_str(&format!(
                            r#"<path d="{d}" fill="none" stroke="{ink}" stroke-width="1.25"/>"#
                        ));
                    }
                    doc.push_str(&format!(
                        r#"<circle cx="{}" cy="{}" r="3" fill="{paper}" stroke="{stroke}" stroke-width="1.5"/>"#,
                        n(END),
                        n(from),
                    ));
                }
            }
            for (host, _, top) in &groups {
                let stroke = if host.reach != HostReach::Connected {
                    &faint
                } else {
                    &live
                };
                doc.push_str(&format!(
                    r#"<circle cx="{}" cy="{}" r="3" fill="{stroke}" stroke="{stroke}" stroke-width="1.5"/>"#,
                    n(WIRES - END),
                    n(top + HOST / 2.),
                ));
            }
            doc.push_str("</svg>");
            el(&STYLES, "wires")
                .tag("svg")
                .style("width", format!("{}px", n(WIRES)))
                .style("height", format!("{}px", n(height)))
                .element(Picture::new(doc))
        });
        let there = (!groups.is_empty()).then(|| {
            el(&STYLES, "there").children(groups.iter().map(|(host, _, top)| {
                let away = matches!(host.reach, HostReach::NotConnected | HostReach::SignInAgain);
                let again = host.reach == HostReach::SignInAgain;
                let host_id = sub(&id, format!("host-{}", host.id));
                el(&STYLES, "host")
                    .tag("section")
                    .style("top", format!("{}px", n(*top)))
                    .on(div()
                        .id(host_id.clone())
                        .role(Role::Region)
                        .aria_label(host.name.clone()))
                    .observed()
                    .child(
                        el(&STYLES, "hostDisc")
                            .tag("span")
                            .element(match host.brand {
                                None => Icon::new(IconName::Globe).size(16.).into_any_element(),
                                Some(brand) => BrandMark::new(brand).size(18.).into_any_element(),
                            }),
                    )
                    .child(
                        el(&STYLES, "words")
                            .tag("span")
                            .child(
                                el(&STYLES, "name")
                                    .tag("span")
                                    .child(
                                        althar_kit::css::El::new()
                                            .tag("span")
                                            .text(host.name.clone()),
                                    )
                                    .when_some(host.instance.clone(), |name, instance| {
                                        name.child(
                                            el(&STYLES, "instance").tag("span").text(instance),
                                        )
                                    }),
                            )
                            .child(
                                el(&STYLES, if again { "reach yours" } else { "reach" })
                                    .tag("span")
                                    .text(reach_words(host, &t)),
                            ),
                    )
                    .when_some(
                        self.on_connect.clone().filter(|_| away),
                        |card, on_connect| {
                            let connected = host.id.clone();
                            // Signing in again waits on the person, in violet, as it does everywhere; connecting one is
                            // theirs to choose.
                            card.element(
                                Button::new(
                                    sub(&host_id, "connect"),
                                    if again {
                                        t.sign_in_again.clone()
                                    } else {
                                        t.connect.clone()
                                    },
                                )
                                .size(ButtonSize::Small)
                                .variant(if again {
                                    ButtonVariant::Signal
                                } else {
                                    ButtonVariant::Quiet
                                })
                                .aria_label(if again {
                                    t.sign_in_again_label(&host.name)
                                } else {
                                    t.connect_label(&host.name)
                                })
                                .on_click(move |_, window, cx| on_connect(&connected, window, cx)),
                            )
                        },
                    )
            }))
        });

        el(
            &STYLES,
            if groups.is_empty() {
                "map alone"
            } else {
                "map"
            },
        )
        .style("height", format!("{}px", n(height)))
        .on(div().id(id.clone()))
        .refine(&self.style)
        .child(
            el(&STYLES, "here")
                .tag("ul")
                .on(div()
                    .id(sub(&id, "here"))
                    .role(Role::List)
                    .aria_label(t.here.clone()))
                .observed()
                .children(slots)
                .children(waiting),
        )
        .children(wires)
        .children(there)
    }
}
