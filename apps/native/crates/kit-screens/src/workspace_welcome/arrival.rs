//! The arrival: the mark coming up, "Welcome to runner-1", the ways in, and what the workspace has along the foot; an older
//! workspace has its update in place of the ways in.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme as _,
    control::{Pointer, focus_handle},
    css::{El, el},
    forced::{self, Forced, Kind},
    foundations::{
        HalftoneMark, Icon, IconName, ProjectInk, ProjectMark,
        project_mark::{tilted, tilted_width},
    },
    motion::{mix, reduced_motion},
    observe::Observe as _,
    primitives::Pressable,
    theme::colour,
};
use althar_tokens as tokens;
use althar_words::{NumOrStr, types::WorkspaceWelcomeText};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Bounds, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    base::{Transition, transition},
    canvas, div, fill, linear_color_stop, linear_gradient, point, px, relative, size,
};

use super::{
    FoundThere, NeedState, STYLES, WelcomeMark, WorkspaceDoor, WorkspaceWelcome, fix, letters,
};
use crate::update_workspace::{UpdateWorkspace, WorkspaceRelease, WorkspaceUpdateOffer};
use crate::whats_new::{listed, sub};

/// What the copy of the update's command is known by, among the needs'.
const UPDATE: &str = "update";

/// The line over an older workspace's update: that it's older, or, where no release would help yet, what's to come.
fn older_line(t: &WorkspaceWelcomeText, name: &str, update: &WorkspaceUpdateOffer) -> String {
    match update.release {
        Some(WorkspaceRelease::Unreleased) => t.unreleased.arrival(name),
        _ => t.older(name),
    }
}

/// Marks fanned over a door, spreading as it is reached for: `spread`, how far, from 0 to 1.
fn fan(marks: &[WelcomeMark], spread: f32, cx: &App) -> El {
    let shown = &marks[..marks.len().min(5)];
    let middle = (shown.len().max(1) - 1) as f32 / 2.;
    let whole = tilted_width(FANNED);
    let cards = shown.iter().enumerate().map(|(i, one)| {
        // `translateX(i × 24px) rotate(i × 7deg) translateY(i² × 2px)`, and further apart as it is reached for.
        let i = i as f32 - middle;
        let turn = i * mix(7., 11., spread);
        let down = i * i * mix(2., 4., spread) - mix(0., 6., spread);
        let (sin, cos) = turn.to_radians().sin_cos();
        div()
            .absolute()
            .left(relative(0.5))
            .top(relative(0.5))
            .ml(px(i * mix(24., 38., spread) - down * sin - whole / 2.))
            .mt(px(down * cos - whole / 2.))
            .size(px(whole))
            .child(tilted(&one.id, one.ink, FANNED, turn, cx))
    });
    el(&STYLES, "fan").tag("span").element(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .children(cards),
    )
}

/// How big a fanned mark is.
const FANNED: f32 = 42.;

