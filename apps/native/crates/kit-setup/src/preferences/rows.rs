//! What every section of settings is made of: `SettingList`, `SettingGroup`, `SettingRow` and `SettingSwitch`.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    primitives::{Heading, HeadingLevel, Switch},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};

use super::STYLES;
use crate::{
    said::Said,
    setting_parts::{PARTS, SettingInfo, cut_note, in_settings_page},
};

/// Rows of settings: on a settings page, on a white panel ruled between; elsewhere, ruled between in the frame it is
/// given.
#[derive(IntoElement)]
pub struct SettingList {
    children: Vec<Kid>,
    /// Classes a consumer's module gives it, as a `className` does.
    classes: Vec<(&'static Module, &'static str)>,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl Default for SettingList {
    fn default() -> SettingList {
        SettingList::new()
    }
}

impl SettingList {
    pub fn new() -> SettingList {
        SettingList {
            children: Vec::new(),
            classes: Vec::new(),
            style: StyleRefinement::default(),
        }
    }
}

impl SettingList {
    /// Adds a setting that is several rows, each a row of this list ([`SettingRows`]).
    pub fn rows(mut self, rows: impl SettingRows) -> SettingList {
        self.children.push(Kid::Rows(Box::new(rows)));
        self
    }

    /// Adds a class of the consumer's module, as `className={s.panel}` does.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> SettingList {
        self.classes.push((module, class));
        self
    }

    /// [`SettingList::rows`], of rows already boxed.
    pub fn rows_boxed(mut self, rows: Box<dyn SettingRows>) -> SettingList {
        self.children.push(Kid::Rows(rows));
        self
    }
}

impl ParentElement for SettingList {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements.into_iter().map(Kid::One));
    }
}

/// A setting the web renders as a fragment: one row or several, each a child of the list or the section it is put
/// in, so the rules between rows fall between them. Which rows it is depends on where it is drawn: on a settings
/// page (`page`), or in a frame of another's.
pub trait SettingRows: 'static {
    fn rows(self: Box<Self>, page: bool, window: &mut Window, cx: &mut App) -> Vec<El>;
}

/// What a list or a section holds: an element, or a setting's rows, made as it is drawn.
pub(crate) enum Kid {
    One(AnyElement),
    Rows(Box<dyn SettingRows>),
}

impl Kid {
    /// Puts each kid in `el`, in order: a setting's rows as elements of its tree, so the rules between two rows
    /// (`.row + .row`) see both; anything else as it is.
    pub(crate) fn into(
        kids: Vec<Kid>,
        mut el: El,
        page: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        for kid in kids {
            el = match kid {
                Kid::One(one) => el.element(one),
                Kid::Rows(rows) => el.children(rows.rows(page, window, cx)),
            };
        }
        el
    }
}

impl Styled for SettingList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SettingList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let page = in_settings_page();
        let mut list = match page {
            true => el(&PARTS, "rows"),
            false => el(&STYLES, "list"),
        }
        .refine(&self.style);
        for (module, class) in self.classes {
            list = list.class(module, class);
        }
        Kid::into(self.children, list, page, window, cx)
    }
}

/// A part of a page of settings, by its name: its rows, or whatever it holds, under its heading.
#[derive(IntoElement)]
pub struct SettingGroup {
    id: ElementId,
    title: SharedString,
    /// What the group is, beyond its name: on a settings page under its ⓘ, elsewhere a line under it.
    note: Option<Said>,
    /// What is done for the group as a whole, at the end of its heading: Add a folder.
    action: Option<AnyElement>,
    /// The name's rank in the page's outline: one under the page's own.
    heading_level: HeadingLevel,
    children: Vec<Kid>,
    /// Classes a consumer's module gives it, as a `className` does.
    classes: Vec<(&'static Module, &'static str)>,
    style: StyleRefinement,
}

impl SettingGroup {
    /// Adds a setting that is several rows, each a child of this section ([`SettingRows`]).
    pub fn rows(mut self, rows: impl SettingRows) -> SettingGroup {
        self.children.push(Kid::Rows(Box::new(rows)));
        self
    }

