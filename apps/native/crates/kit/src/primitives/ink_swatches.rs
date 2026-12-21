//! `primitives/InkSwatches`: the inks a project's mark can be drawn in, as a row of swatches, the chosen one ringed.

use std::rc::Rc;

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, KeyUpEvent, ParentElement, Refineable, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, accesskit, div,
    prelude::FluentBuilder as _, px,
};

use crate::{
    ActiveTheme,
    control::{Pointer, eased_number, focus_handle, focus_ring},
    forced::{self, Kind},
    foundations::ProjectInk,
    motion::scaled,
    observe::Observe as _,
    primitives::{
        Tooltip,
        handlers::{Make, On},
        overlay::{OpenWith, Opening},
        roving::{Orientation, Roving},
    },
    theme::colour,
};

/// A swatch's corners.
const RADIUS: f32 = 5.;

/// Called with the ink chosen.
type ChangeHandler = Rc<dyn Fn(ProjectInk, &mut Window, &mut App)>;

/// The project inks as swatches, the chosen one ringed. An ink another project has says whose when pointed at, and can
/// still be chosen. A radio group, as Radix's: one stop in the tab order, the arrows move and choose, round from the
/// last to the first.
#[derive(IntoElement)]
pub struct InkSwatches {
    id: ElementId,
    value: ProjectInk,
    on_change: Option<ChangeHandler>,
    inks: Vec<ProjectInk>,
    /// Which other project has each ink, by its name.
    taken: Vec<(ProjectInk, SharedString)>,
    label: Option<SharedString>,
    style: StyleRefinement,
}

