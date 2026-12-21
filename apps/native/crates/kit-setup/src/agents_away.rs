//! `setup/AgentsAway`: the agents Althar runs that aren't on this computer, under those that are: a tile each, with
//! its one way in.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{Module, el},
    foundations::{BrandMark, Icon, IconName, RuntimeState, device::device},
    observe::Observe as _,
    primitives::{
        ActionButton, Align, Button, ButtonSize, Flush, Heading, HeadingLevel, Placement, Problem,
        ProblemSize, Spinner, SpinnerSize, Tooltip,
    },
};
use althar_words::{types::Pinned, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
};

use crate::runtimes::RuntimeEntry;

static STYLES: Module = Module::new("setup/AgentsAway/AgentsAway.module.css");

type ById = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// The agents not on this computer, a tile each with its one way in: a download, about so big, where Althar can
/// fetch it (where from, on its tooltip); else the agent's own instructions. Those Althar can fetch come first.
/// Nothing at all where none are away.
#[derive(IntoElement)]
pub struct AgentsAway {
    id: ElementId,
    /// The agents not on this computer: missing, or downloading.
    agents: Vec<RuntimeEntry>,
    on_install: Option<ById>,
    on_help: Option<ById>,
    style: StyleRefinement,
}

impl AgentsAway {
    pub fn new(id: impl Into<ElementId>, agents: Vec<RuntimeEntry>) -> AgentsAway {
        AgentsAway {
            id: id.into(),
            agents,
            on_install: None,
            on_help: None,
            style: StyleRefinement::default(),
        }
    }

    /// Downloads a missing agent Althar can fetch. Without it, no such button.
    pub fn on_install(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> AgentsAway {
        self.on_install = Some(Rc::new(on));
        self
    }

    /// Opens an agent's own instructions. Without it, no such link.
    pub fn on_help(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> AgentsAway {
        self.on_help = Some(Rc::new(on));
        self
    }
}

impl Styled for AgentsAway {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Whether Althar can fetch an agent that isn't on this computer, or is fetching it.
fn fetchable(r: &RuntimeEntry) -> bool {
    r.state == RuntimeState::Installing
        || (r.state == RuntimeState::Missing && r.download.is_some())
}

fn by_id(
    on: &ById,
    id: &SharedString,
) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
    let (on, id) = (on.clone(), id.clone());
    move |_, window, cx| on(&id, window, cx)
}

impl RenderOnce for AgentsAway {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = words().kit.setup.agents_away;
        let here = device().this;
        if self.agents.is_empty() {
            return gpui_kit::Empty.into_any_element();
        }
        let id = self.id;
        let (mut ordered, rest): (Vec<_>, Vec<_>) = self.agents.into_iter().partition(fetchable);
        ordered.extend(rest);
        let title = t.title(here);
        let mut tiles = el(&STYLES, "tiles")
            .tag("ul")
            .on(div()
                .id((id.clone(), "tiles"))
                .role(Role::List)
                .aria_label(t.label(here)))
            .observed();
        for r in ordered {
            let tile_id: ElementId = (id.clone(), r.id.clone()).into();
            let mark = match r.brand {
                Some(brand) => BrandMark::new(brand).size(16.).into_any_element(),
                None => Icon::new(IconName::Plug).size(15.).into_any_element(),
            };
            let way = way_of(&tile_id, &r, &self.on_install, &self.on_help);
            let failed = match (&r.state, &r.failed) {
                (RuntimeState::Missing, Some(failed)) => Some(failed.clone()),
                _ => None,
            };
            let mut tile = el(&STYLES, "tile")
                .tag("li")
                .on(div().id(tile_id.clone()).role(Role::ListItem))
                .observed()
                .child(el(&STYLES, "mark").tag("span").element(mark))
                .child(
                    el(&STYLES, "name")
                        .tag("span")
                        .attr("title", r.name.clone())
                        .text(r.name.clone()),
                )
                .child({
                    let mut span = el(&STYLES, "way").tag("span");
                    if let Some(way) = way {
                        span = span.element(way);
                    }
                    span
                });
            if let Some(failed) = failed {
                // `.failed` is the problem's own class on the web (`className`). The kit's `Problem` takes no class:
                // its place in the grid is this span's, and the class's `padding-bottom: 4px` is given to the
                // problem itself, so the alert is as tall as the web's.
                tile = tile.child(
                    el(&STYLES, "failed")
                        .tag("span")
                        .style("padding-bottom", "0")
                        .element(
                            Problem::new((tile_id.clone(), "problem"), failed)
                                .size(ProblemSize::Small)
                                .pb(gpui_kit::px(4.)),
                        ),
                );
            }
            tiles = tiles.child(tile);
        }
        {
            el(&STYLES, "away")
                .tag("section")
                .id(id.clone())
                .on(div()
                    .id(id.clone())
                    .role(Role::Region)
                    .aria_label(title.clone()))
                .observed()
                .refine(&self.style)
                .child(el(&STYLES, "title").tag("h2").styling(Heading::new(
                    (id, "title"),
                    HeadingLevel::H2,
                    title,
                )))
                .child(tiles)
                .into_any_element()
        }
    }
}

/// A tile's one way in: downloading, a download, or the agent's own instructions; nothing where it has none.
fn way_of(
    tile_id: &ElementId,
    r: &RuntimeEntry,
    on_install: &Option<ById>,
    on_help: &Option<ById>,
) -> Option<AnyElement> {
    let t = words().kit.setup.agents_away;
    if r.state == RuntimeState::Installing {
        return Some(
            el(&STYLES, "busy")
                .tag("output")
                .on(div().id((tile_id.clone(), "busy")).role(Role::Status))
                .finish(|busy| {
                    busy.aria(Aria {
                        live: Some(Live::Polite),
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
                })
                .element(Spinner::new((tile_id.clone(), "spinner")).size(SpinnerSize::Small))
                .text(t.downloading(r.download.as_deref().unwrap_or_default()))
                .into_any_element(),
        );
    }
    if r.state != RuntimeState::Missing {
        return None;
    }
    if let (Some(size), Some(on)) = (&r.download, on_install) {
        let failed = r.failed.is_some();
        let pinned = r.pinned.as_ref().map(|pinned| Pinned {
            from: &pinned.from,
            version: &pinned.version,
        });
        let mut button = Button::new(
            (tile_id.clone(), "download"),
            if failed {
                t.try_again.to_string()
            } else {
                size.to_string()
            },
        )
        .size(ButtonSize::Small)
        .aria_label(if failed {
            t.try_again_named(&r.name, size)
        } else {
            t.download_named(&r.name, size)
        })
        .on_click(by_id(on, &r.id));
        if !failed {
            button = button.icon(IconName::Download);
        }
        return Some(
            Tooltip::new(
                (tile_id.clone(), "from"),
                button,
                t.download_from(pinned.as_ref()),
            )
            .placement(Placement::Above)
            .align(Align::End)
            .into_any_element(),
        );
    }
    if let Some(on) = on_help
        && r.guide != Some(false)
    {
        return Some(
            ActionButton::new((tile_id.clone(), "help"), t.install)
                .icon(IconName::External)
                .flush(Flush::End)
                .aria_label(t.install_named(&r.name))
                .on_click(by_id(on, &r.id))
                .into_any_element(),
        );
    }
    None
}