/// `.art`'s ground: `radial-gradient(120% 90% at 50% 120%, var(--n-4), transparent 70%)`, which the engine doesn't draw,
/// as columns each fading up from its foot.
fn glow(cx: &App) -> impl IntoElement {
    let ink = colour(cx.theme().tokens.n_4);
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            // Columns on whole pixels, so no line shows between two.
            const COLUMNS: usize = 48;
            let edge = |column: usize| {
                (bounds.left() + bounds.size.width * (column as f32 / COLUMNS as f32)).round()
            };
            // How strong it is at a point of the box, across and down in shares of it.
            let at = |x: f32, y: f32| {
                let away = ((x - 0.5) / 1.2).hypot((y - 1.2) / 0.9);
                (1. - away / 0.7).clamp(0., 1.)
            };
            const ROWS: usize = 6;
            for column in 0..COLUMNS {
                let x = (column as f32 + 0.5) / COLUMNS as f32;
                for row in 0..ROWS {
                    // From the height it starts at, in the lower half.
                    let y = |row: usize| 0.5 + 0.5 * row as f32 / ROWS as f32;
                    let (top, foot) = (at(x, y(row)), at(x, y(row + 1)));
                    if foot == 0. {
                        continue;
                    }
                    let corner = point(
                        edge(column),
                        (bounds.top() + bounds.size.height * y(row)).round(),
                    );
                    let tall = (bounds.top() + bounds.size.height * y(row + 1)).round() - corner.y;
                    window.paint_quad(fill(
                        Bounds::new(corner, size(edge(column + 1) - edge(column), tall)),
                        linear_gradient(
                            180.,
                            linear_color_stop(ink.opacity(top), 0.),
                            linear_color_stop(ink.opacity(foot), 1.),
                        ),
                    ));
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn icon(name: IconName, size: f32) -> El {
    El::new().tag("svg").styling(Icon::new(name).size(size))
}

impl WorkspaceWelcome {
    pub(super) fn arrival(
        &self,
        copied: Option<&SharedString>,
        t: &WorkspaceWelcomeText,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let p = &self.props;
        let name = &p.name;
        let eyebrow = match &p.machine {
            None => p.at.clone(),
            Some(machine) => format!("{} · {}", p.at, machine.system).into(),
        };
        let focus = focus_handle(&sub(&self.id, "title"), window, cx);
        let title = el(&STYLES, "display")
            .class(&STYLES, "arrivalTitle")
            .tag("h1")
            .on(div()
                .id(sub(&self.id, "title"))
                .track_focus(&focus)
                .role(Role::Heading)
                .aria_level(1)
                .aria_label(t.welcome_workspace(name)))
            .observed()
            .child(
                el(&STYLES, "welcome")
                    .tag("span")
                    .text(t.welcome_to.clone()),
            )
            .child(letters(name));
        let line = match &p.update {
            None => t.arrival_line(name),
            Some(update) => older_line(t, name, update),
        };
        let head = el(&STYLES, "arrivalHead")
            .child(
                el(&STYLES, "mark")
                    .tag("svg")
                    .styling(HalftoneMark::new(sub(&self.id, "mark")).size(64.)),
            )
            .child(el(&STYLES, "eyebrow").tag("span").text(eyebrow))
            .child(title)
            .child(el(&STYLES, "arrivalLine").tag("p").text(line));
        let arrival = el(&STYLES, "arrival").child(head);
        if let Some(update) = &p.update {
            return arrival.element(self.updating(update, copied));
        }
        let behind = p.behind.as_ref().map(|behind| {
            el(&STYLES, "behind")
                .child(el(&STYLES, "behindLine").tag("p").text(t.behind(name)))
                .element(self.updating(behind, copied))
        });
        arrival
            .child(self.doors(t, window, cx))
            .when_some(self.strip(copied, t), El::child)
            .when_some(behind, El::child)
    }

    fn updating(
        &self,
        offer: &WorkspaceUpdateOffer,
        copied: Option<&SharedString>,
    ) -> UpdateWorkspace {
        let mut update = UpdateWorkspace::new(
            sub(&self.id, "update"),
            self.props.name.clone(),
            offer.clone(),
        )
        .copied(copied.is_some_and(|copied| copied == UPDATE));
        if let Some(on) = self.does.update.clone() {
            update = update.on_update(move |window, cx| on(window, cx));
        }
        if let Some(on) = self.does.cancel_update.clone() {
            update = update.on_cancel(move |window, cx| on(window, cx));
        }
        if let Some(on) = self.does.check_again.clone() {
            update = update.on_check_again(move |window, cx| on(window, cx));
        }
        let (copy, command) = (self.does.copy.clone(), offer.command.clone());
        update.on_copy(move |window, cx| copy(&UPDATE.into(), &command, window, cx))
    }

    /// What the workspace has, in a strip along the foot.
    fn strip(&self, copied: Option<&SharedString>, t: &WorkspaceWelcomeText) -> Option<El> {
        let needs: Vec<_> = (self.props.needs.iter().flatten())
            .filter(|need| need.state != NeedState::Connect || self.does.connect.is_some())
            .collect();
        if needs.is_empty() {
            return None;
        }
        let items = needs.into_iter().map(|need| {
            let id = ElementId::from((self.id.clone(), format!("strip-{}", need.id)));
            let item = listed(El::new(), id, "li")
                .attr("data-state", need.state_name())
                .child(need.mark(13.))
                .child(el(&STYLES, "stripName").tag("span").text(need.name.clone()));
            if need.ready() {
                return item.child(
                    el(&STYLES, "stripTick")
                        .tag("svg")
                        .styling(Icon::new(IconName::Check).size(12.)),
                );
            }
            let state = el(&STYLES, "stripState").tag("span");
            let item = item.child(match need.said(t) {
                Some(said) => state.text(said),
                None => state,
            });
            let fixed = fix(&self.id, &self.props.name, need, copied, &self.does, t);
            // `:has(button)`, which the engine doesn't read: what has a press keeps its own padding.
            match fixed {
                Some(fixed) => item.style("padding-right", "4px").element(fixed),
                None => item,
            }
        });
        Some(
            el(&STYLES, "strip")
                .tag("ul")
                .on(div()
                    .id(sub(&self.id, "strip"))
                    .role(Role::List)
                    .aria_label(t.ready_label(&self.props.name)))
                .observed()
                .children(items),
        )
    }

    /// The ways in, as doors, each drawn as what's behind it. Where this computer has no project on a host, or the workspace
    /// found no repositories, there's no door for it.
    fn doors(&self, t: &WorkspaceWelcomeText, window: &mut Window, cx: &mut App) -> El {
        let p = &self.props;
        let name = p.name.as_ref();
        // How far each door is reached for, eased as `.fanCard`'s transform is.
        let mut reached = |door: WorkspaceDoor| {
            let id = self.door_id(door);
            let focus = focus_handle(&id, window, cx);
            let over = Pointer::read(&id, &focus, Forced::default(), window, cx).hovered;
            let to = if over { 1. } else { 0. };
            if reduced_motion(cx) {
                return to;
            }
            let policy = Transition::new(tokens::MOVE).ease(|at| tokens::EASE_SLIDE.sample(at));
            transition((id, "fan"), to, policy, window, cx)
        };
        let spread = [WorkspaceDoor::Clone, WorkspaceDoor::Here].map(&mut reached);
        let clone = if p.repositories.is_empty() {
            el(&STYLES, "clone")
                .tag("span")
                .child(icon(IconName::Download, 22.))
        } else {
            fan(&p.repositories, spread[0], cx)
        };
        let mut doors = vec![(
            WorkspaceDoor::Clone,
            t.clone.title.clone(),
            t.clone.line.clone(),
            clone,
        )];
        if !p.here.is_empty() {
            doors.push((
                WorkspaceDoor::Here,
                t.here.title.clone(),
                t.here.line(name),
                fan(&p.here, spread[1], cx),
            ));
        }
        let (count, places): (_, &[SharedString]) = match &p.found {
            FoundThere::Looking => (None, &[]),
            FoundThere::Failed => (Some(NumOrStr::Str("failed")), &[]),
            FoundThere::At(places) => (Some(NumOrStr::Num(places.len() as f64)), places),
        };
        if p.found != FoundThere::At(Vec::new()) {
            let paths = places.iter().take(3).enumerate().map(|(i, place)| {
                el(&STYLES, "path")
                    .tag("span")
                    .style("--i", i.to_string())
                    .child(icon(IconName::Folder, 12.))
                    .text(place.clone())
            });
            doors.push((
                WorkspaceDoor::Folder,
                t.folder.title(name),
                t.folder.line(count, name),
                el(&STYLES, "paths").tag("span").children(paths),
            ));
        }
        let mark = ProjectMark::new(format!("{name}-new"), ProjectInk::Teal).size(48.);
        doors.push((
            WorkspaceDoor::Fresh,
            t.fresh.title.clone(),
            t.fresh.line(name),
            el(&STYLES, "blank")
                .tag("span")
                .child(
                    el(&STYLES, "blankPlus")
                        .tag("span")
                        .child(icon(IconName::Plus, 22.)),
                )
                .child(el(&STYLES, "blankMark").tag("span").element(mark)),
        ));
        let list = el(&STYLES, "doors")
            .tag("ul")
            .style("--doors", doors.len().to_string())
            .on(div()
                .id(sub(&self.id, "doors"))
                .role(Role::List)
                .aria_label(t.doors.clone()))
            .observed();
        let doors: Vec<_> = (doors.into_iter().enumerate())
            .map(|(i, (door, title, line, art))| {
                let id = ElementId::from((self.id.clone(), format!("way-{door:?}")));
                listed(El::new(), id, "li")
                    .style("--i", i.to_string())
                    .child(self.door(door, title, line, art, window, cx))
            })
            .collect();
        list.children(doors)
    }

    fn door_id(&self, door: WorkspaceDoor) -> ElementId {
        ElementId::from((self.id.clone(), format!("door-{door:?}")))
    }

    fn door(
        &self,
        door: WorkspaceDoor,
        title: String,
        line: String,
        art: El,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let id = self.door_id(door);
        let on = self.does.door.clone();
        let (root, pointer) = Pressable {
            on_click: Some(Rc::new(move |_, window, cx| on(door, window, cx))),
            description: Some(line.clone().into()),
            ..Pressable::new(
                id.clone(),
                title.clone().into(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        el(&STYLES, "door")
            .tag("button")
            .id(id)
            .pointer(pointer)
            .on(root)
            .finish(|door| door.observe().into_any_element())
            .child(
                el(&STYLES, "art")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .style("background", "var(--n-1)")
                    // The door's own corners, which clip nothing here.
                    .style("border-radius", "18px 18px 0 0")
                    .element(glow(cx))
                    .child(art),
            )
            .child(
                el(&STYLES, "doorText")
                    .tag("span")
                    .child(
                        el(&STYLES, "doorTitle").tag("span").text(title).child(
                            el(&STYLES, "doorArrow")
                                .tag("svg")
                                .styling(Icon::new(IconName::Arrow).size(14.)),
                        ),
                    )
                    .child(el(&STYLES, "doorLine").tag("span").text(line)),
            )
    }
}
