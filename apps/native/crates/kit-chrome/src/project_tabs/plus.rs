//! The buttons after the tabs, which keep their width where the tabs give way, and what a menu or a tooltip opens from.

use std::rc::Rc;

use althar_kit::{
    css::{El, el},
    forced::{self, Kind},
    foundations::{IconName, Logo, ProjectMark, keys::mod_key},
    observe::Observe as _,
    primitives::{Align, Menu, MenuGroup, MenuItem, MenuSeparator, Placement, Pressable, Tooltip},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, IntoElement, ParentElement as _, SharedString,
    StyleRefinement, Styled, Window,
};

use crate::{OnPress, chrome_button::ChromeButton};

use super::{OnProject, OnTab, ProjectTab, STYLES};

/// `<ChromeButton className={s.plus} />`, alone or as what a `Menu` opens from: the button keeps its width where the
/// tabs give way (`.plus`), inside what `hold` makes of it, which is laid out as the button is.
pub(super) fn plus(
    button: ChromeButton,
    hold: impl FnOnce(ChromeButton) -> AnyElement + 'static,
) -> El {
    el(&STYLES, "plus").tag("button").styling(Classed {
        class: StyleRefinement::default(),
        part: button,
        declared: |class: &StyleRefinement, style: &mut StyleRefinement| {
            style.flex_basis = class.flex_basis;
            style.flex_grow = class.flex_grow;
            style.flex_shrink = class.flex_shrink;
        },
        hold,
    })
}

/// A button of the kit given one of this module's classes (`className={s.plus}`, `className={s.close}`), drawn
/// inside what holds it.
///
/// The kit's buttons take a class from outside through `Styled` alone, and the box the engine makes of an element
/// with that one class says everything a `<button>` has (a block with no padding and no wash), which over the
/// button's own module would undo it: its glyph off its middle, its wash under the pointer gone. So only what the
/// class declares (`declared`, which names it) is handed on to the button.
pub(super) struct Classed<Part, Declared, Hold> {
    /// The class's box, as the engine dresses it.
    pub class: StyleRefinement,
    pub part: Part,
    /// Copies what the class declares from its box to the button's style.
    pub declared: Declared,
    pub hold: Hold,
}

impl<Part, Declared, Hold> Styled for Classed<Part, Declared, Hold> {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.class
    }
}

impl<
    Part: Styled + 'static,
    Declared: Fn(&StyleRefinement, &mut StyleRefinement) + 'static,
    Hold: FnOnce(Part) -> AnyElement + 'static,
> IntoElement for Classed<Part, Declared, Hold>
{
    type Element = AnyElement;

    fn into_element(mut self) -> AnyElement {
        (self.declared)(&self.class, self.part.style());
        (self.hold)(self.part)
    }
}

/// An `El` as what a tooltip opens from.
struct ElOpener(El);

impl althar_kit::primitives::Opener for ElOpener {
    fn opening(self, opening: althar_kit::primitives::Opening) -> (AnyElement, bool) {
        let _ = opening;
        (self.0.into_any_element(), true)
    }
}

/// A menu's trigger, which says what it opened as the web's `aria-expanded` does.
pub(crate) struct Trigger(pub(crate) ChromeButton);

impl althar_kit::primitives::Presses for Trigger {}

impl althar_kit::primitives::Opener for Trigger {
    fn opening(self, opening: althar_kit::primitives::Opening) -> (AnyElement, bool) {
        let button = match opening.expanded {
            Some(expanded) => self.0.expanded(expanded),
            None => self.0,
        };
        button.opening(opening)
    }
}

/// A project in a menu: its mark, and the arc while work runs there.
fn in_menu(
    tab: &ProjectTab,
    on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
) -> MenuItem {
    let id = tab.id.clone();
    let mark = ProjectMark::new(tab.seed.clone(), tab.ink)
        .size(15.)
        .running(tab.running);
    MenuItem::new(tab.name.clone())
        .lead(mark)
        .on_select(move |_, window, cx| on(id.clone(), window, cx))
}

/// The menu of every tab, where more are open than fit.
pub(super) fn every(id: ElementId, tabs: &[ProjectTab], on_select: Option<OnTab>) -> El {
    let t = words().kit.chrome.project_tabs;
    let items: Vec<MenuItem> = tabs
        .iter()
        .map(|tab| {
            let on = on_select.clone();
            in_menu(tab, move |id, window, cx| {
                if let Some(on) = &on {
                    on(Some(id), window, cx);
                }
            })
        })
        .collect();
    let button = ChromeButton::new((id.clone(), "button"), IconName::List, t.all).compact(true);
    plus(button, move |button| {
        let menu = Menu::new(id, Trigger(button), t.all)
            .align(Align::End)
            .width(260.);
        items.into_iter().fold(menu, Menu::child).into_any_element()
    })
}

/// The +, where there are other projects to open: a menu of them, then a new one.
pub(super) fn open_another(
    id: ElementId,
    others: &[ProjectTab],
    on_open: Option<OnProject>,
    on_new: Option<OnPress>,
) -> El {
    let t = words().kit.chrome.project_tabs;
    let group = others
        .iter()
        .fold(MenuGroup::new(t.others), |group, other| {
            let on = on_open.clone();
            group.child(in_menu(other, move |id, window, cx| {
                if let Some(on) = &on {
                    on(id, window, cx);
                }
            }))
        });
    let button = ChromeButton::new((id.clone(), "button"), IconName::Plus, t.open).compact(true);
    plus(button, move |button| {
        let mut menu = Menu::new(id, Trigger(button), t.open)
            .align(Align::Start)
            .width(260.)
            .child(group);
        if let Some(new) = on_new {
            menu = menu.child(MenuSeparator::new()).child(
                MenuItem::new(t.new_project)
                    .icon(IconName::Plus)
                    .kbd(mod_key("N"))
                    .on_select(move |_, window, cx| new(window, cx)),
            );
        }
        menu.into_any_element()
    })
}

/// The home's mark, which opens its tab again once it was closed.
pub(super) fn reopen_home(
    id: ElementId,
    said: SharedString,
    waits: Option<El>,
    reopen: OnPress,
    window: &mut Window,
    cx: &mut App,
) -> Tooltip {
    let (root, pointer) = Pressable {
        on_click: Some(Rc::new(
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| reopen(window, cx),
        )),
        ..Pressable::new(id.clone(), said, forced::take(Kind::new("button")))
    }
    .build(window, cx);
    let mut button = el(&STYLES, "reopenHome")
        .tag("button")
        .id(id.clone())
        .pointer(pointer)
        .on(root)
        .finish(|host| host.observe().into_any_element())
        .child(
            el(&STYLES, "logo")
                .tag("svg")
                .styling(Logo::new().size(15.)),
        );
    if let Some(waits) = waits {
        button = button.child(waits);
    }
    Tooltip::new(
        (id, "tip"),
        ElOpener(button),
        words().kit.chrome.project_tabs.home,
    )
    .placement(Placement::Below)
}
