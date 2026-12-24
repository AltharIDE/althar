//! `primitives/LinkButton`: a secondary action in running text or at the end of a line: Undo, Show all, Reopen.

use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement,
    RenderOnce, Rgba, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    aria::{Aria, AriaExt, HasPopup},
    css::{Module, el},
    forced::{self, Forced, Kind},
    observe::Observe,
    primitives::pressable::{ClickHandler, Pressable},
    slot::{Slottable, Slotted},
};

static STYLES: Module = Module::new("primitives/LinkButton/LinkButton.module.css");

/// What a story's JSON gives a link button, beside its words and its handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LinkButtonProps {
    /// Stays out of sight until its row is hovered or it takes focus from the keyboard.
    pub reveal: bool,
    pub disabled: bool,
}

/// A secondary action in running text or at the end of a line: `LinkButton::new("undo", "Undo")`. Its words are
/// underlined in a faint line that darkens to its words' colour on hover, and thickens while pressed.
///
/// One that reveals itself stays transparent until the row it sits in is hovered, or it takes focus from the
/// keyboard. The web reveals it under any hovered parent (`:hover > .reveal`); GPUI's parts can't read their parent's
/// hover, so the row names itself a group (`.group("row")`) and the link is told it ([`LinkButton::reveal_in`]).
#[derive(IntoElement)]
pub struct LinkButton {
    link: bool,
    id: ElementId,
    label: SharedString,
    props: LinkButtonProps,
    /// The group of the row whose hover reveals it.
    row: Option<SharedString>,
    on_click: Option<ClickHandler>,
    focus: Option<FocusHandle>,
    forced: Forced,
    /// What follows its words inside it, not underlined: a glyph, as a link's `children` after its text.
    trailing: Vec<AnyElement>,
    /// What comes before its words inside it, as a link's `children` before its text.
    leading: Vec<AnyElement>,
    /// The classes a consumer gives it, as a `className` does: over its own, as the cascade says.
    classes: Vec<(&'static Module, &'static str)>,
    /// Its name where it isn't its words (`aria-label`).
    name: Option<SharedString>,
    /// Its words' and its line's colours at rest, where the consumer's `className` sets them: hovered or pressed it
    /// still darkens, as the kit's `:hover` rule outranks a class.
    rest: Option<(Hsla, Hsla)>,
    /// `text-underline-offset`, where the consumer's `className` sets it.
    underline_offset: Option<f32>,
    /// What a part wrapping it puts on it ([`Slottable`]), and its own `aria-haspopup`, `aria-expanded` and
    /// description where it opens an overlay itself.
    slot: Slotted,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
    /// `aria-busy`, where what it started is still under way: said, and nothing else of it changes.
    busy: bool,
}

