//! The rows every section of settings stands on: [`SettingList`], [`SettingGroup`], [`SettingRow`] and
//! [`SettingSwitch`] (`Preferences.tsx`, `Preferences.module.css`).
//!
//! Each has two forms on the web: on a settings page (`useInSettingsPage()`, drawn with SettingParts' classes and its
//! ⓘ) and elsewhere, ruled between in the frame it is given. The form drawn here is the one elsewhere; the page's form
//! waits on SettingParts (`setting_parts`: `InSettingsPage`, `SettingInfo`, `cutNote`), which the other half of setup
//! ports.
//!
//! CSS rules some rows by what comes before them (`.row + .row`, `.row + .indent`) and some by what holds them
//! (`.well .row`). GPUI's parts can't read their siblings, so a list gives the rows made inside it a place they mark
//! as they are made ([`Rows`], provided as a React context is): each row knows whether a row came before it in the same
//! list or well. A group's `:not(:first-child)` is said by its consumer ([`SettingGroup::follows`]).

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    ActiveTheme,
    primitives::{Heading, HeadingLevel, Provide, Switch, provided},
    theme::colour,
};
use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Refineable, RenderOnce, Role, SharedString, StatefulInteractiveElement, StyleRefinement,
    Styled, Window, div, prelude::FluentBuilder as _, px, relative,
};

/// `.row`'s `padding: 12px 0`.
const ROW_PAD: f32 = 12.;
/// `.well .row`'s `padding: 10px 0`.
const WELL_ROW_PAD: f32 = 10.;
/// `.indent`'s `padding-left: 18px`.
const INDENT: f32 = 18.;
/// `.glyph`, `.asIs`: 30 px, and the column it stands in.
pub(crate) const GLYPH: f32 = 30.;
/// `.withGlyph`'s `column-gap: 12px`; a row without a picture's, 16.
const GLYPH_GAP: f32 = 12.;
const GAP: f32 = 16.;

/// Where the rows being made are: whether a row came before in the same list (`.row + .row`), and whether the list is
/// a well under another row (`.well .row`).
#[derive(Default)]
pub(crate) struct Rows {
    before: Cell<bool>,
    in_well: bool,
}

impl Rows {
    /// The rows of a well under a row: what only matters while the row above is on.
    pub(crate) fn well() -> Rows {
        Rows {
            before: Cell::new(false),
            in_well: true,
        }
    }
}

/// `children`, with the rows made inside them marking their place in `rows`.
pub(crate) fn rows_in(rows: Rows, children: impl IntoElement) -> Provide {
    Provide::new(Rc::new(rows), children)
}

/// Where a row being made stands: after another in its list, and in a well. Marks it, for the next.
fn place() -> (bool, bool) {
    match provided::<Rows>() {
        Some(rows) => (rows.before.replace(true), rows.in_well),
        None => (false, false),
    }
}