impl InkSwatches {
    pub fn new(id: impl Into<ElementId>, value: ProjectInk) -> InkSwatches {
        InkSwatches {
            id: id.into(),
            value,
            on_change: None,
            inks: ProjectInk::ALL.to_vec(),
            taken: Vec::new(),
            label: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn on_change(
        mut self,
        on: impl Fn(ProjectInk, &mut Window, &mut App) + 'static,
    ) -> InkSwatches {
        self.on_change = Some(Rc::new(on));
        self
    }

    /// The inks offered, in order; every one unless given.
    pub fn inks(mut self, inks: impl IntoIterator<Item = ProjectInk>) -> InkSwatches {
        self.inks = inks.into_iter().collect();
        self
    }

    /// Which other project has each ink, by its name.
    pub fn taken(
        mut self,
        taken: impl IntoIterator<Item = (ProjectInk, SharedString)>,
    ) -> InkSwatches {
        self.taken = taken.into_iter().collect();
        self
    }

    /// What the group is called, in place of the words' "Colour".
    pub fn label(mut self, label: impl Into<SharedString>) -> InkSwatches {
        self.label = Some(label.into());
        self
    }
}

impl Styled for InkSwatches {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// An ink's name, as the words have it.
pub fn ink_name(ink: ProjectInk) -> &'static str {
    let inks = &althar_words::words().kit.primitives.ink_swatches.inks;
    match ink {
        ProjectInk::Clay => inks.clay,
        ProjectInk::Ochre => inks.ochre,
        ProjectInk::Sand => inks.sand,
        ProjectInk::Olive => inks.olive,
        ProjectInk::Moss => inks.moss,
        ProjectInk::Teal => inks.teal,
        ProjectInk::Slate => inks.slate,
        ProjectInk::Indigo => inks.indigo,
        ProjectInk::Plum => inks.plum,
        ProjectInk::Rose => inks.rose,
        ProjectInk::Brick => inks.brick,
        ProjectInk::Umber => inks.umber,
    }
}

/// `var(--project-<ink>)`: the ink as the theme draws a swatch of it.
fn swatch_colour(ink: ProjectInk, theme: &tokens::Theme) -> tokens::Rgba {
    match ink {
        ProjectInk::Clay => theme.project_clay,
        ProjectInk::Ochre => theme.project_ochre,
        ProjectInk::Sand => theme.project_sand,
        ProjectInk::Olive => theme.project_olive,
        ProjectInk::Moss => theme.project_moss,
        ProjectInk::Teal => theme.project_teal,
        ProjectInk::Slate => theme.project_slate,
        ProjectInk::Indigo => theme.project_indigo,
        ProjectInk::Plum => theme.project_plum,
        ProjectInk::Rose => theme.project_rose,
        ProjectInk::Brick => theme.project_brick,
        ProjectInk::Umber => theme.project_umber,
    }
}

impl RenderOnce for InkSwatches {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let words = &althar_words::words().kit.primitives.ink_swatches;
        let id = self.id.clone();
        let inks = Rc::new(self.inks);
        let focuses: Vec<FocusHandle> = inks
            .iter()
            .map(|ink| focus_handle(&(id.clone(), ink.as_str()).into(), window, cx))
            .collect();
        let checked = inks.iter().position(|ink| *ink == self.value);
        // One stop in the tab order: the chosen one, or the first.
        let stop = checked.unwrap_or(0);
        // The one chosen as the arrows reached it, which Radix chooses by clicking it: the click shuts the tip its
        // focus opened, and it stays shut while that focus stays.
        let arrowed = window.use_keyed_state((id.clone(), "arrowed"), cx, |_, _| None::<usize>);
        if let Some(index) = *arrowed.read(cx)
            && !focuses[index].is_focused(window)
        {
            arrowed.update(cx, |arrowed, _| *arrowed = None);
        }
        let choose: On<usize> = {
            let (inks, on_change, value) = (inks.clone(), self.on_change.clone(), self.value);
            let arrowed = arrowed.clone();
            Rc::new(move |index, window, cx| {
                arrowed.update(cx, |arrowed, _| *arrowed = Some(index));
                let ink = inks[index];
                if ink == value {
                    return;
                }
                if let Some(on_change) = &on_change {
                    on_change(ink, window, cx);
                }
                window.refresh();
            })
        };
        let group = Roving {
            focuses: focuses.clone(),
            enabled: (0..inks.len()).collect(),
            choose,
            orientation: Orientation::Horizontal,
        };

        let shut = *arrowed.read(cx);
        let swatches: Vec<AnyElement> = inks
            .iter()
            .enumerate()
            .map(|(index, ink)| {
                let ink = *ink;
                let name: SharedString = match self.taken.iter().find(|(taken, _)| *taken == ink) {
                    Some((_, whose)) => words.whose(ink_name(ink), whose).into(),
                    None => ink_name(ink).into(),
                };
                let swatch = Swatch {
                    id: (id.clone(), ink.as_str()).into(),
                    index,
                    ink,
                    name: name.clone(),
                    focus: focuses[index].clone(),
                    checked: checked == Some(index),
                    tab_stop: stop == index,
                    group: group.clone(),
                };
                let opener = OpenWith(Box::new(move |opening: Opening| {
                    (
                        Made(Box::new(move |window, cx| swatch.make(opening, window, cx)))
                            .into_any_element(),
                        true,
                    )
                }));
                Tooltip::new((id.clone(), format!("tip-{}", ink.as_str())), opener, name)
                    .focus(&focuses[index])
                    .shut(shut == Some(index))
                    .into_any_element()
            })
            .collect();

        let label: SharedString = self.label.unwrap_or_else(|| words.label.into());
        let mut row = div()
            .id(id)
            .role(Role::RadioGroup)
            .aria_label(label)
            .flex()
            .flex_wrap()
            .gap(px(7.))
            .py(px(2.))
            .children(swatches);
        row.style().refine(&self.style);
        row.observe()
    }
}

/// One swatch, as it is made.
struct Swatch {
    id: ElementId,
    index: usize,
    ink: ProjectInk,
    name: SharedString,
    focus: FocusHandle,
    checked: bool,
    tab_stop: bool,
    group: Roving,
}

impl Swatch {
    fn make(self, opening: Opening, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = cx.theme().tokens;
        let (id, index) = (self.id, self.index);
        let forced = forced::take(Kind::new("button").role("radio").attr(
            "aria-checked",
            match self.checked {
                true => "true",
                false => "false",
            },
        ));
        let pointer = Pointer::read(&id, &self.focus, forced, window, cx);
        let reduced = cx.reduce_motion();
        // `:hover { scale(1.08) }`, `:active { scale(0.96) }`, over `--fast`; none with less motion.
        let scale = eased_number(
            (id.clone(), "scale"),
            match (reduced, pointer.held, pointer.hovered) {
                (true, _, _) => 1.,
                (false, true, _) => 0.96,
                (false, false, true) => 1.08,
                (false, false, false) => 1.,
            },
            window,
            cx,
        );
        // `[aria-checked='true'] { box-shadow: 0 0 0 2px var(--n-1), 0 0 0 3.5px var(--t-1) }`, from none: each
        // shadow grows from nothing and transparent. Drawn as rings under the swatch, whose corners grow with them as
        // Chromium rounds a spread shadow's, which GPUI's shadows don't.
        let ring = eased_number(
            (id.clone(), "ring"),
            if self.checked { 1. } else { 0. },
            window,
            cx,
        );
        let rings = [(3.5, theme.t_1), (2., theme.n_1)].map(|(width, ink)| {
            let width = width * ring;
            div()
                .absolute()
                .top(px(-width))
                .left(px(-width))
                .right(px(-width))
                .bottom(px(-width))
                .rounded(px(RADIUS + width))
                .bg(colour(ink).opacity(ring))
        });
        let handle = self.focus.clone().tab_stop(self.tab_stop);
        let part = div()
            .id(id.clone())
            .role(Role::RadioButton)
            .aria_label(self.name)
            .aria_toggled(match self.checked {
                true => accesskit::Toggled::True,
                false => accesskit::Toggled::False,
            })
            .when_some(opening.description, |part, description| {
                part.aria_description(description)
            })
            .track_focus(&handle)
            .relative()
            .flex_none()
            .size(px(18.))
            .cursor_pointer()
            .when(ring > 0., |part| part.children(rings))
            .child(
                div()
                    .absolute()
                    .size_full()
                    .rounded(px(RADIUS))
                    .bg(colour(swatch_colour(self.ink, theme))),
            )
            // `outline-offset: 4px`: the ring goes round the chosen ink's own, never through it.
            .when(pointer.focus_visible, |part| {
                part.child(focus_ring(RADIUS, 4., cx))
            });
        let (click, key, space) = (self.group.clone(), self.group.clone(), self.group);
        let part = Pointer::track(&id, part, window, cx)
            .on_click(move |event: &ClickEvent, window, cx| {
                if !matches!(event, ClickEvent::Keyboard(_)) {
                    (click.choose)(index, window, cx);
                }
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| key.key(index, event, window, cx))
            .on_key_up(move |event: &KeyUpEvent, window, cx| {
                let key = &event.keystroke;
                if key.key == "space" && !key.modifiers.modified() {
                    (space.choose)(index, window, cx);
                    window.prevent_default();
                }
            })
            .observe();
        scaled(part, scale).into_any_element()
    }
}

/// A part made as it is laid out, once the tooltip round it has said what it needs to.
#[derive(IntoElement)]
struct Made(Make);

impl RenderOnce for Made {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.0)(window, cx)
    }
}

