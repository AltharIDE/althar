//! `setup/Accounts/AccountSignIn`: signing an account in, in its line of the list: the ways there are, then the one
//! taken as it goes (the browser, a terminal, a code, a key, a folder found), then its name.

use std::{
    cell::Cell,
    mem::{Discriminant, discriminant},
    rc::Rc,
};

use althar_kit::{
    control::focus_handle,
    css::{El, Module, el},
    fonts::{Family, input_width},
    foundations::{IconName, device::device, vocabulary::SignInWay},
    primitives::{
        Button, ButtonSize, CopyButton, Field, FieldError, Form, IconButton, IconButtonSize,
        LinkButton, Problem, Provide,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    accounts::FoundFolder,
    step_focus::{Stepped, follows_steps},
};

static STYLES: Module = Module::new("setup/Accounts/AccountSignIn.module.css");

/// `.nameField`'s `font-size: 13px`.
const NAME_FONT: f32 = 13.;

/// How wide the field that names an account is: the web's `<input size={Math.max(6, name.length + 1)}>`, which
/// Chromium makes that many letters wide ([`input_width`]), within the class's `min-width: 60px` and
/// `max-width: 220px`.
fn name_width(name: &str, scale: f32) -> f32 {
    let size = (name.chars().count() + 1).max(6);
    input_width(Family::Sans, size, NAME_FONT, scale).clamp(60., 220.)
}
/// The accounts' own module, whose line the sheet's first line is drawn as.
static ACCOUNTS: Module = Module::new("setup/Accounts/Accounts.module.css");

/// Where a sign-in stands.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AccountSignInStep {
    Choose {
        #[serde(default)]
        enterprise: Option<SharedString>,
        #[serde(default)]
        error: Option<SharedString>,
    },
    #[serde(rename_all = "camelCase")]
    Browser {
        host: SharedString,
        #[serde(default)]
        link: Option<SharedString>,
        #[serde(default)]
        paste: bool,
        #[serde(default)]
        paste_error: Option<SharedString>,
    },
    #[serde(rename_all = "camelCase")]
    Terminal {
        line: SharedString,
        opened: bool,
        #[serde(default)]
        not_yet: bool,
        #[serde(default)]
        unclear: bool,
        #[serde(default)]
        checking: bool,
    },
    Code {
        code: SharedString,
        page: SharedString,
        lasts: SharedString,
        #[serde(default)]
        opened: bool,
    },
    Key {
        #[serde(default)]
        saving: bool,
        #[serde(default)]
        error: Option<SharedString>,
    },
    Folders,
    Checking {
        #[serde(default)]
        key: bool,
    },
    Named {
        name: SharedString,
        #[serde(default)]
        who: Option<SharedString>,
        #[serde(default)]
        paid: Option<SharedString>,
        #[serde(default)]
        placed: Option<SharedString>,
        #[serde(default)]
        saving: bool,
    },
    Same {
        name: SharedString,
    },
    Failed {
        said: SharedString,
    },
}

/// The ways an agent's account can be signed in.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct AccountSignInWays {
    /// GitHub: github.com or a company's own server.
    pub enterprise: bool,
    /// Its own sign-in in the browser, by the plan's name.
    pub browser: Option<SharedString>,
    pub terminal: bool,
    pub code: bool,
    /// An API key, by the provider's name.
    pub key: Option<SharedString>,
    /// The provider's console account, by its name.
    pub console: Option<SharedString>,
    /// Folders found on this computer with a sign-in in them.
    pub found: Vec<FoundFolder>,
    /// A folder can be chosen.
    pub choose: bool,
}

/// The account being signed in again.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SigningAccount {
    pub name: SharedString,
    #[serde(default)]
    pub who: Option<SharedString>,
}

/// What a story's JSON gives the sheet, beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AccountSignInProps {
    pub agent: SharedString,
    /// Its place in the order, as its line's number.
    pub position: usize,
    #[serde(default)]
    pub account: Option<SigningAccount>,
    pub step: AccountSignInStep,
    pub ways: AccountSignInWays,
    /// Who the agent's usual place holds now, said under the ways for a new account.
    #[serde(default)]
    pub holds: Option<SharedString>,
    #[serde(default)]
    pub caution: Option<SharedString>,
}

type Do = Rc<dyn Fn(&mut Window, &mut App)>;
type Say = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
type Way = Rc<dyn Fn(SignInWay, &mut Window, &mut App)>;

/// What was done in a step's own form, for as long as the step is there: come back to, it starts afresh, and holds no
/// key or code typed before.
#[derive(Clone, Default)]
struct StepForm {
    step: Option<Discriminant<AccountSignInStep>>,
    enterprise: Option<bool>,
    host: SharedString,
    pasting: bool,
    code: SharedString,
    key: SharedString,
    /// It was sent empty.
    empty: bool,
}