impl LinkButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> LinkButton {
        LinkButton {
            link: false,
            id: id.into(),
            label: label.into(),
            props: LinkButtonProps::default(),
            row: None,
            on_click: None,
            focus: None,
            forced: forced::take(Kind::new("button")),
            trailing: Vec::new(),
            leading: Vec::new(),
            classes: Vec::new(),
            name: None,
            rest: None,
            underline_offset: None,
            slot: Slotted::default(),
            style: StyleRefinement::default(),
            busy: false,
        }
    }

    /// `aria-busy`: what it started is still under way. Only said; the consumer leaves its press out meanwhile.
    pub fn busy(mut self, busy: bool) -> LinkButton {
        self.busy = busy;
        self
    }

    /// Everything a story's JSON gives it at once.
    pub fn props(mut self, props: LinkButtonProps) -> LinkButton {
        self.props = props;
        self
    }

    /// Hidden until it is hovered or takes focus from the keyboard.
    pub fn reveal(mut self, reveal: bool) -> LinkButton {
        self.props.reveal = reveal;
        self
    }

    /// Hidden until the row named `group` (`.group(group)`) is hovered, or it takes focus from the keyboard.
    pub fn reveal_in(mut self, group: impl Into<SharedString>) -> LinkButton {
        self.props.reveal = true;
        self.row = Some(group.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> LinkButton {
        self.props.disabled = disabled;
        self
    }

    /// What follows its words inside it, as more of its `children`: a glyph, which the underline under the words
    /// leaves out, as a text decoration does. The consumer lays the two out (`.flex().gap(…)`, as its `className`).
    pub fn trailing(mut self, child: impl IntoElement) -> LinkButton {
        self.trailing.push(child.into_any_element());
        self
    }

    /// What comes before its words inside it, as more of its `children`: a glyph.
    pub fn leading(mut self, child: impl IntoElement) -> LinkButton {
        self.leading.push(child.into_any_element());
        self
    }

    /// A class of a consumer's module, as a `className` it is given: what it sets is over the link's own, by the
    /// cascade (`button.choose`), its states too (`.choose[aria-expanded='true']`).
    pub fn class(mut self, module: &'static Module, class: &'static str) -> LinkButton {
        self.classes.push((module, class));
        self
    }

    /// Its name, where it isn't its words (`aria-label`).
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> LinkButton {
        self.name = Some(label.into());
        self
    }

    /// Its words' colour and its line's at rest, as a consumer's class sets `color` and `text-decoration-color`.
    pub fn rest(mut self, ink: Hsla, line: Hsla) -> LinkButton {
        self.rest = Some((ink, line));
        self
    }

    /// `text-underline-offset`: how far below the baseline its line is.
    pub fn underline_offset(mut self, offset: f32) -> LinkButton {
        self.underline_offset = Some(offset);
        self
    }

    /// `aria-haspopup`: it opens an overlay.
    pub fn has_popup(mut self, popup: HasPopup) -> LinkButton {
        self.slot.popup = Some(popup);
        self
    }

    /// `aria-expanded`: whether what it opens is open.
    pub fn expanded(mut self, expanded: bool) -> LinkButton {
        self.slot.expanded = Some(expanded);
        self
    }

    /// Its accessible description, as a `title` on it gives one (GPUI shows no tooltip of that kind).
    pub fn description(mut self, description: impl Into<SharedString>) -> LinkButton {
        self.slot.description = Some(description.into());
        self
    }

    /// It goes to an address, as an `<a>` looking as it does: read out as a link.
    pub fn link(mut self, link: bool) -> LinkButton {
        self.link = link;
        self
    }

    pub fn track_focus(mut self, focus: &FocusHandle) -> LinkButton {
        self.focus = Some(focus.clone());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> LinkButton {
        self.on_click = Some(std::rc::Rc::new(handler));
        self
    }
}

impl Styled for LinkButton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Put in a slot, as Radix's trigger props itself onto it: what the part says goes on its own root, and the part's
/// handlers are heard after its own.
impl Slottable for LinkButton {
    fn slotted(mut self, slotted: Slotted) -> (AnyElement, bool) {
        self.slot = slotted;
        let focusable = !self.props.disabled;
        (self.into_any_element(), focusable)
    }
}

impl RenderOnce for LinkButton {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.props.disabled |= crate::control::fieldset_disabled(cx);
        let id = self.id.clone();
        let slot = std::mem::take(&mut self.slot);
        let has_popup = slot.popup;
        let expanded = slot.expanded;
        let disabled = self.props.disabled;
        let (root, pointer) = Pressable {
            disabled,
            on_click: self.on_click,
            focus: self.focus,
            slot,
            ..Pressable::new(
                id.clone(),
                self.name.clone().unwrap_or_else(|| self.label.clone()),
                self.forced,
            )
        }
        .build(window, cx);
        let root = root.when(self.link, |root| root.role(gpui_kit::Role::Link));
        // `.reveal`: hidden until its row is hovered (`:hover > .reveal`, which the engine follows under a row with an
        // id) or it takes focus from the keyboard. A row that names itself a group reveals it too.
        let root = root.when_some(self.row.filter(|_| self.props.reveal), |root, row| {
            root.group_hover(row, |style| style.opacity(1.))
        });
        // The consumer's colours at rest, under the kit's `:hover` and `:active`: hovered it still darkens, and its
        // line takes its words' colour.
        let (hovered, held) = (pointer.hovered && !disabled, pointer.held && !disabled);
        let rest = self.rest.filter(|_| !disabled);
        let trailing = self.trailing;
        let leading = self.leading;
        el(&STYLES, "link")
            .tag("button")
            .when(self.props.reveal, |link| link.class(&STYLES, "reveal"))
            .when(self.busy, |link| link.attr("aria-busy", "true"))
            .map(|link| {
                self.classes
                    .iter()
                    .fold(link, |link, (module, class)| link.class(module, class))
            })
            // What a consumer's selector reads (`.choose[aria-expanded='true']`).
            .when_some(expanded, |link, on| {
                link.attr("aria-expanded", if on { "true" } else { "false" })
            })
            .id(id)
            .pointer(pointer)
            .disabled(disabled)
            .on(root)
            .finish(move |link| {
                link.aria(Aria {
                    disabled,
                    has_popup,
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .when_some(rest.filter(|_| !(hovered || held)), |link, (ink, _)| {
                link.style("color", css_colour(ink))
            })
            .when_some(rest.filter(|_| !hovered), |link, (_, line)| {
                link.style("text-decoration-color", css_colour(line))
            })
            .when_some(self.underline_offset, |link, offset| {
                link.style("text-underline-offset", format!("{offset}px"))
            })
            .refine(&self.style)
            .map(|link| {
                leading
                    .into_iter()
                    .fold(link, |link, child| link.element(child))
            })
            // One with no words of its own holds only its children: no empty line.
            .when(!self.label.is_empty(), |link| link.text(self.label.clone()))
            .map(|link| {
                trailing
                    .into_iter()
                    .fold(link, |link, child| link.element(child))
            })
    }
}

/// A colour as a style attribute writes it.
fn css_colour(colour: Hsla) -> String {
    let Rgba { r, g, b, a } = colour.into();
    format!(
        "rgba({}, {}, {}, {a})",
        (r * 255.).round(),
        (g * 255.).round(),
        (b * 255.).round()
    )
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui_kit::{IntoElement, Role};

    use super::LinkButton;
    use crate::primitives::harness::{Count, app, click, inside, nodes, open};

    /// `aria-busy` is only said: the web's link is still a button a press reaches, and its consumer leaves the press
    /// out while it is busy.
    #[test]
    fn busy_it_is_still_pressed() {
        let presses = Count::default();
        let pressed = presses.clone();
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            let pressed = pressed.clone();
            LinkButton::new("use", "Using it in every project…")
                .busy(true)
                .on_click(move |_, _, _| pressed.bump())
                .into_any_element()
        });
        click(inside(10., 6.), cx);
        assert_eq!(presses.get(), 1);
    }

    /// A link that shows more of a list says whether it shows all of it (`aria-expanded`).
    #[test]
    fn a_link_that_shows_more_says_whether_it_does() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            LinkButton::new("more", "Fewer folders")
                .expanded(true)
                .into_any_element()
        });
        let nodes = nodes(cx);
        let link = nodes
            .iter()
            .find(|node| node.node.role() == Role::Button)
            .expect("the link");
        assert_eq!(link.node.is_expanded(), Some(true));
    }
}
