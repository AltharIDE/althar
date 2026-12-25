//! `setup/ConnectCard/ConnectParts`: what a step of a walk in is made of, inside a `ConnectCard`: a line of words, a
//! code to type on the service's page, what to do on a page it opens, the permissions a token is made with, a token
//! noticed on the clipboard, a field to paste into, a row of presses, waiting on the other side, and what the
//! connection can do. The card centres its words and presses; lists, fields and facts read from the left.
//!
//! Stood in for: the field's `type="password"` is the input's mask; `spellCheck`/`autoComplete` and `user-select: all`
//! have no native counterpart; `mono` on a field is the input's own face; a folded `ConnectPerms` opens without moving
//! focus to its title only as far as the title's focus handle takes it (the native play still finds none).

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    control::focus_handle,
    css::{El, Module, el},
    foundations::{CanState, Icon, IconName},
    observe::Observe as _,
    primitives::{
        Button, ButtonSize, CopyButton, CopyText, Field, FieldError, Form, LinkButton, Problem,
        Provide, Spinner, SpinnerSize, VisuallyHidden,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::said::Said;

static STYLES: Module = Module::new("setup/ConnectCard/ConnectParts.module.css");

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Write = Rc<dyn Fn(&str, &mut App) -> Result<(), ()>>;
type Typed = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// An `<output>`: a live region, polite.
fn polite(root: gpui_kit::Stateful<gpui_kit::Div>) -> AnyElement {
    root.aria(Aria {
        live: Some(Live::Polite),
        ..Aria::default()
    })
    .observe()
    .into_any_element()
}

fn sub(id: &ElementId, name: impl Into<SharedString>) -> ElementId {
    (id.clone(), name.into()).into()
}

/* ---- words ----------------------------------------------------------------------------------------------------- */

/// body: what the step says; note: a quieter word on it; hint: under a field, where its value came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnectTone {
    #[default]
    Body,
    Note,
    Hint,
}

/// One run of a line of words: plain, or bold (`<b>`).
#[derive(Clone, Debug, PartialEq)]
pub enum ConnectRun {
    Words(SharedString),
    Bold(SharedString),
}

/// A line of the step's words. Bold within it names what matters: an account, an owner.
#[derive(IntoElement)]
pub struct ConnectText {
    id: ElementId,
    tone: ConnectTone,
    words: Said,
    runs: Option<Vec<ConnectRun>>,
    style: StyleRefinement,
}

impl ConnectText {
    pub fn new(id: impl Into<ElementId>, words: impl Into<Said>) -> ConnectText {
        ConnectText {
            id: id.into(),
            tone: ConnectTone::Body,
            words: words.into(),
            runs: None,
            style: StyleRefinement::default(),
        }
    }

    /// Words with bold runs among them, laid out in one line as the web's `<b>` is.
    pub fn runs(id: impl Into<ElementId>, runs: Vec<ConnectRun>) -> ConnectText {
        ConnectText {
            runs: Some(runs),
            ..ConnectText::new(id, "")
        }
    }

    pub fn tone(mut self, tone: ConnectTone) -> ConnectText {
        self.tone = tone;
        self
    }
}

impl Styled for ConnectText {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ConnectText {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let class = match self.tone {
            ConnectTone::Body => "text body",
            ConnectTone::Note => "text note",
            ConnectTone::Hint => "text hint",
        };
        let line = el(&STYLES, class).tag("p").id(self.id).refine(&self.style);
        match self.runs {
            Some(runs) => runs.into_iter().fold(line, |line, run| match run {
                ConnectRun::Words(words) => line.text(words),
                ConnectRun::Bold(words) => line.child(El::new().tag("b").text(words)),
            }),
            None => self.words.into(line),
        }
    }
}

/// Whether what was found is a tick or a red line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnectFoundTone {
    #[default]
    Ok,
    No,
}

/// Something found, with a tick, or what is wrong, in red: GitLab answers at git.halyard.dev.
#[derive(IntoElement)]
pub struct ConnectFound {
    id: ElementId,
    tone: ConnectFoundTone,
    words: Said,
}

impl ConnectFound {
    pub fn new(id: impl Into<ElementId>, words: impl Into<Said>) -> ConnectFound {
        ConnectFound {
            id: id.into(),
            tone: ConnectFoundTone::Ok,
            words: words.into(),
        }
    }