    /// Adds a class of the consumer's module, as `className={s.group}` does.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> SettingGroup {
        self.classes.push((module, class));
        self
    }

    /// [`SettingGroup::rows`], of rows already boxed.
    pub fn rows_boxed(mut self, rows: Box<dyn SettingRows>) -> SettingGroup {
        self.children.push(Kid::Rows(rows));
        self
    }

    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> SettingGroup {
        SettingGroup {
            id: id.into(),
            title: title.into(),
            note: None,
            action: None,
            heading_level: HeadingLevel::H2,
            children: Vec::new(),
            classes: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    pub fn note(mut self, note: impl Into<Said>) -> SettingGroup {
        self.note = Some(note.into());
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> SettingGroup {
        self.action = Some(action.into_any_element());
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> SettingGroup {
        self.heading_level = level;
        self
    }
}

impl ParentElement for SettingGroup {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements.into_iter().map(Kid::One));
    }
}

impl Styled for SettingGroup {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SettingGroup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let page = in_settings_page();
        let children = self.children;
        let classes = self.classes;
        let classed = move |section: El| {
            classes
                .into_iter()
                .fold(section, |section, (module, class)| {
                    section.class(module, class)
                })
        };
        // A region named by its heading (`aria-labelledby`).
        let host = div()
            .id(id.clone())
            .role(Role::Region)
            .aria_label(self.title.clone());
        let heading = Heading::new(
            (id.clone(), "title"),
            self.heading_level,
            self.title.clone(),
        );
        if page {
            let about = words().kit.setup.setting_group.about(&self.title);
            let body = Kid::into(children, el(&PARTS, "sectionBody"), page, window, cx);
            return classed(el(&PARTS, "section"))
                .tag("section")
                .on(host)
                .observed()
                .refine(&self.style)
                .child(
                    el(&PARTS, "sectionHead")
                        .tag("header")
                        .child(
                            // The ⓘ beside the name, not in it: the section is named by its name alone.
                            el(&PARTS, "sectionName")
                                .tag("span")
                                .child(el(&PARTS, "sectionTitle").tag("h2").styling(heading))
                                .when_some(self.note, |name, note| {
                                    name.element(
                                        SettingInfo::new((id.clone(), "about"), note).label(about),
                                    )
                                }),
                        )
                        .when_some(self.action, |head, action| {
                            head.child(el(&PARTS, "sectionAction").element(action))
                        }),
                )
                .child(body);
        }
        let group = classed(el(&STYLES, "group"))
            .tag("section")
            .on(host)
            .observed()
            .refine(&self.style)
            .child(
                el(&STYLES, "groupHead")
                    .child(
                        el(&STYLES, "groupWords")
                            .child(el(&STYLES, "groupTitle").tag("h2").styling(heading))
                            .when_some(self.note, |words, note| {
                                words.child(note.into(el(&STYLES, "groupNote").tag("p")))
                            }),
                    )
                    .when_some(self.action, |head, action| {
                        head.child(el(&STYLES, "groupAction").element(action))
                    }),
            );
        Kid::into(children, group, page, window, cx)
    }
}

/// What names and describes a row's control, as the ids the web's row gives it (`aria-labelledby`,
/// `aria-describedby`): the row's name, and its line where it shows one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowIds {
    pub labelled_by: SharedString,
    pub described_by: Option<SharedString>,
}

type Control = Box<dyn FnOnce(RowIds, &mut Window, &mut App) -> AnyElement>;

/// One setting: its name and line, and the control at the end.
#[derive(IntoElement)]
pub struct SettingRow {
    id: ElementId,
    title: SharedString,
    /// What it does, under the name. On a settings page, one short line at most: a first sentence that is short
    /// stays under the name and the rest goes under its ⓘ ([`cut_note`]); a long one goes whole under the ⓘ.
    note: Option<Said>,
    /// What it does beyond its line, under its ⓘ, on a settings page.
    more: Option<Said>,
    /// A picture before the name, such as the round glyph of the switch it opened from. A settings page draws none.
    glyph: Option<AnyElement>,
    /// A picture that has its own colours, such as a product's mark: before the name as it is.
    mark: Option<AnyElement>,
    /// Set in under the row above, which it depends on.
    indent: bool,
    control: Control,
    /// Under the row, across it: what the row opens, such as a row that depends on it.
    under: Option<AnyElement>,
    /// Classes a consumer's module gives it, as a `className` does.
    classes: Vec<(&'static Module, &'static str)>,
    /// What its note says, where the note isn't plain words: what describes the control.
    described: Option<SharedString>,
    /// A list item in the tree, by the name it goes by now where it has one.
    listed: Option<Option<SharedString>>,
    /// What stands after the control, in its place: a link beside a button.
    beside: Vec<AnyElement>,
    style: StyleRefinement,
}