/// What the sheet's own forms keep: the name being given, the server's address, the code pasted, the key, and which
/// of them was sent empty.
#[derive(Clone, Default)]
struct Kept {
    name: SharedString,
    /// The name the step last gave: a new one replaces what was typed.
    given: Option<SharedString>,
    /// The name was sent empty.
    nameless: bool,
    form: StepForm,
    /// The form just opened asks for the focus: its field takes it as it is first drawn, as the web's does.
    asked: Rc<Cell<bool>>,
    /// What is under the line, and how many have been there: each is an element of its own, as React mounts it.
    under: (&'static str, usize),
}

/// Signing an account in, in its line of the list.
///
/// Focus is on the sheet as it opens and as its step changes where what had it went, and in a form's field as it appears,
/// the name given chosen, to type over. The name is a bare `<input>` there, as wide as
/// what it holds (`size`); here it is the kit's `Field` under the same class.
#[derive(IntoElement)]
pub struct AccountSignIn {
    id: ElementId,
    props: AccountSignInProps,
    checking: Option<SharedString>,
    folder: Option<SharedString>,
    on_way: Option<Way>,
    on_enterprise: Option<Say>,
    on_open: Option<Do>,
    on_check: Option<Do>,
    on_paste: Option<Say>,
    on_key: Option<Say>,
    on_adopt: Option<Say>,
    on_choose_folder: Option<Do>,
    on_back: Option<Do>,
    on_done: Option<Say>,
    on_cancel: Option<Do>,
}

macro_rules! handler {
    ($name:ident, Do) => {
        pub fn $name(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AccountSignIn {
            self.$name = Some(Rc::new(on));
            self
        }
    };
    ($name:ident, Say) => {
        pub fn $name(
            mut self,
            on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
        ) -> AccountSignIn {
            self.$name = Some(Rc::new(on));
            self
        }
    };
}

impl AccountSignIn {
    pub fn new(id: impl Into<ElementId>, props: AccountSignInProps) -> AccountSignIn {
        AccountSignIn {
            id: id.into(),
            props,
            checking: None,
            folder: None,
            on_way: None,
            on_enterprise: None,
            on_open: None,
            on_check: None,
            on_paste: None,
            on_key: None,
            on_adopt: None,
            on_choose_folder: None,
            on_back: None,
            on_done: None,
            on_cancel: None,
        }
    }

    /// What it says while it checks, where that isn't who is signed in.
    pub fn checking_words(mut self, said: impl Into<SharedString>) -> AccountSignIn {
        self.checking = Some(said.into());
        self
    }

    /// The way that adopts a folder, by the name of the computer it is on.
    pub fn folder_words(mut self, said: impl Into<SharedString>) -> AccountSignIn {
        self.folder = Some(said.into());
        self
    }

    /// Hears the way chosen.
    pub fn on_way(
        mut self,
        on: impl Fn(SignInWay, &mut Window, &mut App) + 'static,
    ) -> AccountSignIn {
        self.on_way = Some(Rc::new(on));
        self
    }

    handler!(on_enterprise, Say);
    handler!(on_open, Do);
    handler!(on_check, Do);
    handler!(on_paste, Say);
    handler!(on_key, Say);
    handler!(on_adopt, Say);
    handler!(on_choose_folder, Do);
    handler!(on_back, Do);
    handler!(on_done, Say);
    handler!(on_cancel, Do);
}

/// A link that does `on`.
fn link(id: impl Into<ElementId>, label: impl Into<SharedString>, on: Option<Do>) -> LinkButton {
    let link = LinkButton::new(id, label);
    match on {
        Some(on) => link.on_click(move |_, window, cx| on(window, cx)),
        None => link,
    }
}

/// A small button that does `on`.
fn small(id: impl Into<ElementId>, label: impl Into<SharedString>, on: Option<Do>) -> Button {
    let button = Button::new(id, label).size(ButtonSize::Small);
    match on {
        Some(on) => button.on_click(move |_, window, cx| on(window, cx)),
        None => button,
    }
}

impl RenderOnce for AccountSignIn {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let said = &words().kit.setup.account_sign_in;
        let git_hub = &words().kit.setup.git_hub_choice;
        let id = self.id;
        let AccountSignInProps {
            agent,
            position,
            account,
            step,
            ways,
            holds,
            caution,
        } = self.props;
        let (checking, folder) = (self.checking, self.folder);
        let naming = match &step {
            AccountSignInStep::Named { name, .. } => Some(name.clone()),
            _ => None,
        };
        let first_name = naming.clone();
        let first_enterprise = match &step {
            AccountSignInStep::Choose { enterprise, .. } => enterprise.clone(),
            _ => None,
        };
        let kept = window.use_keyed_state((id.clone(), "kept"), cx, |_, _| Kept {
            name: first_name.clone().unwrap_or_default(),
            given: first_name,
            ..Kept::default()
        });
        // A name the step gives anew replaces what was typed.
        if kept.read(cx).given != naming {
            let naming = naming.clone();
            kept.update(cx, |kept, _| {
                kept.given = naming.clone();
                if let Some(name) = naming {
                    kept.name = name;
                    kept.asked.set(true);
                }
            });
        }
        let step_now = Some(discriminant(&step));
        if kept.read(cx).form.step != step_now {
            let host = first_enterprise.unwrap_or_default();
            kept.update(cx, |kept, _| {
                kept.form = StepForm {
                    step: step_now,
                    host,
                    ..StepForm::default()
                }
            });
        }
        let focus = focus_handle(&ElementId::from((id.clone(), "sheet")), window, cx);
        let stepped = follows_steps(
            (id.clone(), "steps"),
            discriminant(&step),
            true,
            &focus,
            window,
            cx,
        );
        // A form just come starts in its field: the key's, or the name it comes with.
        let starts = match &step {
            AccountSignInStep::Key { .. } | AccountSignInStep::Named { .. } => true,
            AccountSignInStep::Choose { enterprise, .. } => ways.enterprise && enterprise.is_some(),
            _ => false,
        };
        if stepped != Stepped::Stayed && starts {
            kept.read(cx).asked.set(true);
        }
        let now = kept.read(cx).clone();
        let (nameless, empty) = (now.nameless, now.form.empty);
        let update = |change: fn(&mut Kept)| -> Do {
            let kept = kept.clone();
            Rc::new(move |_: &mut Window, cx: &mut App| {
                kept.update(cx, |kept, cx| {
                    change(kept);
                    cx.notify();
                })
            })
        };
        let on_cancel = self.on_cancel;
        let on_back = self.on_back;
        let another = |key: &'static str| {
            on_back
                .clone()
                .map(|on_back| link((id.clone(), key), said.another, Some(on_back)))
        };
        let saving = matches!(step, AccountSignInStep::Named { saving: true, .. });
        // Finishing: the name it has, trimmed; an empty one says so.
        let finish: Do = {
            let (kept, on_done) = (kept.clone(), self.on_done.clone());
            Rc::new(move |window: &mut Window, cx: &mut App| {
                if saving {
                    return;
                }
                let name: SharedString = kept.read(cx).name.trim().to_owned().into();
                if name.is_empty() {
                    return kept.update(cx, |kept, cx| {
                        kept.nameless = true;
                        cx.notify();
                    });
                }
                if let Some(on_done) = &on_done {
                    on_done(name, window, cx);
                }
            })
        };
        let status: Option<SharedString> = match &step {
            AccountSignInStep::Browser { host, .. } => Some(said.approve_on(host).into()),
            AccountSignInStep::Terminal { opened, .. } => Some(
                if *opened {
                    said.in_terminal
                } else {
                    said.run_it
                }
                .into(),
            ),
            AccountSignInStep::Code { opened, page, .. } => Some(match opened {
                true => said.waiting_code.into(),
                false => said.enter_at(page).into(),
            }),
            AccountSignInStep::Checking { key } => Some(match key {
                true => said.checking_key.into(),
                false => (checking.clone()).unwrap_or_else(|| said.checking(&agent).into()),
            }),
            AccountSignInStep::Same { name } => Some(said.same(name).into()),
            AccountSignInStep::Named { who, .. } => who.clone(),
            _ => account.as_ref().and_then(|account| account.who.clone()),
        };
        let label: SharedString = match &account {
            Some(account) => said.signing_in(&account.name).into(),
            None => said.fresh.into(),
        };

        // The line: its number, its name (or the field that names it), how it stands, and the way out.
        let name_part = match &naming {
            Some(_) => {
                let typing = kept.clone();
                el(&ACCOUNTS, "name")
                    .tag("span")
                    .class(&STYLES, "naming")
                    .child(
                        el(&STYLES, "nameField")
                            .tag("input")
                            .when(nameless, |field| field.attr("aria-invalid", "true"))
                            .styling({
                                let scale = window.scale_factor();
                                let mut field = Field::new((id.clone(), "name"))
                                    .spell_check(false)
                                    .aria_label(said.name_field)
                                    .default_value(now.name.to_string())
                                    .invalid(nameless)
                                    .focus_when(now.asked.clone())
                                    .selects_on_focus()
                                    .on_change(move |value, _, cx| {
                                        let value = value.clone();
                                        typing.update(cx, |kept, cx| {
                                            kept.name = value;
                                            kept.nameless = false;
                                            cx.notify();
                                        })
                                    });
                                // The web's is a bare `<input>` under `.nameField`, not the kit's field: no frame of
                                // its own, as tall as its line, and as wide as its `size` makes it.
                                let style = field.style();
                                // Its box is the input's own, with the padding and the line under it that
                                // `.nameField` draws round it.
                                let line = NAME_FONT * 1.45;
                                style.size.height = Some(gpui_kit::px(line + 3.).into());
                                style.margin.top = Some(gpui_kit::px(-1.).into());
                                style.margin.bottom = Some(gpui_kit::px(-2.).into());
                                style.padding.top = Some(gpui_kit::px(1.).into());
                                style.padding.bottom = Some(gpui_kit::px(2.).into());
                                style.size.width =
                                    Some(gpui_kit::px(name_width(&now.name, scale)).into());
                                style.box_shadow = Some(Vec::new());
                                field.line_height(gpui_kit::px(line))
                            }),
                    )
            }
            None => el(&ACCOUNTS, "name")
                .tag("span")
                .when(account.is_none(), |name| name.class(&STYLES, "fresh"))
                .text(match &account {
                    Some(account) => account.name.clone(),
                    None => said.fresh.into(),
                }),
        };
        let status_part = el(&ACCOUNTS, "who")
            .tag("span")
            .class(&STYLES, "status")
            .live((id.clone(), "status"));
        let status_part = match (nameless && naming.is_some(), status) {
            (true, _) => {
                status_part.element(FieldError::new((id.clone(), "name-error"), said.empty_name))
            }
            (false, status) => {
                let status: SharedString = status.unwrap_or_default();
                status_part.when(!status.is_empty(), |part| part.text(status))
            }
        };
        let paid = match &step {
            AccountSignInStep::Named { paid, .. } => paid.clone(),
            _ => None,
        };
        let mut cancel = IconButton::new((id.clone(), "cancel"), IconName::Close, said.cancel)
            .size(IconButtonSize::Small);
        if let Some(on_cancel) = on_cancel.clone() {
            cancel = cancel.on_click(move |_, window, cx| on_cancel(window, cx));
        }
        let line = el(&ACCOUNTS, "line")
            .tag(if naming.is_some() { "form" } else { "div" })
            .class(&STYLES, "line")
            .child(
                el(&ACCOUNTS, "number")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .text(position.to_string()),
            )
            .child(name_part)
            .child(status_part)
            .child(
                el(&ACCOUNTS, "end")
                    .tag("span")
                    .when_some(paid, |end, paid| end.text(paid)),
            )
            .child(el(&ACCOUNTS, "menu").tag("span").element(cancel));

        // What is under the line comes in when it is another element. The web's steps share one `div`, except those
        // that are components of their own (a browser's, a key's, GitHub's choice), and a `div` that turns into a
        // `form` is another again.
        let made = match &step {
            AccountSignInStep::Browser { .. } if now.form.pasting && self.on_paste.is_some() => {
                "browser-form"
            }
            AccountSignInStep::Browser { .. } => "browser",
            AccountSignInStep::Key { .. } => "key",
            AccountSignInStep::Choose { enterprise, .. } if ways.enterprise => {
                match now.form.enterprise.unwrap_or(enterprise.is_some()) {
                    true => "github-form",
                    false => "github",
                }
            }
            _ => "under",
        };
        if now.under.0 != made {
            kept.update(cx, |kept, _| kept.under = (made, kept.under.1 + 1));
        }
        let under_id: ElementId = (
            ElementId::from((id.clone(), made)),
            kept.read(cx).under.1.to_string(),
        )
            .into();
        let under = el(&STYLES, "under")
            .id(under_id.clone())
            .on(div().id(under_id));
        // The web's `CopyButton` is its button and, after it, the span that says what became of the copy: empty,
        // it still stands in the row, a gap after the button.
        let said_copy = || El::new().tag("span").attr("aria-live", "polite");
        let row = || el(&STYLES, "row");
        let hint = |words: SharedString| el(&STYLES, "hint").tag("p").text(words);
        let way = |way: SignInWay| -> Option<Do> {
            self.on_way.clone().map(|on_way| {
                Rc::new(move |window: &mut Window, cx: &mut App| on_way(way, window, cx)) as Do
            })
        };
        // A form of one field: what it holds is sent trimmed by its button or Enter; empty, it says so.
        struct OneField {
            key: &'static str,
            label: SharedString,
            placeholder: SharedString,
            value: SharedString,
            class: &'static str,
            invalid: bool,
            /// What says why it is wrong, which describes it (`aria-describedby`).
            error: Option<SharedString>,
            /// What is typed is hidden (`type="password"`).
            masked: bool,
        }
        let asked = now.asked.clone();
        let field = |one: OneField, change: fn(&mut Kept, SharedString)| {
            let typing = kept.clone();
            // The kit's field under the sheet's class, which sets its width alone: its own box stays its own.
            el(&STYLES, one.class).styling(
                Field::new((id.clone(), one.key))
                    .aria_label(one.label.to_string())
                    .placeholder(one.placeholder.to_string())
                    .default_value(one.value.to_string())
                    .invalid(one.invalid)
                    .masked(one.masked)
                    .focus_when(asked.clone())
                    .when_some(one.error, |field, error| field.description(error))
                    .on_change(move |value, _, cx| {
                        let value = value.clone();
                        typing.update(cx, |kept, cx| {
                            change(kept, value);
                            kept.form.empty = false;
                            cx.notify();
                        })
                    }),
            )
        };
        let sends = |read: fn(&Kept) -> &SharedString, on: Option<Say>| -> Do {
            let kept = kept.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let value: SharedString = read(kept.read(cx)).trim().to_owned().into();
                if value.is_empty() {
                    return kept.update(cx, |kept, cx| {
                        kept.form.empty = true;
                        cx.notify();
                    });
                }
                if let Some(on) = &on {
                    on(value, window, cx);
                }
            })
        };
        let submit = |key: &'static str, words: &'static str, send: &Do| {
            small((id.clone(), key), words, Some(send.clone())).submit(true)
        };

        let mut form: Option<Do> = naming.is_some().then(|| finish.clone());
        let under: Option<El> = match step {
            AccountSignInStep::Choose { enterprise, error } if ways.enterprise => {
                let terminal = ways.browser.is_none();
                let using = now.form.enterprise.unwrap_or(enterprise.is_some());
                Some(match using {
                    false => under
                        .child(
                            row()
                                .element(
                                    small(
                                        (id.clone(), "continue"),
                                        git_hub.r#continue,
                                        way(if terminal {
                                            SignInWay::Terminal
                                        } else {
                                            SignInWay::Browser
                                        }),
                                    )
                                    .icon(if terminal {
                                        IconName::Terminal
                                    } else {
                                        IconName::External
                                    }),
                                )
                                .element(link(
                                    (id.clone(), "enterprise"),
                                    git_hub.use_enterprise,
                                    Some(update(|kept| {
                                        kept.form.enterprise = Some(true);
                                        kept.asked.set(true);
                                    })),
                                )),
                        )
                        .child(hint(
                            if terminal {
                                git_hub.in_terminal
                            } else {
                                git_hub.in_browser
                            }
                            .into(),
                        )),
                    true => {
                        let send = sends(|kept| &kept.form.host, self.on_enterprise.clone());
                        form = Some(send.clone());
                        let wrong = empty || error.is_some();
                        under
                            .tag("form")
                            .child(
                                row()
                                    .child(field(
                                        OneField {
                                            key: "host",
                                            masked: false,
                                            label: git_hub.address.into(),
                                            placeholder: git_hub.placeholder.into(),
                                            value: now.form.host.clone(),
                                            class: "field",
                                            invalid: wrong,
                                            error: wrong.then(|| {
                                                error.clone().unwrap_or(git_hub.empty.into())
                                            }),
                                        },
                                        |kept, value| kept.form.host = value,
                                    ))
                                    .element(submit("submit", git_hub.submit, &send))
                                    .element(link(
                                        (id.clone(), "github"),
                                        git_hub.use_git_hub,
                                        Some(update(|kept| kept.form.enterprise = Some(false))),
                                    )),
                            )
                            .map(|under| match wrong {
                                true => under.element(FieldError::new(
                                    (id.clone(), "host-error"),
                                    error.unwrap_or(git_hub.empty.into()),
                                )),
                                false => under.child(hint(git_hub.hint.into())),
                            })
                    }
                })
            }
            AccountSignInStep::Choose { .. } => {
                let fresh = account.is_none();
                let mut others: Vec<(SignInWay, SharedString)> = Vec::new();
                if ways.code {
                    others.push((SignInWay::Code, said.code.into()));
                }
                if ways.terminal && ways.browser.is_some() {
                    others.push((SignInWay::Terminal, said.terminal.into()));
                }
                if let Some(console) = ways.console.as_ref().filter(|_| fresh) {
                    others.push((SignInWay::Console, said.console(console).into()));
                }
                if let Some(key) = ways.key.as_ref().filter(|_| fresh) {
                    others.push((SignInWay::Key, said.key(key).into()));
                }
                if (!ways.found.is_empty() || ways.choose) && fresh {
                    let folder = folder.unwrap_or_else(|| device_folder().into());
                    others.push((SignInWay::Folder, folder));
                }
                let first = match (&ways.browser, ways.terminal) {
                    (Some(plan), _) => Some(
                        small(
                            (id.clone(), "first"),
                            match &account {
                                Some(account) => match &account.who {
                                    Some(who) => said.sign_in_as(who),
                                    None => said.sign_in_again.to_owned(),
                                },
                                None => said.continue_with(plan),
                            },
                            way(SignInWay::Browser),
                        )
                        .icon(IconName::External),
                    ),
                    (None, true) => Some(
                        small(
                            (id.clone(), "first"),
                            said.in_terminal_way,
                            way(SignInWay::Terminal),
                        )
                        .icon(IconName::Terminal),
                    ),
                    (None, false) => None,
                };
                let mut ways_row = row();
                let or = first.is_some() && !others.is_empty();
                if let Some(first) = first {
                    ways_row = ways_row.element(first);
                }
                if or {
                    ways_row = ways_row.child(el(&STYLES, "or").tag("span").text(said.or));
                }
                for (other, label) in others {
                    ways_row = ways_row.element(link(
                        (id.clone(), SharedString::from(format!("way-{other:?}"))),
                        label,
                        way(other),
                    ));
                }
                Some(
                    under
                        .child(ways_row)
                        .when_some(holds.filter(|_| fresh), |under, holds| {
                            under.child(hint(said.holds(&holds).into()))
                        })
                        .when_some(caution, |under, caution| under.child(hint(caution))),
                )
            }
            AccountSignInStep::Browser {
                host,
                link: address,
                paste,
                paste_error,
            } => Some(match (now.form.pasting, self.on_paste.clone()) {
                (true, Some(on_paste)) => {
                    let send = sends(|kept| &kept.form.code, Some(on_paste));
                    form = Some(send.clone());
                    let wrong = empty || paste_error.is_some();
                    let label: SharedString = said.paste_field(&host).into();
                    under
                        .tag("form")
                        .child(
                            row()
                                .child(field(
                                    OneField {
                                        key: "code",
                                        masked: false,
                                        label: label.clone(),
                                        placeholder: label,
                                        value: now.form.code.clone(),
                                        class: "field",
                                        invalid: wrong,
                                        error: wrong.then(|| match empty {
                                            true => said.empty_paste.into(),
                                            false => paste_error.clone().unwrap_or_default(),
                                        }),
                                    },
                                    |kept, value| kept.form.code = value,
                                ))
                                .element(submit("continue", said.r#continue, &send))
                                .when_some(another("another"), |row, another| row.element(another)),
                        )
                        .when(wrong, |under| {
                            under.element(FieldError::new(
                                (id.clone(), "code-error"),
                                match empty {
                                    true => said.empty_paste.into(),
                                    false => paste_error.unwrap_or_default(),
                                },
                            ))
                        })
                }
                (_, on_paste) => under.child(
                    row()
                        .when_some(address, |row, address| {
                            row.element(CopyButton::new((id.clone(), "copy-link"), address).text(
                                althar_kit::primitives::CopyText {
                                    copy: Some(said.copy_link.into()),
                                    ..Default::default()
                                },
                            ))
                            .child(said_copy())
                        })
                        .when(paste && on_paste.is_some(), |row| {
                            row.element(link(
                                (id.clone(), "paste"),
                                said.paste_code,
                                Some(update(|kept| {
                                    kept.form.pasting = true;
                                    kept.asked.set(true);
                                })),
                            ))
                        })
                        .when_some(another("another"), |row, another| row.element(another)),
                ),
            }),
            AccountSignInStep::Terminal {
                line: command,
                opened,
                not_yet,
                unclear,
                checking,
            } => Some(
                under
                    .child(match opened {
                        true => el(&STYLES, "hint")
                            .tag("p")
                            .when(not_yet, |hint| {
                                hint.child(el(&STYLES, "notYet").tag("span").text(format!(
                                    "{} ",
                                    if unclear { said.unclear } else { said.not_yet }
                                )))
                            })
                            .text(said.finish_terminal),
                        false => row()
                            .child(el(&STYLES, "command").tag("code").text(command.clone()))
                            .element(
                                CopyButton::new((id.clone(), "copy-line"), command).ghost(true),
                            )
                            .child(said_copy()),
                    })
                    .child(
                        row()
                            .when_some(self.on_check.clone(), |row, on_check| {
                                row.element(
                                    link(
                                        (id.clone(), "check"),
                                        if checking {
                                            said.checking_again
                                        } else {
                                            said.check_again
                                        },
                                        Some(on_check),
                                    )
                                    .disabled(checking),
                                )
                            })
                            .when_some(self.on_open.clone().filter(|_| opened), |row, on_open| {
                                row.element(link(
                                    (id.clone(), "terminal-again"),
                                    said.terminal_again,
                                    Some(on_open),
                                ))
                            })
                            .when_some(another("another"), |row, another| row.element(another)),
                    ),
            ),
            AccountSignInStep::Code {
                code,
                lasts,
                opened,
                ..
            } => Some(
                under.child(
                    row()
                        .child(el(&STYLES, "code").tag("span").text(code.clone()))
                        .element(
                            CopyButton::new((id.clone(), "copy-code"), code)
                                .ghost(true)
                                .text(althar_kit::primitives::CopyText {
                                    copy: Some(said.copy_code.into()),
                                    ..Default::default()
                                }),
                        )
                        .child(said_copy())
                        .when_some(self.on_open.clone().filter(|_| !opened), |row, on_open| {
                            row.element(
                                small((id.clone(), "open"), said.open_page, Some(on_open))
                                    .icon(IconName::External),
                            )
                        })
                        .child(el(&STYLES, "quiet").tag("span").text(said.lasts(&lasts)))
                        .when_some(another("another"), |row, another| row.element(another)),
                ),
            ),
            AccountSignInStep::Key { saving, error } => {
                let send = sends(|kept| &kept.form.key, self.on_key.clone());
                form = Some(send.clone());
                let wrong = empty || error.is_some();
                let label: SharedString = said
                    .key_field(ways.key.as_deref().unwrap_or_default())
                    .into();
                Some(
                    under
                        .tag("form")
                        .child(
                            row()
                                .child(field(
                                    OneField {
                                        key: "key",
                                        masked: true,
                                        label: label.clone(),
                                        placeholder: label,
                                        value: now.form.key.clone(),
                                        class: "field mono",
                                        invalid: wrong,
                                        error: wrong.then(|| match empty {
                                            true => said.empty_key.into(),
                                            false => error.clone().unwrap_or_default(),
                                        }),
                                    },
                                    |kept, value| kept.form.key = value,
                                ))
                                .element(submit("add-key", said.add_key, &send).busy(saving))
                                .when_some(another("another"), |row, another| row.element(another)),
                        )
                        .map(|under| match wrong {
                            true => under.element(FieldError::new(
                                (id.clone(), "key-error"),
                                match empty {
                                    true => said.empty_key.into(),
                                    false => error.unwrap_or_default(),
                                },
                            )),
                            false => under.child(hint(said.key_billed.into())),
                        }),
                )
            }
            AccountSignInStep::Folders => {
                let on_adopt = self.on_adopt.clone();
                Some(
                    under
                        .when(!ways.found.is_empty(), |under| {
                            let mut folders = el(&STYLES, "folders")
                                .tag("ul")
                                .on(div().id((id.clone(), "folders")).role(Role::List))
                                .observed();
                            for found in &ways.found {
                                let adopt = on_adopt.clone().map(|on_adopt| {
                                    let found = found.id.clone();
                                    Rc::new(move |window: &mut Window, cx: &mut App| {
                                        on_adopt(found.clone(), window, cx)
                                    }) as Do
                                });
                                folders = folders.child(
                                    el(&STYLES, "folder")
                                        .tag("li")
                                        .on(div()
                                            .id((id.clone(), found.id.clone()))
                                            .role(Role::ListItem))
                                        .observed()
                                        .child(
                                            el(&STYLES, "folderName")
                                                .tag("span")
                                                .text(found.name.clone()),
                                        )
                                        .child(
                                            el(&STYLES, "folderPath")
                                                .tag("span")
                                                .text(format!("{} · {}", found.folder, found.from)),
                                        )
                                        .when_some(adopt, |folder, adopt| {
                                            folder.element(link(
                                                (
                                                    id.clone(),
                                                    SharedString::from(format!(
                                                        "adopt-{}",
                                                        found.id
                                                    )),
                                                ),
                                                said.add_it,
                                                Some(adopt),
                                            ))
                                        }),
                                );
                            }
                            under.child(folders)
                        })
                        .child(
                            row()
                                .when_some(
                                    self.on_choose_folder.clone().filter(|_| ways.choose),
                                    |row, choose| {
                                        row.element(link(
                                            (id.clone(), "choose"),
                                            said.choose,
                                            Some(choose),
                                        ))
                                    },
                                )
                                .when_some(another("another"), |row, another| row.element(another)),
                        ),
                )
            }
            AccountSignInStep::Checking { .. } => None,
            AccountSignInStep::Named { placed, saving, .. } => Some(
                under
                    .class(&STYLES, "row ends")
                    .when_some(placed, |under, placed| {
                        under.child(el(&STYLES, "quiet").tag("span").text(placed))
                    })
                    .child(el(&STYLES, "gap").tag("span"))
                    .element(link((id.clone(), "leave"), said.leave, on_cancel.clone()))
                    .element(
                        small(
                            (id.clone(), "done"),
                            if account.is_some() {
                                said.done
                            } else {
                                said.add
                            },
                            Some(finish.clone()),
                        )
                        .busy(saving),
                    ),
            ),
            AccountSignInStep::Same { .. } => Some(
                under.child(hint(said.same_how.into())).child(
                    row()
                        .when(ways.code, |row| {
                            row.element(link(
                                (id.clone(), "code-way"),
                                said.code,
                                way(SignInWay::Code),
                            ))
                        })
                        .when_some(another("another"), |row, another| row.element(another)),
                ),
            ),
            AccountSignInStep::Failed { said: why } => {
                let mut problem = Problem::new((id.clone(), "failed"), why);
                if let Some(on_back) = on_back.clone() {
                    problem = problem.action(link(
                        (id.clone(), "try-again"),
                        said.try_again,
                        Some(on_back),
                    ));
                }
                Some(under.element(problem))
            }
        };

        let sheet = el(&STYLES, "signIn")
            .attr("role", "group")
            .id(id.clone())
            // Escape, from anywhere in it, cancels the sign-in (the web's `onKeyDown` on the group).
            .on(div()
                .id(id.clone())
                .role(Role::Group)
                .aria_label(label)
                .track_focus(&focus)
                .when_some(on_cancel.clone(), |sheet, on_cancel| {
                    sheet.on_key_down(move |event, window, cx| {
                        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified()
                        {
                            cx.stop_propagation();
                            on_cancel(window, cx);
                        }
                    })
                }))
            .observed()
            .child(line)
            .when_some(under, |sheet, under| sheet.child(under));
        // Enter in a field of the sheet sends its form.
        let sheet: AnyElement = match form {
            Some(submit) => Provide::new(Rc::new(Form::new(submit)), sheet).into_any_element(),
            None => sheet.into_any_element(),
        };
        sheet
    }
}