    pub fn tone(mut self, tone: ConnectFoundTone) -> ConnectFound {
        self.tone = tone;
        self
    }
}

impl RenderOnce for ConnectFound {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        if self.tone == ConnectFoundTone::No {
            let words = self.words.into(El::new());
            return Problem::new(self.id, words).into_any_element();
        }
        el(&STYLES, "found")
            .tag("p")
            .id(self.id)
            .child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Check).size(12.)),
            )
            .child(self.words.into(El::new().tag("span")))
            .into_any_element()
    }
}

/* ---- presses --------------------------------------------------------------------------------------------------- */

/// Where a row of presses sits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnectAlign {
    #[default]
    Center,
    Start,
}

/// A row of presses, or a press beside what it waits on.
#[derive(IntoElement)]
pub struct ConnectActions {
    id: ElementId,
    primary: bool,
    align: ConnectAlign,
    children: Vec<AnyElement>,
}

impl ConnectActions {
    pub fn new(id: impl Into<ElementId>) -> ConnectActions {
        ConnectActions {
            id: id.into(),
            primary: false,
            align: ConnectAlign::Center,
            children: Vec::new(),
        }
    }

    /// The step's one press, as wide as the card.
    pub fn primary(mut self, primary: bool) -> ConnectActions {
        self.primary = primary;
        self
    }

    pub fn align(mut self, align: ConnectAlign) -> ConnectActions {
        self.align = align;
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> ConnectActions {
        self.children.push(child.into_any_element());
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = AnyElement>) -> ConnectActions {
        self.children.extend(children);
        self
    }
}

impl RenderOnce for ConnectActions {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let actions = el(&STYLES, "actions")
            .id(self.id)
            .when(self.primary, |actions| actions.class(&STYLES, "primary"))
            .when(self.align == ConnectAlign::Start, |actions| {
                actions.class(&STYLES, "start")
            });
        self.children
            .into_iter()
            .fold(actions, |actions, child| actions.element(child))
    }
}

/// Waiting on the service, or on you: a quiet spinner and what it waits for.
#[derive(IntoElement)]
pub struct ConnectWaiting {
    id: ElementId,
    words: Said,
}

impl ConnectWaiting {
    pub fn new(id: impl Into<ElementId>, words: impl Into<Said>) -> ConnectWaiting {
        ConnectWaiting {
            id: id.into(),
            words: words.into(),
        }
    }
}

impl RenderOnce for ConnectWaiting {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        el(&STYLES, "wait")
            .tag("output")
            .on(div().id(self.id.clone()).role(Role::Status))
            .finish(polite)
            .element(Spinner::new(sub(&self.id, "spinner")).size(SpinnerSize::Small))
            .child(self.words.into(El::new().tag("span")))
    }
}

/* ---- a code to type -------------------------------------------------------------------------------------------- */

/// The words a consumer may say in place of the kit's (`words.kit.setup.connectCode`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ConnectCodeText {
    pub copy: Option<SharedString>,
}

/// A one-time code to type on the service's page, large, with a press that copies it.
#[derive(IntoElement)]
pub struct ConnectCode {
    id: ElementId,
    code: SharedString,
    compact: bool,
    write: Option<Write>,
    text: ConnectCodeText,
}

impl ConnectCode {
    pub fn new(id: impl Into<ElementId>, code: impl Into<SharedString>) -> ConnectCode {
        ConnectCode {
            id: id.into(),
            code: code.into(),
            compact: false,
            write: None,
            text: ConnectCodeText::default(),
        }
    }

    /// Smaller, for a narrow side panel.
    pub fn compact(mut self, compact: bool) -> ConnectCode {
        self.compact = compact;
        self
    }

    /// What writes to the clipboard, where the host has its own.
    pub fn write(
        mut self,
        write: impl Fn(&str, &mut App) -> Result<(), ()> + 'static,
    ) -> ConnectCode {
        self.write = Some(Rc::new(write));
        self
    }

    pub fn text(mut self, text: ConnectCodeText) -> ConnectCode {
        self.text = text;
        self
    }
}

impl RenderOnce for ConnectCode {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let copy = self
            .text
            .copy
            .unwrap_or_else(|| words().kit.setup.connect_code.copy.into());
        let mut button = CopyButton::new(sub(&self.id, "copy"), self.code.clone())
            .ghost(true)
            .text(CopyText {
                copy: Some(copy),
                ..CopyText::default()
            });
        if let Some(write) = self.write {
            button = button.write(move |text, cx| write(text, cx));
        }
        el(&STYLES, "code")
            .id(self.id)
            .when(self.compact, |code| code.class(&STYLES, "codeCompact"))
            .child(el(&STYLES, "codeText").tag("span").text(self.code))
            .element(button)
            // The web's copy button is followed by its empty live region, a flex item the gap counts.
            .child(El::new().tag("span"))
    }
}