/// Rows of settings, ruled between in the frame it is given (`.list`). On a settings page, on a white panel ruled
/// between: SettingParts' form, not yet drawn here.
#[derive(IntoElement)]
pub struct SettingList {
    children: Vec<AnyElement>,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl SettingList {
    pub fn new() -> SettingList {
        SettingList {
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }
}

impl Default for SettingList {
    fn default() -> SettingList {
        SettingList::new()
    }
}

impl ParentElement for SettingList {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for SettingList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SettingList {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // `display: grid`, one column: each row as wide as the list.
        let mut list = div().flex().flex_col();
        list.style().refine(&self.style);
        rows_in(Rows::default(), list.children(self.children))
    }
}

/// A part of a page of settings, by its name: its rows, or whatever it holds, under its heading. A region, named by
/// its name.
#[derive(IntoElement)]
pub struct SettingGroup {
    id: ElementId,
    title: SharedString,
    note: Option<AnyElement>,
    action: Option<AnyElement>,
    heading_level: HeadingLevel,
    follows: bool,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl SettingGroup {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> SettingGroup {
        SettingGroup {
            id: id.into(),
            title: title.into(),
            note: None,
            action: None,
            heading_level: HeadingLevel::H2,
            follows: false,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// What the group is, beyond its name: a line under it.
    pub fn note(mut self, note: impl IntoElement) -> SettingGroup {
        self.note = Some(note.into_any_element());
        self
    }

    /// What is done for the group as a whole, at the end of its heading: Add a folder.
    pub fn action(mut self, action: impl IntoElement) -> SettingGroup {
        self.action = Some(action.into_any_element());
        self
    }

    /// The name's rank in the page's outline: one under the page's own (2 by default).
    pub fn heading_level(mut self, level: HeadingLevel) -> SettingGroup {
        self.heading_level = level;
        self
    }

    /// Something comes before it where it stands (CSS's `.group:not(:first-child)`): well apart from it, under a
    /// hairline.
    pub fn follows(mut self, follows: bool) -> SettingGroup {
        self.follows = follows;
        self
    }
}

impl ParentElement for SettingGroup {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for SettingGroup {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SettingGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let words = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .min_w_0()
            .child(
                // A title that reads as one: bigger and darker than the names of the rows under it.
                Heading::new(
                    (self.id.clone(), "title"),
                    self.heading_level,
                    self.title.clone(),
                )
                .m_0()
                .text_size(px(14.))
                .font_weight(FontWeight(600.))
                .text_color(colour(theme.t_1)),
            )
            .when_some(self.note, |words, note| {
                words.child(
                    div()
                        .text_size(px(12.5))
                        .line_height(relative(1.45))
                        .text_color(colour(theme.t_3))
                        .child(note),
                )
            });
        let head = div()
            .flex()
            .items_end()
            .justify_between()
            .gap(px(GAP))
            .child(words.flex_1())
            .when_some(self.action, |head, action| {
                head.child(div().flex_none().child(action))
            });
        let mut group = div()
            .id(self.id)
            .role(Role::Region)
            .aria_label(self.title)
            .flex()
            .flex_col()
            .gap(px(10.))
            .min_w_0()
            .when(self.follows, |group| {
                group
                    .mt(px(12.))
                    .pt(px(28.))
                    .border_t(px(1.))
                    .border_color(colour(theme.line))
            });
        group.style().refine(&self.style);
        group.child(head).children(self.children)
    }
}

/// What a row says under its name: words, or a part of its own (a problem said in the note's place, a way back at its
/// end) with the words a screen reader reads of it, which describe the row's control as `aria-describedby` does.
pub struct SettingNote {
    element: Option<AnyElement>,
    text: SharedString,
}

impl SettingNote {
    /// Words, drawn as they are.
    pub fn text(text: impl Into<SharedString>) -> SettingNote {
        SettingNote {
            element: None,
            text: text.into(),
        }
    }

    /// A part, and the words it reads as.
    pub fn element(element: impl IntoElement, text: impl Into<SharedString>) -> SettingNote {
        SettingNote {
            element: Some(element.into_any_element()),
            text: text.into(),
        }
    }

    /// The words it reads as.
    pub fn words(&self) -> &SharedString {
        &self.text
    }

    fn draw(self) -> AnyElement {
        match self.element {
            Some(element) => element,
            None => self.text.into_any_element(),
        }
    }
}

impl From<&'static str> for SettingNote {
    fn from(text: &'static str) -> SettingNote {
        SettingNote::text(text)
    }
}

impl From<String> for SettingNote {
    fn from(text: String) -> SettingNote {
        SettingNote::text(text)
    }
}

impl From<SharedString> for SettingNote {
    fn from(text: SharedString) -> SettingNote {
        SettingNote::text(text)
    }
}

/// What names and describes a row's control, as the web's `{ labelledBy, describedBy }` ids do: GPUI's accessibility
/// tree takes a name and a description as words, so these are the row's title, and its note's words where it has one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowIds {
    pub labelled_by: SharedString,
    pub described_by: Option<SharedString>,
}

type Control = Box<dyn FnOnce(RowIds) -> Option<AnyElement>>;

/// One setting: its name and line, and the control at the end, which it names (`children`, given [`RowIds`]).
#[derive(IntoElement)]
pub struct SettingRow {
    id: ElementId,
    title: SharedString,
    note: Option<SettingNote>,
    more: Option<AnyElement>,
    glyph: Option<AnyElement>,
    mark: Option<AnyElement>,
    indent: bool,
    control: Option<Control>,
    under: Option<AnyElement>,
    /// `.compact` (AgentsAtOnce, alone on a sheet): the sheet's padding is the row's.
    flush: bool,
    style: StyleRefinement,
}

impl SettingRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> SettingRow {
        SettingRow {
            id: id.into(),
            title: title.into(),
            note: None,
            more: None,
            glyph: None,
            mark: None,
            indent: false,
            control: None,
            under: None,
            flush: false,
            style: StyleRefinement::default(),
        }
    }

    /// What it does, under the name.
    pub fn note(mut self, note: impl Into<SettingNote>) -> SettingRow {
        self.note = Some(note.into());
        self
    }

    pub fn note_opt(mut self, note: Option<SettingNote>) -> SettingRow {
        self.note = note;
        self
    }

    /// What it does beyond its line, under its ⓘ, on a settings page. Elsewhere, nothing shows it.
    pub fn more(mut self, more: impl IntoElement) -> SettingRow {
        self.more = Some(more.into_any_element());
        self
    }

    /// A picture before the name, on a round of ink: the glyph of the switch it opened from.
    pub fn glyph(mut self, glyph: impl IntoElement) -> SettingRow {
        self.glyph = Some(glyph.into_any_element());
        self
    }

    pub fn glyph_opt(mut self, glyph: Option<AnyElement>) -> SettingRow {
        self.glyph = glyph;
        self
    }

    /// A picture that has its own colours, such as a product's mark: before the name as it is, with no round behind it.
    pub fn mark(mut self, mark: impl IntoElement) -> SettingRow {
        self.mark = Some(mark.into_any_element());
        self
    }

    pub fn mark_opt(mut self, mark: Option<AnyElement>) -> SettingRow {
        self.mark = mark;
        self
    }

    /// Set in under the row above, which it depends on.
    pub fn indent(mut self, indent: bool) -> SettingRow {
        self.indent = indent;
        self
    }

    /// The control, at the end, made with what names it: `children` on the web.
    pub fn control<E: IntoElement>(
        mut self,
        control: impl FnOnce(RowIds) -> E + 'static,
    ) -> SettingRow {
        self.control = Some(Box::new(move |ids| Some(control(ids).into_any_element())));
        self
    }

    /// A control that may be nothing, as a render function that returns `null`.
    pub fn control_opt(
        mut self,
        control: impl FnOnce(RowIds) -> Option<AnyElement> + 'static,
    ) -> SettingRow {
        self.control = Some(Box::new(control));
        self
    }

    /// Under the row, across it: what the row opens, such as a row that depends on it.
    pub fn under(mut self, under: impl IntoElement) -> SettingRow {
        self.under = Some(under.into_any_element());
        self
    }

    pub fn under_opt(mut self, under: Option<AnyElement>) -> SettingRow {
        self.under = under;
        self
    }

    #[allow(dead_code, reason = "AgentsAtOnce's compact form, being ported")]
    pub(crate) fn flush(mut self, flush: bool) -> SettingRow {
        self.flush = flush;
        self
    }
}

impl Styled for SettingRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SettingRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (after_row, in_well) = place();
        let theme = cx.theme().tokens;
        let ids = RowIds {
            labelled_by: self.title.clone(),
            described_by: self.note.as_ref().map(|note| note.words().clone()),
        };
        let as_is = self.glyph.is_none();
        let picture = self.glyph.or(self.mark);
        let has_picture = picture.is_some();
        let control = self.control.and_then(|control| control(ids));
        // `.row + .row` is ruled; `.row + .indent` isn't, and sits close under it; `.well .row` is 10 px over and
        // under, whatever else; `.row.compact` is none.
        let (top, bottom, left) = if in_well {
            (WELL_ROW_PAD, WELL_ROW_PAD, 0.)
        } else if self.flush {
            (0., 0., 0.)
        } else {
            let left = if self.indent { INDENT } else { 0. };
            let top = if self.indent && after_row {
                0.
            } else {
                ROW_PAD
            };
            (top, ROW_PAD, left)
        };
        let ruled = after_row && !self.indent;
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .pt(px(1.))
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight(600.))
                    .text_color(colour(theme.t_1))
                    .child(self.title),
            )
            .when_some(self.note, |words, note| {
                words.child(
                    div()
                        .text_size(px(12.))
                        .line_height(relative(1.45))
                        .text_color(colour(theme.t_3))
                        .child(note.draw()),
                )
            });
        let line = div()
            .flex()
            .items_start()
            .gap(px(if has_picture { GLYPH_GAP } else { GAP }))
            .when_some(picture, |line, picture| {
                line.child(
                    div()
                        .flex_none()
                        .size(px(GLYPH))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(as_is, |glyph| glyph.text_color(colour(theme.t_1)))
                        .when(!as_is, |glyph| {
                            glyph
                                .rounded_full()
                                .bg(colour(theme.ink_fill))
                                .text_color(colour(theme.on_ink))
                        })
                        .child(picture),
                )
            })
            .child(words)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .min_h(px(22.))
                    .gap(px(8.))
                    .children(control),
            );
        let mut row = div()
            .flex()
            .flex_col()
            .pt(px(top))
            .pb(px(bottom))
            .pl(px(left))
            .when(ruled, |row| {
                row.border_t(px(1.)).border_color(colour(theme.line))
            });
        row.style().refine(&self.style);
        row.child(line).when_some(self.under, |row, under| {
            // `grid-column: 2 / -1`: under the words and the control, past the picture; without one, the control's
            // column alone, at the end.
            let under = rows_in(Rows::default(), div().w_full().child(under));
            row.child(
                div()
                    .mt(px(10.))
                    .when(has_picture, |slot| slot.ml(px(GLYPH + GLYPH_GAP)))
                    .when(!has_picture, |slot| slot.flex().justify_end())
                    .child(under),
            )
        })
    }
}

type OnChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A setting that is on or off, taking effect at once: a row whose control is a switch it names and describes.
#[derive(IntoElement)]
pub struct SettingSwitch {
    row: SettingRow,
    checked: bool,
    disabled: bool,
    on_change: Option<OnChange>,
}

impl SettingSwitch {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, checked: bool) -> Self {
        SettingSwitch {
            row: SettingRow::new(id, title),
            checked,
            disabled: false,
            on_change: None,
        }
    }

    pub fn note(mut self, note: impl Into<SettingNote>) -> Self {
        self.row = self.row.note(note);
        self
    }

    pub fn note_opt(mut self, note: Option<SettingNote>) -> Self {
        self.row = self.row.note_opt(note);
        self
    }

    /// What it does beyond its line, under its ⓘ, on a settings page.
    pub fn more(mut self, more: impl IntoElement) -> Self {
        self.row = self.row.more(more);
        self
    }

    pub fn glyph(mut self, glyph: impl IntoElement) -> Self {
        self.row = self.row.glyph(glyph);
        self
    }

    pub fn glyph_opt(mut self, glyph: Option<AnyElement>) -> Self {
        self.row = self.row.glyph_opt(glyph);
        self
    }

    /// A picture with its own colours before the name, in place of a glyph, as SettingRow takes one.
    pub fn mark(mut self, mark: impl IntoElement) -> Self {
        self.row = self.row.mark(mark);
        self
    }

    pub fn mark_opt(mut self, mark: Option<AnyElement>) -> Self {
        self.row = self.row.mark_opt(mark);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn indent(mut self, indent: bool) -> Self {
        self.row = self.row.indent(indent);
        self
    }

    pub fn under(mut self, under: impl IntoElement) -> Self {
        self.row = self.row.under(under);
        self
    }

    pub fn under_opt(mut self, under: Option<AnyElement>) -> Self {
        self.row = self.row.under_opt(under);
        self
    }

    /// Turned over: given what it's turned to.
    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SettingSwitch {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let SettingSwitch {
            row,
            checked,
            disabled,
            on_change,
        } = self;
        let id = row.id.clone();
        row.control(move |ids| {
            let mut switch = Switch::new((id, "switch"), checked)
                .label(ids.labelled_by)
                .disabled(disabled);
            if let Some(description) = ids.described_by {
                switch = switch.described_by(description);
            }
            if let Some(on_change) = on_change {
                switch = switch.on_change(move |on, window, cx| on_change(on, window, cx));
            }
            switch
        })
    }
}