/// "A folder on this Mac": the way that adopts one, by this device's name.
fn device_folder() -> String {
    words().kit.setup.account_sign_in.folder(device().this)
}

#[cfg(test)]
mod naming {
    use super::name_width;

    /// The field is as wide as the web's `size` makes it: six letters at least, one more than its name.
    #[test]
    fn the_name_field_is_as_wide_as_its_name() {
        assert_eq!(name_width("side", 1.), 76.);
        assert_eq!(name_width("weekend", 1.), 92.);
        assert_eq!(name_width("Account 2", 1.), 108.);
        assert_eq!(name_width(" Side project ", 1.), 148.);
        assert_eq!(name_width(&"a".repeat(40), 1.), 220.);
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::{foundations::vocabulary::SignInWay, observe::Node};
    use gpui_kit::{IntoElement, Role, VisualTestContext};
    use serde_json::json;

    use super::{AccountSignIn, AccountSignInProps};
    use crate::harness::{app, click, frame, nodes, open};

    /// An account signing in, second in the order, at `step` by `ways`.
    fn props(step: serde_json::Value, ways: serde_json::Value) -> AccountSignInProps {
        serde_json::from_value(
            json!({ "agent": "Claude Code", "position": 2, "step": step, "ways": ways }),
        )
        .expect("the sheet's props read")
    }

    fn named(cx: &mut VisualTestContext, role: Role, name: &str) -> Option<Node> {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
    }

    /// The words the last frame painted, one line each.
    fn painted(cx: &mut VisualTestContext) -> Vec<String> {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect()
        })
    }

    // "offers its other ways alone, with no first button and no “or”" (`AccountSignInWays.test.tsx`).
    #[test]
    fn offers_its_other_ways_alone_with_no_first_button_and_no_or() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let mut app = app();
        let said = heard.clone();
        let cx = open(&mut app, move |_, _| {
            let said = said.clone();
            AccountSignIn::new(
                "sign-in",
                props(
                    json!({ "kind": "choose" }),
                    json!({ "key": "Anthropic API key", "console": "Anthropic Console" }),
                ),
            )
            .on_way(move |way, _, _| said.borrow_mut().push(way))
            .on_done(|_, _, _| {})
            .on_cancel(|_, _| {})
            .into_any_element()
        });
        assert!(nodes(cx).iter().all(|node| {
            node.node.role() != Role::Button
                || !node.node.label().is_some_and(|name| {
                    name.contains("Continue with") || name.contains("Sign in from a terminal")
                })
        }));
        assert!(painted(cx).iter().all(|line| line.trim() != "or"));
        let key = named(cx, Role::Button, "Anthropic API key").expect("the key's way");
        click(key.bounds.center(), cx);
        assert_eq!(*heard.borrow(), [SignInWay::Key]);
    }

    // "offers only another folder where no account switcher left one to add".
    #[test]
    fn offers_only_another_folder_where_no_account_switcher_left_one_to_add() {
        let chosen = Rc::new(RefCell::new(0));
        let mut app = app();
        let said = chosen.clone();
        let cx = open(&mut app, move |_, _| {
            let said = said.clone();
            AccountSignIn::new(
                "sign-in",
                props(json!({ "kind": "folders" }), json!({ "choose": true })),
            )
            .on_choose_folder(move |_, _| *said.borrow_mut() += 1)
            .into_any_element()
        });
        assert!(nodes(cx).iter().all(|node| node.node.role() != Role::List));
        let another = named(cx, Role::Button, "Another folder…").expect("another folder");
        click(another.bounds.center(), cx);
        assert_eq!(*chosen.borrow(), 1);
    }

    /// A step come back to starts afresh, as each of the web's is a component of its own: a key typed isn't there again, and
    /// what was wrong with one form is not said of the next.
    #[test]
    fn a_step_come_back_to_holds_nothing_typed_before() {
        let key = || json!({ "kind": "key" });
        let step = Rc::new(RefCell::new(key()));
        let mut app = app();
        let at = step.clone();
        let cx = open(&mut app, move |_, _| {
            let ways = json!({ "key": "API key" });
            AccountSignIn::new("sign-in", props(at.borrow().clone(), ways))
                .on_key(|_, _, _| {})
                .on_done(|_, _, _| {})
                .into_any_element()
        });
        let go = |next: serde_json::Value, cx: &mut VisualTestContext| {
            *step.borrow_mut() = next;
            cx.update(|window, _| window.refresh());
            frame(cx);
        };
        let field = |cx: &mut VisualTestContext| {
            (nodes(cx).into_iter())
                .find(|one| {
                    one.node
                        .label()
                        .is_some_and(|name| name.contains("API key"))
                })
                .expect("the key's field")
        };
        let said = &althar_words::words().kit.setup.account_sign_in;
        let add = named(cx, Role::Button, said.add_key).expect("Add");
        click(add.bounds.center(), cx);
        assert!(painted(cx).iter().any(|line| line == said.empty_key));
        // Named next, its name is there: nothing is wrong with it.
        go(json!({ "kind": "named", "name": "Work" }), cx);
        assert!(!painted(cx).iter().any(|line| line == said.empty_name));
        go(key(), cx);
        assert!(!painted(cx).iter().any(|line| line == said.empty_key));
        click(field(cx).bounds.center(), cx);
        cx.simulate_input("sk-secret");
        frame(cx);
        assert!(!field(cx).node.value().unwrap_or_default().is_empty());
        go(json!({ "kind": "choose" }), cx);
        go(key(), cx);
        assert_eq!(field(cx).node.value().unwrap_or_default(), "");
    }

    // "starts again from the name it comes with when it is signed in again after it stopped".
    #[test]
    fn starts_again_from_the_name_it_comes_with_when_it_is_signed_in_again_after_it_stopped() {
        let named_step = || json!({ "kind": "named", "name": "Work", "who": "you@kestrel.dev" });
        let step = Rc::new(RefCell::new(named_step()));
        let mut app = app();
        let at = step.clone();
        let cx = open(&mut app, move |_, _| {
            AccountSignIn::new("sign-in", props(at.borrow().clone(), json!({})))
                .on_done(|_, _, _| {})
                .on_cancel(|_, _| {})
                .into_any_element()
        });
        let field = |cx: &mut VisualTestContext| named(cx, Role::TextInput, "Name this account");
        click(field(cx).expect("the name's field").bounds.center(), cx);
        cx.simulate_input("ed");
        frame(cx);
        assert_ne!(field(cx).unwrap().node.value(), Some("Work"));
        let again = |next: serde_json::Value, cx: &mut VisualTestContext| {
            *step.borrow_mut() = next;
            cx.update(|window, _| window.refresh());
            frame(cx);
        };
        again(
            json!({ "kind": "failed", "said": "The sign-in page closed." }),
            cx,
        );
        assert!(field(cx).is_none());
        again(named_step(), cx);
        assert_eq!(
            field(cx).expect("the name's field").node.value(),
            Some("Work")
        );
    }

    /// Opened, the focus comes in to it, so Escape cancels it from wherever it was opened; and a form that comes has it
    /// in its field, a name it is given chosen, to type over.
    #[test]
    fn the_focus_comes_in_as_it_opens_and_into_the_field_of_a_form_that_comes() {
        let step = Rc::new(RefCell::new(json!({ "kind": "choose" })));
        let cancelled = Rc::new(RefCell::new(0));
        let mut app = app();
        app.update(gpui_kit::base::init);
        let (at, said) = (step.clone(), cancelled.clone());
        let cx = open(&mut app, move |_, _| {
            let said = said.clone();
            let ways = json!({ "key": "Anthropic API key", "console": "Anthropic Console" });
            AccountSignIn::new("sign-in", props(at.borrow().clone(), ways))
                .on_done(|_, _, _| {})
                .on_cancel(move |_, _| *said.borrow_mut() += 1)
                .into_any_element()
        });
        frame(cx);
        cx.simulate_keystrokes("escape");
        assert_eq!(*cancelled.borrow(), 1);

        let goes = |next: serde_json::Value, cx: &mut VisualTestContext| {
            *step.borrow_mut() = next;
            cx.update(|window, _| window.refresh());
            for _ in 0..3 {
                frame(cx);
            }
        };
        let holds = |name: &str, cx: &mut VisualTestContext| {
            let node = named(cx, Role::TextInput, name)
                .or_else(|| named(cx, Role::PasswordInput, name))
                .expect("the form's field");
            node.node.value().map(str::to_owned)
        };
        goes(json!({ "kind": "key" }), cx);
        cx.simulate_input("sk");
        frame(cx);
        assert!(holds("Anthropic API key", cx).is_some_and(|held| held.chars().count() == 2));
        goes(json!({ "kind": "named", "name": "Work" }), cx);
        cx.simulate_input("Home");
        frame(cx);
        assert_eq!(holds("Name this account", cx).as_deref(), Some("Home"));
    }

    #[test]
    fn says_what_checking_does_in_the_words_it_is_given() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            AccountSignIn::new("s", props(json!({ "kind": "checking" }), json!({})))
                .checking_words("Connecting elsewhere…")
                .into_any_element()
        });
        frame(cx);
        let said = painted(cx);
        assert!(
            said.iter()
                .any(|line| line.contains("Connecting elsewhere…")),
            "{said:?}"
        );
    }
}