/* ---- what to do on a page -------------------------------------------------------------------------------------- */

/// The words a consumer may say in place of the kit's (`words.kit.setup.connectSteps`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ConnectStepsText {
    pub title: Option<SharedString>,
}

/// What to do on the page the step opens, in order.
#[derive(IntoElement)]
pub struct ConnectSteps {
    id: ElementId,
    items: Vec<Said>,
    text: ConnectStepsText,
}

impl ConnectSteps {
    pub fn new(id: impl Into<ElementId>, items: impl IntoIterator<Item = Said>) -> ConnectSteps {
        ConnectSteps {
            id: id.into(),
            items: items.into_iter().collect(),
            text: ConnectStepsText::default(),
        }
    }

    pub fn text(mut self, text: ConnectStepsText) -> ConnectSteps {
        self.text = text;
        self
    }
}

impl RenderOnce for ConnectSteps {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let title = self
            .text
            .title
            .unwrap_or_else(|| words().kit.setup.connect_steps.title.into());
        let mut list = el(&STYLES, "ol")
            .tag("ol")
            .on(div()
                .id(sub(&self.id, "list"))
                .role(Role::List)
                .aria_label(title.clone()))
            .observed();
        for (index, item) in self.items.into_iter().enumerate() {
            list = list.child(
                El::new()
                    .tag("li")
                    .on(div()
                        .id(sub(&self.id, format!("item-{index}")))
                        .role(Role::ListItem))
                    .observed()
                    .child(
                        el(&STYLES, "n")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .text(format!("{}.", index + 1)),
                    )
                    .child(item.into(El::new())),
            );
        }
        el(&STYLES, "steps")
            .id(self.id)
            .child(el(&STYLES, "k").tag("p").text(title))
            .child(list)
    }
}

/* ---- the permissions a token is made with ---------------------------------------------------------------------- */

/// One permission, as the service's page names it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectPermission {
    /// As the service's page names it: Pull requests, read:pipeline:bitbucket.
    pub name: SharedString,
    /// How much, where the page asks: Read and write.
    #[serde(default)]
    pub level: Option<SharedString>,
    /// What Althar does with it.
    #[serde(default)]
    pub why: Option<SharedString>,
}

/// The words a consumer may say in place of the kit's (`words.kit.setup.connectPerms`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ConnectPermsText {
    pub title: Option<SharedString>,
}

/// What a token is made with on the service's page: each permission, how much, and what Althar does with it.
#[derive(IntoElement)]
pub struct ConnectPerms {
    id: ElementId,
    rows: Vec<ConnectPermission>,
    fold: bool,
    mono: bool,
    text: ConnectPermsText,
}

impl ConnectPerms {
    pub fn new(id: impl Into<ElementId>, rows: Vec<ConnectPermission>) -> ConnectPerms {
        ConnectPerms {
            id: id.into(),
            rows,
            fold: false,
            mono: false,
            text: ConnectPermsText::default(),
        }
    }

    /// Behind a press, for a card, where one thing at a time is enough.
    pub fn fold(mut self, fold: bool) -> ConnectPerms {
        self.fold = fold;
        self
    }

    /// Names that read as code, such as scopes.
    pub fn mono(mut self, mono: bool) -> ConnectPerms {
        self.mono = mono;
        self
    }

    pub fn text(mut self, text: ConnectPermsText) -> ConnectPerms {
        self.text = text;
        self
    }
}