impl SettingRow {
    /// A row named `title`, with the control `control` makes, named by the row through what it is given.
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        control: impl FnOnce(RowIds, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> SettingRow {
        SettingRow {
            id: id.into(),
            title: title.into(),
            note: None,
            more: None,
            glyph: None,
            mark: None,
            indent: false,
            control: Box::new(control),
            under: None,
            classes: Vec::new(),
            described: None,
            listed: None,
            beside: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    pub fn note(mut self, note: impl Into<Said>) -> SettingRow {
        self.note = Some(note.into());
        self
    }

    pub fn more(mut self, more: impl Into<Said>) -> SettingRow {
        self.more = Some(more.into());
        self
    }

    pub fn glyph(mut self, glyph: impl IntoElement) -> SettingRow {
        self.glyph = Some(glyph.into_any_element());
        self
    }

    pub fn mark(mut self, mark: impl IntoElement) -> SettingRow {
        self.mark = Some(mark.into_any_element());
        self
    }

    /// What the note says, where it isn't plain words (a problem, a line with a link): the control's description, as
    /// the web's `aria-describedby` reads the note's text.
    pub fn described(mut self, words: impl Into<SharedString>) -> SettingRow {
        self.described = Some(words.into());
        self
    }

    /// Something more at the row's end, after its control and beside it, as the web's control is a fragment of two:
    /// a link beside a button.
    pub fn beside(mut self, element: impl IntoElement) -> SettingRow {
        self.beside.push(element.into_any_element());
        self
    }

    /// Adds a class of the consumer's module, as `className={s.compact}` does.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> SettingRow {
        self.classes.push((module, class));
        self
    }

    /// Makes the row a list item of the tree, named `name` where it has one now. A row that is ever named is made
    /// one for as long as it may be, so its transitions keep their identity as the name comes and goes.
    pub fn listed(mut self, name: Option<SharedString>) -> SettingRow {
        self.listed = Some(name);
        self
    }

    pub fn indent(mut self, indent: bool) -> SettingRow {
        self.indent = indent;
        self
    }

    pub fn under(mut self, under: impl IntoElement) -> SettingRow {
        self.under = Some(under.into_any_element());
        self
    }
}

impl Styled for SettingRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl SettingRow {
    /// The row as an element of the tree it is put in: on a settings page (`page`), or in a frame of another's.
    pub fn into_el(self, page: bool, window: &mut Window, cx: &mut App) -> El {
        let id = self.id;
        let title = self.title;
        let classes = self.classes;
        let classed = move |mut row: El| {
            for (module, class) in classes {
                row = row.class(module, class);
            }
            row
        };
        let listed = self.listed;
        let identified = {
            let id = id.clone();
            move |row: El| match listed {
                Some(name) => {
                    let host = div().id(id).role(Role::ListItem);
                    let host = match name {
                        Some(name) => host.aria_label(name),
                        None => host,
                    };
                    row.on(host).observed()
                }
                None => row.id(id),
            }
        };
        if page {
            // A note that is words is cut; what isn't plain text is kept as the line.
            let (line, rest) = match self.note {
                Some(Said::Words(note)) => {
                    let cut = cut_note(&note);
                    (cut.line.map(Said::Words), cut.more.map(Said::Words))
                }
                other => (other, None),
            };
            let line = line.filter(|line| line.words().is_none_or(|words| !words.is_empty()));
            let tip = self.more.or(rest);
            let ids = RowIds {
                labelled_by: title.clone(),
                described_by: line.as_ref().map(|line| {
                    line.words()
                        .cloned()
                        .or(self.described.clone())
                        .unwrap_or_default()
                }),
            };
            let about = words().kit.setup.setting_row.more_about(&title);
            let control = (self.control)(ids, window, cx);
            return identified(classed(el(&PARTS, "row")))
                .when(self.indent, |row| row.attr("data-indent", "true"))
                .refine(&self.style)
                .child(
                    el(&PARTS, "rowWords")
                        .child(
                            el(&PARTS, "rowName")
                                .tag("span")
                                .when_some(self.mark, |name, mark| {
                                    name.child(
                                        el(&PARTS, "rowMark")
                                            .tag("span")
                                            .attr("aria-hidden", "true")
                                            .element(mark),
                                    )
                                })
                                .child(El::new().tag("span").text(title))
                                .when_some(tip, |name, tip| {
                                    name.element(
                                        SettingInfo::new((id.clone(), "more"), tip).label(about),
                                    )
                                }),
                        )
                        .when_some(line, |words, line| {
                            words.child(line.into(el(&PARTS, "rowLine").tag("span")))
                        }),
                )
                .child(
                    self.beside
                        .into_iter()
                        .fold(el(&PARTS, "rowControl").element(control), El::element),
                )
                .when_some(self.under, |row, under| {
                    row.child(el(&PARTS, "rowUnder").element(under))
                });
        }
        let ids = RowIds {
            labelled_by: title.clone(),
            described_by: self.note.as_ref().map(|note| {
                note.words()
                    .cloned()
                    .or(self.described.clone())
                    .unwrap_or_default()
            }),
        };
        let control = (self.control)(ids, window, cx);
        let as_is = self.glyph.is_none();
        let picture = self.glyph.or(self.mark);
        identified(classed(el(&STYLES, "row")))
            .when(self.indent, |row| row.class(&STYLES, "indent"))
            .when(picture.is_some(), |row| row.class(&STYLES, "withGlyph"))
            .refine(&self.style)
            .when_some(picture, |row, picture| {
                row.child(
                    el(&STYLES, if as_is { "asIs" } else { "glyph" })
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .element(picture),
                )
            })
            .child(
                el(&STYLES, "words")
                    .tag("span")
                    .child(el(&STYLES, "title").tag("span").text(title))
                    .when_some(self.note, |words, note| {
                        words.child(note.into(el(&STYLES, "note").tag("span")))
                    }),
            )
            .child(self.beside.into_iter().fold(
                el(&STYLES, "control").tag("span").element(control),
                El::element,
            ))
            .when_some(self.under, |row, under| {
                row.child(el(&STYLES, "under").element(under))
            })
    }
}

impl RenderOnce for SettingRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(in_settings_page(), window, cx)
    }
}