#[cfg(test)]
mod tests {
    use crate::foundations::ProjectInk;

    use super::ink_name;

    #[test]
    fn every_ink_has_its_name() {
        let names: Vec<&str> = ProjectInk::ALL.iter().map(|ink| ink_name(*ink)).collect();
        assert_eq!(names[0], "Clay");
        assert_eq!(names.len(), 12);
        assert!(names.iter().all(|name| !name.is_empty()));
    }
}

#[cfg(all(test, feature = "test-support"))]
mod plays {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{IntoElement, SharedString, VisualTestContext, accesskit};

    use super::InkSwatches;
    use crate::{
        foundations::ProjectInk,
        primitives::harness::{app, click, keys, nodes, open},
    };

    /// The inks the other projects have, as the stories' window with four of them says.
    fn taken() -> Vec<(ProjectInk, SharedString)> {
        vec![
            (ProjectInk::Teal, "Kestrel".into()),
            (ProjectInk::Clay, "Halyard".into()),
            (ProjectInk::Moss, "Tessera".into()),
            (ProjectInk::Ochre, "Ferrous".into()),
        ]
    }

    fn drawn(
        initial: ProjectInk,
        app: &mut gpui_kit::TestAppContext,
    ) -> (Rc<Cell<ProjectInk>>, &mut VisualTestContext) {
        let ink = Rc::new(Cell::new(initial));
        let chosen = ink.clone();
        let cx = open(app, move |_, _| {
            let chosen = chosen.clone();
            InkSwatches::new("inks", chosen.get())
                .taken(taken())
                .on_change(move |ink, _, _| chosen.set(ink))
                .into_any_element()
        });
        (ink, cx)
    }

    fn radio(name: &str, cx: &mut VisualTestContext) -> (gpui_kit::Point<gpui_kit::Pixels>, bool) {
        let node = nodes(cx)
            .into_iter()
            .find(|node| {
                node.node.role() == accesskit::Role::RadioButton && node.node.label() == Some(name)
            })
            .unwrap_or_else(|| panic!("a swatch named {name}"));
        (
            node.bounds.center(),
            node.node.toggled() == Some(accesskit::Toggled::True),
        )
    }

    /// `Choosing`: a press chooses; another project's ink can still be chosen, and says whose it is.
    #[test]
    fn a_press_chooses_even_anothers_ink() {
        let mut app = app();
        let (ink, cx) = drawn(ProjectInk::Rose, &mut app);
        assert!(radio("Rose", cx).1);
        click(radio("Teal, Kestrel’s", cx).0, cx);
        assert_eq!(ink.get(), ProjectInk::Teal);
        assert!(radio("Teal, Kestrel’s", cx).1);
        assert!(nodes(cx).iter().any(|node| {
            node.node.role() == accesskit::Role::RadioGroup && node.node.label() == Some("Colour")
        }));
    }

    /// `ChoosingByKeyboard`: on the chosen one, the arrows choose the next, round from the last.
    #[test]
    fn the_arrows_choose_round_from_the_last() {
        let mut app = app();
        let (ink, cx) = drawn(ProjectInk::Umber, &mut app);
        // The harness binds no Tab: focus comes from a press on the chosen one, which chooses nothing new.
        click(radio("Umber", cx).0, cx);
        assert_eq!(ink.get(), ProjectInk::Umber);
        keys("right", cx);
        assert_eq!(ink.get(), ProjectInk::Clay);
        assert!(radio("Clay, Halyard’s", cx).1);
        keys("left", cx);
        assert_eq!(ink.get(), ProjectInk::Umber);
    }

    /// The arrows choose as Radix's do, by a click on the one they reach: its tip, which its focus opens, shuts.
    #[test]
    fn a_swatch_the_arrows_choose_shows_no_tip() {
        let mut app = app();
        let (_, cx) = drawn(ProjectInk::Umber, &mut app);
        click(radio("Umber", cx).0, cx);
        keys("right", cx);
        crate::primitives::harness::after(std::time::Duration::from_millis(400), cx);
        assert!(
            !nodes(cx)
                .iter()
                .any(|node| node.node.role() == accesskit::Role::Tooltip)
        );
    }
}