impl RenderOnce for ConnectPerms {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.connect_perms;
        let fold = self.fold;
        let open = window.use_keyed_state((self.id.clone(), "open"), cx, |_, _| !fold);
        // Opened from its press, which goes: focus goes to what it opened, so the keyboard carries on there.
        let take = window.use_keyed_state((self.id.clone(), "take"), cx, |_, _| false);
        let focus = focus_handle(&sub(&self.id, "title"), window, cx);
        if !*open.read(cx) {
            return el(&STYLES, "foldRow")
                .id(self.id.clone())
                .element(
                    LinkButton::new(sub(&self.id, "see"), t.see(self.rows.len() as f64))
                        .expanded(false)
                        .on_click(move |_, _, cx| {
                            take.update(cx, |take, _| *take = true);
                            open.update(cx, |open, cx| {
                                *open = true;
                                cx.notify();
                            })
                        }),
                )
                .into_any_element();
        }
        let title = self.text.title.unwrap_or_else(|| t.title.into());
        if *take.read(cx) {
            take.update(cx, |take, _| *take = false);
            window.focus(&focus, cx);
        }
        let mut sheet = el(&STYLES, "sheet")
            .tag("dl")
            .when(self.mono, |sheet| sheet.class(&STYLES, "mono"));
        for row in self.rows {
            let scope = row.level.is_none();
            sheet = sheet.child(
                el(&STYLES, "perm")
                    .when(scope, |perm| perm.class(&STYLES, "permScope"))
                    .child(El::new().tag("dt").text(row.name))
                    .when_some(row.level, |perm, level| {
                        perm.child(el(&STYLES, "permLevel").tag("dd").text(level))
                    })
                    .when_some(row.why, |perm, why| {
                        perm.child(el(&STYLES, "permWhy").tag("dd").text(why))
                    }),
            );
        }
        let title_id = sub(&self.id, "title");
        el(&STYLES, "perms")
            .id(self.id)
            .child(
                el(&STYLES, "k")
                    .tag("p")
                    .attr("tabindex", "-1")
                    .on(div().id(title_id).track_focus(&focus))
                    .observed()
                    .text(title),
            )
            .child(sheet)
            .into_any_element()
    }
}

/* ---- facts ----------------------------------------------------------------------------------------------------- */

/// One fact: its key and its value.
pub struct ConnectFactsRow {
    pub label: SharedString,
    pub value: Said,
    pub mono: bool,
}

/// A few facts about a sign-in, keys on the left, on a sunken sheet: its account, its scopes, what it reaches.
#[derive(IntoElement)]
pub struct ConnectFacts {
    id: ElementId,
    rows: Vec<ConnectFactsRow>,
}

impl ConnectFacts {
    pub fn new(id: impl Into<ElementId>, rows: Vec<ConnectFactsRow>) -> ConnectFacts {
        ConnectFacts {
            id: id.into(),
            rows,
        }
    }
}

impl RenderOnce for ConnectFacts {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut sheet = el(&STYLES, "sheet facts").tag("dl").id(self.id);
        for row in self.rows {
            let value = if row.mono {
                el(&STYLES, "factMono").tag("dd")
            } else {
                El::new().tag("dd")
            };
            sheet = sheet.child(
                el(&STYLES, "factRow")
                    .child(El::new().tag("dt").text(row.label))
                    .child(row.value.into(value)),
            );
        }
        sheet
    }
}

/* ---- the clipboard --------------------------------------------------------------------------------------------- */

/// A token noticed on the clipboard as the window came back, with the press that takes it.
#[derive(IntoElement)]
pub struct ConnectClip {
    id: ElementId,
    what: SharedString,
    shown: SharedString,
    on_use: Option<Then>,
    busy: bool,
}

impl ConnectClip {
    pub fn new(
        id: impl Into<ElementId>,
        what: impl Into<SharedString>,
        shown: impl Into<SharedString>,
    ) -> ConnectClip {
        ConnectClip {
            id: id.into(),
            what: what.into(),
            shown: shown.into(),
            on_use: None,
            busy: false,
        }
    }

    pub fn busy(mut self, busy: bool) -> ConnectClip {
        self.busy = busy;
        self
    }

    pub fn on_use(mut self, on_use: impl Fn(&mut Window, &mut App) + 'static) -> ConnectClip {
        self.on_use = Some(Rc::new(on_use));
        self
    }
}

impl RenderOnce for ConnectClip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.connect_clip;
        let mut press = Button::new(sub(&self.id, "use"), t.r#use)
            .size(ButtonSize::Small)
            .busy(self.busy);
        if let Some(on_use) = self.on_use {
            press = press.on_click(move |_, window, cx| on_use(window, cx));
        }
        el(&STYLES, "clip")
            .tag("output")
            .on(div().id(self.id.clone()).role(Role::Status))
            .finish(polite)
            .child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Clip).size(13.)),
            )
            .child(
                el(&STYLES, "clipWords")
                    .tag("span")
                    .child(El::new().tag("span").text(t.seen(&self.what)))
                    .child(el(&STYLES, "clipValue").tag("span").text(self.shown)),
            )
            .element(press)
    }
}