impl SettingRows for SettingRow {
    fn rows(self: Box<Self>, page: bool, window: &mut Window, cx: &mut App) -> Vec<El> {
        vec![self.into_el(page, window, cx)]
    }
}

type Change = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A setting that is on or off, taking effect at once.
#[derive(IntoElement)]
pub struct SettingSwitch {
    row: SettingRow,
}

impl SettingSwitch {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        checked: bool,
        on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> SettingSwitch {
        SettingSwitch::build(id, title, checked, false, Some(Rc::new(on_change)))
    }

    /// One that can't be changed now.
    pub fn disabled(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        checked: bool,
    ) -> SettingSwitch {
        SettingSwitch::build(id, title, checked, true, None)
    }

    /// A switch as a story's JSON gives it: `disabled` or not, with or without a handler.
    pub fn build(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        checked: bool,
        disabled: bool,
        on_change: Option<Change>,
    ) -> SettingSwitch {
        let id = id.into();
        let switch_id: ElementId = (id.clone(), "switch").into();
        SettingSwitch {
            row: SettingRow::new(id, title, move |ids, _, _| {
                let mut switch = Switch::new(switch_id, checked)
                    .label(ids.labelled_by)
                    .disabled(disabled);
                if let Some(described_by) = ids.described_by {
                    switch = switch.described_by(described_by);
                }
                if let Some(on_change) = on_change {
                    switch =
                        switch.on_change(move |checked, window, cx| on_change(checked, window, cx));
                }
                switch.into_any_element()
            }),
        }
    }

    pub fn note(mut self, note: impl Into<Said>) -> SettingSwitch {
        self.row = self.row.note(note);
        self
    }

    pub fn described(mut self, words: impl Into<SharedString>) -> SettingSwitch {
        self.row = self.row.described(words);
        self
    }

    pub fn more(mut self, more: impl Into<Said>) -> SettingSwitch {
        self.row = self.row.more(more);
        self
    }

    pub fn glyph(mut self, glyph: impl IntoElement) -> SettingSwitch {
        self.row = self.row.glyph(glyph);
        self
    }

    pub fn mark(mut self, mark: impl IntoElement) -> SettingSwitch {
        self.row = self.row.mark(mark);
        self
    }

    pub fn indent(mut self, indent: bool) -> SettingSwitch {
        self.row = self.row.indent(indent);
        self
    }

    pub fn under(mut self, under: impl IntoElement) -> SettingSwitch {
        self.row = self.row.under(under);
        self
    }
}

impl RenderOnce for SettingSwitch {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.row
    }
}

impl SettingRows for SettingSwitch {
    fn rows(self: Box<Self>, page: bool, window: &mut Window, cx: &mut App) -> Vec<El> {
        vec![self.row.into_el(page, window, cx)]
    }
}

impl SettingSwitch {
    /// The switch's row ([`SettingRow::into_el`]).
    pub fn into_el(self, page: bool, window: &mut Window, cx: &mut App) -> El {
        self.row.into_el(page, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::IntoElement;

    use super::SettingSwitch;
    use crate::harness::{app, open};

    // "a row that depends on the one above sits indented under it" (`PreferencesEdges.test.tsx`).
    #[test]
    fn a_row_that_depends_on_the_one_above_sits_indented_under_it() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            SettingSwitch::new("battery", "On battery too", false, |_, _, _| {})
                .indent(true)
                .into_any_element()
        });
        let dom = cx.update(|window, _| althar_kit::observe::dom(window));
        let row = dom.first().expect("the row");
        assert!(row.classes.iter().any(|class| class == "indent"));
    }
}