/* ---- a field --------------------------------------------------------------------------------------------------- */

/// What the field's value is: `password` for a token, which isn't shown as it is typed or pasted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnectFieldType {
    Password,
    #[default]
    Text,
    Url,
    Email,
}

/// A field to paste or type into, with its press, and why what is in it won't do.
#[derive(IntoElement)]
pub struct ConnectField {
    id: ElementId,
    label: SharedString,
    value: SharedString,
    on_change: Option<Typed>,
    on_submit: Option<Then>,
    submit: Option<SharedString>,
    busy: bool,
    placeholder: Option<SharedString>,
    kind: ConnectFieldType,
    mono: bool,
    error: Option<SharedString>,
    hint: Option<Said>,
    focus: bool,
}

impl ConnectField {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        value: impl Into<SharedString>,
    ) -> ConnectField {
        ConnectField {
            id: id.into(),
            label: label.into(),
            value: value.into(),
            on_change: None,
            on_submit: None,
            submit: None,
            busy: false,
            placeholder: None,
            kind: ConnectFieldType::Text,
            mono: false,
            error: None,
            hint: None,
            focus: false,
        }
    }

    pub fn on_change(
        mut self,
        on_change: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ConnectField {
        self.on_change = Some(Rc::new(on_change));
        self
    }

    /// Pressed, or Enter in the field.
    pub fn on_submit(
        mut self,
        on_submit: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ConnectField {
        self.on_submit = Some(Rc::new(on_submit));
        self
    }

    /// The press beside it: Check, Continue. Without one, Enter still submits.
    pub fn submit(mut self, submit: impl Into<SharedString>) -> ConnectField {
        self.submit = Some(submit.into());
        self
    }

    /// What is in it is being checked.
    pub fn busy(mut self, busy: bool) -> ConnectField {
        self.busy = busy;
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> ConnectField {
        self.placeholder = Some(placeholder.into());
        self
    }

    pub fn kind(mut self, kind: ConnectFieldType) -> ConnectField {
        self.kind = kind;
        self
    }

    /// Set as code: a token, a key.
    pub fn mono(mut self, mono: bool) -> ConnectField {
        self.mono = mono;
        self
    }

    /// Why what is in it won't do.
    pub fn error(mut self, error: impl Into<SharedString>) -> ConnectField {
        self.error = Some(error.into());
        self
    }

    /// Where its value came from, under it: From Tessera's git config.
    pub fn hint(mut self, hint: impl Into<Said>) -> ConnectField {
        self.hint = Some(hint.into());
        self
    }

    /// Takes focus as it shows: the step's typing goes here.
    pub fn focus(mut self, focus: bool) -> ConnectField {
        self.focus = focus;
        self
    }
}

impl RenderOnce for ConnectField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let said = self.error.is_some();
        let busy = self.busy;
        let field_id = sub(&self.id, "input");
        // Only as it shows: where focus goes after that is the person's.
        let first = window.use_keyed_state((self.id.clone(), "shown"), cx, |_, _| false);
        let asked = Rc::new(Cell::new(false));
        if self.focus && !*first.read(cx) {
            asked.set(true);
        }
        first.update(cx, |shown, _| *shown = true);
        let name = match &self.submit {
            Some(submit) => format!("{} {submit}", self.label),
            None => self.label.to_string(),
        };
        let described = [
            self.error.as_ref().map(|error| error.to_string()),
            self.hint
                .as_ref()
                .and_then(Said::words)
                .map(|hint| hint.to_string()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        let mut field = Field::new(field_id)
            .spell_check(false)
            .aria_label(name)
            .masked(self.kind == ConnectFieldType::Password)
            .default_value(self.value.to_string())
            // The flow's to change while it shows: a token sent is wiped, an email found fills it.
            .given_again_on(self.value.to_string())
            .invalid(said)
            .focus_when(asked);
        if let Some(placeholder) = &self.placeholder {
            field = field.placeholder(placeholder.to_string());
        }
        if !described.is_empty() {
            field = field.description(described);
        }
        if let Some(on_change) = self.on_change.clone() {
            field = field.on_change(move |value, window, cx| on_change(value, window, cx));
        }
        let submit: Then = {
            let on_submit = self.on_submit.clone();
            Rc::new(move |window, cx| {
                if !busy && let Some(on_submit) = &on_submit {
                    on_submit(window, cx);
                }
            })
        };
        let press = self.submit.clone().map(|submit| {
            Button::new(sub(&self.id, "submit"), submit)
                .size(ButtonSize::Small)
                .submit(true)
                .busy(busy)
        });
        let row = el(&STYLES, "fieldRow")
            .tag("span")
            .child(
                // `.mono` is the field's own class where it is asked for: its face and its 12px.
                match self.mono {
                    true => el(&STYLES, "mono"),
                    false => El::new(),
                }
                .styling(field)
                .style("flex", "1")
                .style("min-width", "0")
                // Twenty of its mono's letters wide before it grows, as the web's `<input>` is: the field itself sizes
                // for Inter.
                .when(self.mono, |el| el.style("width", "193px")),
            )
            .when_some(press, |row, press| row.element(press));
        let form = el(&STYLES, "field")
            .tag("form")
            .id(self.id.clone())
            .child(
                el(&STYLES, "label")
                    .tag("label")
                    .text(self.label)
                    .child(row),
            )
            .when_some(self.error, |form, error| {
                form.element(FieldError::new(sub(&self.id, "error"), error))
            })
            .when_some(self.hint, |form, hint| {
                form.child(hint.into(el(&STYLES, "hint").tag("span")))
            });
        Provide::new(Rc::new(Form::new(submit)), form)
    }
}

/* ---- what it can do -------------------------------------------------------------------------------------------- */

/// One thing Althar needs of a connection, and how it stands.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectCan {
    pub id: SharedString,
    /// What Althar needs it to do: Push a task's branch.
    pub text: SharedString,
    pub state: CanState,
    /// What was found, at the line's end: balazs, northwind, Developer.
    #[serde(default)]
    pub fact: Option<SharedString>,
    /// Why not, or why it can't be known, under it.
    #[serde(default)]
    pub why: Option<SharedString>,
}

/// What a connection can do: each thing Althar needs, ticked, being asked, not, or not known, with what was found or
/// why not.
#[derive(IntoElement)]
pub struct ConnectChecks {
    id: ElementId,
    label: SharedString,
    items: Vec<ConnectCan>,
}

impl ConnectChecks {
    /// `label` is what the list is, for a screen reader: What GitHub lets Althar do.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        items: Vec<ConnectCan>,
    ) -> ConnectChecks {
        ConnectChecks {
            id: id.into(),
            label: label.into(),
            items,
        }
    }
}

impl RenderOnce for ConnectChecks {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.connect_checks;
        // Busy while a line is being checked: said as the element's `aria-busy`, which a play reads. Chromium's tree
        // gives a list no busy state, so the node says none.
        let busy = self
            .items
            .iter()
            .any(|item| item.state == CanState::Checking);
        let mut list = el(&STYLES, "cans")
            .tag("ul")
            .when(busy, |list| list.attr("aria-busy", "true"))
            .on(div()
                .id(self.id.clone())
                .role(Role::List)
                .aria_label(self.label))
            .observed();
        for item in self.items {
            let (class, said) = match item.state {
                CanState::Can => ("can isCan", t.can),
                CanState::Cannot => ("can isCannot", t.cannot),
                CanState::Unknown => ("can isUnknown", t.unknown),
                CanState::Checking => ("can isChecking", t.checking),
                CanState::Waiting => ("can isWaiting", t.waiting),
            };
            let item_id = sub(&self.id, format!("item-{}", item.id));
            let glyph = match item.state {
                CanState::Can => El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Check).size(12.)),
                CanState::Cannot => el(&STYLES, "no").tag("span").text("!"),
                CanState::Unknown => el(&STYLES, "unknown").tag("span"),
                CanState::Checking => El::new()
                    .element(Spinner::new(sub(&item_id, "spinner")).size(SpinnerSize::Small)),
                CanState::Waiting => el(&STYLES, "todo").tag("span"),
            };
            list = list.child(
                el(&STYLES, class)
                    .tag("li")
                    .on(div().id(item_id).role(Role::ListItem))
                    .observed()
                    .child(
                        el(&STYLES, "glyph")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .child(glyph),
                    )
                    .child(
                        el(&STYLES, "words")
                            .tag("span")
                            .child(
                                el(&STYLES, "canText")
                                    .tag("span")
                                    .text(item.text)
                                    .element(VisuallyHidden::new(format!(", {said}"))),
                            )
                            .when_some(item.why, |words, why| {
                                words.child(el(&STYLES, "why").tag("span").text(why))
                            }),
                    )
                    .when_some(item.fact, |can, fact| {
                        can.child(el(&STYLES, "canFact").tag("span").text(fact))
                    }),
            );
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::observe::Node;
    use gpui_kit::{IntoElement, ParentElement as _, Role};

    use super::{ConnectActions, ConnectCode, ConnectField, ConnectPermission, ConnectPerms};
    use crate::harness::{app, click, nodes, open};

    fn named<'a>(nodes: &'a [Node], role: Role, name: &str) -> &'a Node {
        nodes
            .iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("no {role:?} named {name}"))
    }

    #[test]
    fn copies_a_code_with_the_clipboard_the_host_gives() {
        let written = Rc::new(RefCell::new(Vec::new()));
        let mut app = app();
        let said = written.clone();
        let cx = open(&mut app, move |_, _| {
            let said = said.clone();
            ConnectCode::new("code", "WDJB-MJHT")
                .write(move |text, _| {
                    said.borrow_mut().push(text.to_string());
                    Ok(())
                })
                .into_any_element()
        });
        let copy = named(&nodes(cx), Role::Button, "Copy the code")
            .bounds
            .center();
        click(copy, cx);
        assert_eq!(*written.borrow(), ["WDJB-MJHT"]);
    }

    #[test]
    fn checks_nothing_more_while_what_is_in_its_field_is_being_checked() {
        let sent = Rc::new(RefCell::new(0));
        let mut app = app();
        let counted = sent.clone();
        let cx = open(&mut app, move |_, _| {
            let counted = counted.clone();
            ConnectField::new("busy", "Token", "ghp_x")
                .submit("Check")
                .busy(true)
                .on_submit(move |_, _| *counted.borrow_mut() += 1)
                .into_any_element()
        });
        let check = named(&nodes(cx), Role::Button, "Check").bounds.center();
        click(check, cx);
        assert_eq!(*sent.borrow(), 0);
    }

    /// A token sent is wiped from its field, and an email found after the field came is in it.
    #[test]
    fn its_field_holds_what_the_flow_says_as_it_changes() {
        let said = Rc::new(RefCell::new("ghp_x"));
        let mut app = app();
        let now = said.clone();
        let cx = open(&mut app, move |_, _| {
            ConnectField::new("field", "Token", *now.borrow()).into_any_element()
        });
        let held = |cx: &mut gpui_kit::VisualTestContext| {
            let nodes = nodes(cx);
            let field = named(&nodes, Role::TextInput, "Token");
            field.node.value().unwrap_or_default().to_owned()
        };
        assert_eq!(held(cx), "ghp_x");
        *said.borrow_mut() = "";
        crate::harness::frame(cx);
        assert_eq!(held(cx), "");
        *said.borrow_mut() = "robin@example.com";
        crate::harness::frame(cx);
        assert_eq!(held(cx), "robin@example.com");
    }

    #[test]
    fn sends_what_is_in_its_field_when_it_is_not_being_checked() {
        let sent = Rc::new(RefCell::new(0));
        let mut app = app();
        let counted = sent.clone();
        let cx = open(&mut app, move |_, _| {
            let counted = counted.clone();
            ConnectField::new("idle", "Token", "ghp_x")
                .submit("Check")
                .on_submit(move |_, _| *counted.borrow_mut() += 1)
                .into_any_element()
        });
        let check = named(&nodes(cx), Role::Button, "Check").bounds.center();
        click(check, cx);
        assert_eq!(*sent.borrow(), 1);
    }

    #[test]
    fn sets_scopes_as_code_and_its_presses_from_the_left_where_asked() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            gpui_kit::div()
                .child(
                    ConnectPerms::new(
                        "perms",
                        vec![
                            ConnectPermission {
                                name: "repo".into(),
                                level: None,
                                why: None,
                            },
                            ConnectPermission {
                                name: "read:org".into(),
                                level: None,
                                why: None,
                            },
                        ],
                    )
                    .mono(true),
                )
                .child(
                    ConnectActions::new("actions")
                        .align(super::ConnectAlign::Start)
                        .child(althar_kit::primitives::Button::new("go", "Continue")),
                )
                .into_any_element()
        });
        let all = nodes(cx);
        named(&all, Role::Button, "Continue");
    }
}
