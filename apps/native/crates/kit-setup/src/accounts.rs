//! `setup/Accounts`: the accounts one agent can use, in the order new conversations try them.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    control::focus_handle,
    css::{El, Module, el},
    dom::refocus,
    foundations::{Icon, IconName},
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, Field, FieldError, Form, HeadingLevel,
        IconButton, IconButtonSize, LinkButton, Menu, MenuItem, MenuSeparator, MenuTone, Provide,
        Spinner, SpinnerSize,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    preferences::SettingGroup,
    said::{Bit, Said},
    setting_parts::{SettingItem, SettingItems},
};

static STYLES: Module = Module::new("setup/Accounts/Accounts.module.css");

/// Where an account's sign-in is kept: the agent's usual place, a folder of Althar's own, or one the person had.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AccountPlace {
    Usual,
    Own,
    Adopted {
        folder: SharedString,
        #[serde(default)]
        from: Option<SharedString>,
    },
}

/// How an account is paid for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Paid {
    Plan,
    Key,
}

/// How an account stands.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AccountState {
    Ready {
        #[serde(default)]
        paid: Option<Paid>,
    },
    SignedOut,
    Checking,
    /// Out of room until `back`.
    Out {
        back: SharedString,
    },
}

/// When an account's sign-in ends, as the person reads it: Mon 09:30.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AccountEnds {
    pub at: SharedString,
}

/// A provider an agent reaches through an account, with how it is paid for, and whether it refused work lately.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AccountProvider {
    pub name: SharedString,
    #[serde(default)]
    pub paid: Option<Paid>,
    #[serde(default)]
    pub refused: bool,
}

/// One account.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AccountEntry {
    pub id: SharedString,
    pub name: SharedString,
    /// What it was renamed to that didn't go through: renaming it starts from it.
    #[serde(default)]
    pub unsent: Option<SharedString>,
    pub place: AccountPlace,
    pub state: AccountState,
    #[serde(default)]
    pub who: Option<SharedString>,
    #[serde(default)]
    pub plan: Option<SharedString>,
    /// Given only within its last days, and said then in the signal's colour, before its plan's word.
    #[serde(default)]
    pub ends: Option<AccountEnds>,
    /// For an agent with a sign-in for each provider it reaches: those to say, in place of the account's one word.
    #[serde(default)]
    pub providers: Option<Vec<AccountProvider>>,
}

/// A folder found on this computer with a sign-in in it: its name, where it is, and what it is from.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FoundFolder {
    pub id: SharedString,
    pub name: SharedString,
    pub folder: SharedString,
    pub from: SharedString,
}

/// A sign-in under way, in the list: the account it is for (`None` for a new one, at `at`), and its sheet.
pub struct AccountsSignIn {
    pub account: Option<SharedString>,
    pub at: Option<usize>,
    pub node: AnyElement,
}

/// An account just removed: its name, where it was, and the way back.
pub struct Removed {
    pub name: SharedString,
    pub at: usize,
    pub on_undo: Do,
}

type OfAccount = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type Rename = Rc<dyn Fn(&SharedString, SharedString, &mut Window, &mut App)>;
type Move = Rc<dyn Fn(&SharedString, bool, &mut Window, &mut App)>;
type Do = Rc<dyn Fn(&mut Window, &mut App)>;

/// The accounts one agent can use, each a line: its place in the order, its name and who it is, how it stands, and,
/// on hover, what can be done with it. One signed out waits on the person; one being signed in gives its line to the
/// sign-in's sheet, in place.
///
/// The web gives focus back to Add once a sign-in's sheet goes (`useRefocus`), and puts it in the name's field as a
/// rename starts, with the name selected; neither is done here yet.
#[derive(IntoElement)]
pub struct Accounts {
    id: ElementId,
    agent: SharedString,
    accounts: Vec<AccountEntry>,
    heading_level: HeadingLevel,
    sign_in: Option<AccountsSignIn>,
    removed: Option<Removed>,
    on_sign_in: Option<OfAccount>,
    on_rename: Option<Rename>,
    on_move: Option<Move>,
    on_remove: Option<OfAccount>,
    on_sign_out: Option<OfAccount>,
    on_add: Option<Do>,
}

impl Accounts {
    pub fn new(
        id: impl Into<ElementId>,
        agent: impl Into<SharedString>,
        accounts: Vec<AccountEntry>,
    ) -> Accounts {
        Accounts {
            id: id.into(),
            agent: agent.into(),
            accounts,
            heading_level: HeadingLevel::H3,
            sign_in: None,
            removed: None,
            on_sign_in: None,
            on_rename: None,
            on_move: None,
            on_remove: None,
            on_sign_out: None,
            on_add: None,
        }
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> Accounts {
        self.heading_level = level;
        self
    }

    pub fn sign_in(mut self, sign_in: AccountsSignIn) -> Accounts {
        self.sign_in = Some(sign_in);
        self
    }

    pub fn removed(mut self, removed: Removed) -> Accounts {
        self.removed = Some(removed);
        self
    }

    pub fn on_sign_in(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Accounts {
        self.on_sign_in = Some(Rc::new(on));
        self
    }

    pub fn on_rename(
        mut self,
        on: impl Fn(&SharedString, SharedString, &mut Window, &mut App) + 'static,
    ) -> Accounts {
        self.on_rename = Some(Rc::new(on));
        self
    }

    /// Hears an account moved in the order: up (`true`) or down.
    pub fn on_move(
        mut self,
        on: impl Fn(&SharedString, bool, &mut Window, &mut App) + 'static,
    ) -> Accounts {
        self.on_move = Some(Rc::new(on));
        self
    }

    pub fn on_remove(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Accounts {
        self.on_remove = Some(Rc::new(on));
        self
    }

    pub fn on_sign_out(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Accounts {
        self.on_sign_out = Some(Rc::new(on));
        self
    }

    pub fn on_add(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Accounts {
        self.on_add = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for Accounts {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.accounts;
        let id = self.id;
        let count = self.accounts.len();
        let signing = self.sign_in.is_some();
        // A sign-in that closes, and took focus with it, gives it back to the way to add one.
        let add = focus_handle(&(id.clone(), "add").into(), window, cx);
        refocus((id.clone(), "refocus"), signing, &add, window, cx);
        let signing_account = self
            .sign_in
            .as_ref()
            .and_then(|sign_in| sign_in.account.clone());
        // Where a new account's sheet goes among them.
        let at = self
            .sign_in
            .as_ref()
            .filter(|sign_in| sign_in.account.is_none())
            .map(|sign_in| sign_in.at.unwrap_or(count).min(count));
        let mut sheet = self.sign_in.map(|sign_in| sign_in.node);
        let gone = self.removed.as_ref().map(|removed| removed.at.min(count));
        let none = count == 0 && !signing && self.removed.is_none();
        let mut undo_line = self.removed.map(|removed| {
            let on_undo = removed.on_undo;
            SettingItem::new(
                (id.clone(), "removed"),
                Said::element(
                    el(&STYLES, "removed")
                        .tag("span")
                        .text(t.removed(&removed.name)),
                ),
            )
            .icon(IconName::Remove)
            .control(
                LinkButton::new((id.clone(), "undo"), t.undo)
                    .on_click(move |_, window, cx| on_undo(window, cx)),
            )
            .into_any_element()
        });

        let mut group = SettingGroup::new(id.clone(), t.title)
            .heading_level(self.heading_level)
            .class(&STYLES, "accounts");
        if count > 1 {
            group = group.note(t.order);
        }
        if let Some(on_add) = self.on_add.clone().filter(|_| !none) {
            group = group.action(
                Button::new((id.clone(), "add"), t.add)
                    .variant(ButtonVariant::Quiet)
                    .size(ButtonSize::Small)
                    .icon(IconName::Plus)
                    .disabled(signing)
                    .track_focus(&add)
                    .on_click(move |_, window, cx| on_add(window, cx)),
            );
        }

        let mut items = SettingItems::new((id.clone(), "list")).label(t.label(&self.agent));
        // None yet, and none signing in nor just removed: what will be here, and the press that signs the first in.
        if none {
            let mut first = SettingItem::new((id.clone(), "none"), t.none)
                .icon(IconName::Agents)
                .detail(t.none_line(&self.agent));
            if let Some(on_add) = self.on_add {
                first = first.control(
                    Button::new((id.clone(), "first"), t.first_sign_in)
                        .size(ButtonSize::Small)
                        .on_click(move |_, window, cx| on_add(window, cx)),
                );
            }
            items = items.item(first);
        }
        let signing_id = id.clone();
        let signing_line = move |sheet: &mut Option<AnyElement>| {
            sheet.take().map(|node| {
                el(&STYLES, "signing")
                    // `contain: inline-size`, which the engine doesn't read: it takes nothing from the list's width.
                    .style("width", "0")
                    .style("min-width", "100%")
                    .tag("li")
                    .on(div()
                        .id((signing_id.clone(), "signing"))
                        .role(Role::ListItem))
                    .observed()
                    .element(node)
            })
        };
        for (index, account) in self.accounts.into_iter().enumerate() {
            if gone == Some(index)
                && let Some(line) = undo_line.take()
            {
                items = items.item(line);
            }
            if at == Some(index)
                && let Some(line) = signing_line(&mut sheet)
            {
                items = items.item(line);
            }
            if signing_account.as_ref() == Some(&account.id) {
                if let Some(line) = signing_line(&mut sheet) {
                    items = items.item(line);
                }
                continue;
            }
            let number = index + 1 + usize::from(at.is_some_and(|at| index >= at));
            items = items.item(row(
                Row {
                    id: (id.clone(), account.id.clone()).into(),
                    account,
                    number,
                    first: index == 0,
                    last: index + 1 == count,
                    busy: signing,
                    agent: self.agent.clone(),
                    on_sign_in: self.on_sign_in.clone(),
                    on_rename: self.on_rename.clone(),
                    on_move: self.on_move.clone(),
                    on_remove: self.on_remove.clone(),
                    on_sign_out: self.on_sign_out.clone(),
                },
                window,
                cx,
            ));
        }
        if gone == Some(count)
            && let Some(line) = undo_line.take()
        {
            items = items.item(line);
        }
        if at == Some(count)
            && let Some(line) = signing_line(&mut sheet)
        {
            items = items.item(line);
        }
        group.child(items)
    }
}

struct Row {
    id: ElementId,
    account: AccountEntry,
    number: usize,
    first: bool,
    last: bool,
    busy: bool,
    agent: SharedString,
    on_sign_in: Option<OfAccount>,
    on_rename: Option<Rename>,
    on_move: Option<Move>,
    on_remove: Option<OfAccount>,
    on_sign_out: Option<OfAccount>,
}

/// One account's line.
fn row(row: Row, window: &mut Window, cx: &mut App) -> SettingItem {
    let t = &words().kit.setup.accounts;
    let Row {
        id,
        account,
        number,
        first,
        last,
        busy,
        agent,
        on_sign_in,
        on_rename,
        on_move,
        on_remove,
        on_sign_out,
    } = row;
    let renaming = window.use_keyed_state((id.clone(), "renaming"), cx, |_, _| false);
    let is_renaming = *renaming.read(cx);
    let who: Option<SharedString> = account.who.clone().or(match &account.place {
        AccountPlace::Adopted { folder, from } => Some(match from {
            Some(from) => format!("{folder} · {from}").into(),
            None => folder.clone(),
        }),
        _ => None,
    });
    let signed_out = account.state == AccountState::SignedOut;
    let detail: Option<Said> = if signed_out {
        Some(Said::element(el(&STYLES, "signedOut").tag("span").text(
            match &who {
                None => t.signed_out.to_owned(),
                Some(who) => format!("{} · {who}", t.signed_out),
            },
        )))
    } else {
        match (&account.ends, &who) {
            (None, who) => who.clone().map(Said::Words),
            (Some(ends), who) => {
                let ends = Bit::Span(Box::new(
                    el(&STYLES, "ends").tag("span").text(t.ends(&ends.at)),
                ));
                Some(Said::Line(match who {
                    Some(who) => vec![ends, Bit::Words(format!(" · {who}").into())],
                    None => vec![ends],
                }))
            }
        }
    };
    let can_sign_in = on_sign_in.clone().filter(|_| !busy);
    let ready = matches!(account.state, AccountState::Ready { .. });
    let listed = account
        .providers
        .as_ref()
        .filter(|providers| !providers.is_empty() && ready);
    let refused = account
        .providers
        .as_ref()
        .is_some_and(|providers| providers.iter().any(|provider| provider.refused));
    let providers = listed.map(|listed| {
        let mut all = el(&STYLES, "providers").tag("span");
        for provider in listed {
            all = match (provider.refused, &can_sign_in) {
                (true, Some(sign_in)) => {
                    let (sign_in, account) = (sign_in.clone(), account.id.clone());
                    all.element(
                        Button::new(
                            (id.clone(), provider.name.clone()),
                            t.provider_sign_in(&provider.name),
                        )
                        .size(ButtonSize::Small)
                        .on_click(move |_, window, cx| sign_in(&account, window, cx)),
                    )
                }
                (true, None) => all.child(
                    el(&STYLES, "signedOut")
                        .tag("span")
                        .text(t.provider_out(&provider.name)),
                ),
                (false, _) => all.child(
                    el(&STYLES, "provider")
                        .tag("span")
                        .text(provider.name.clone())
                        .when_some(provider.paid, |provider, paid| {
                            provider.child(El::new().tag("span").text(match paid {
                                Paid::Plan => t.plan,
                                Paid::Key => t.key,
                            }))
                        }),
                ),
            };
        }
        all
    });
    let providers_in_control = providers.is_some() && refused && can_sign_in.is_some();
    let until = |mark: AnyElement, words: String| {
        Said::element(el(&STYLES, "until").tag("span").element(mark).text(words))
    };
    let mut providers = providers;
    let aside: Option<Said> = match &account.state {
        AccountState::Ready { paid } => match providers_in_control {
            true => None,
            false => match providers.take() {
                Some(providers) => Some(Said::element(providers)),
                None => account.plan.clone().map(Said::Words).or(paid.map(|paid| {
                    Said::from(match paid {
                        Paid::Key => t.key,
                        Paid::Plan => t.plan,
                    })
                })),
            },
        },
        AccountState::Out { back } => Some(until(
            Icon::new(IconName::Clock).size(11.).into_any_element(),
            t.out(back),
        )),
        AccountState::Checking => Some(until(
            Spinner::new((id.clone(), "checking"))
                .size(SpinnerSize::Small)
                .into_any_element(),
            t.checking.to_owned(),
        )),
        AccountState::SignedOut => None,
    };
    let control: Option<AnyElement> = match (&can_sign_in, signed_out) {
        (Some(sign_in), true) => {
            let (sign_in, account) = (sign_in.clone(), account.id.clone());
            Some(
                Button::new((id.clone(), "sign-in"), t.sign_in)
                    .size(ButtonSize::Small)
                    .on_click(move |_, window, cx| sign_in(&account, window, cx))
                    .into_any_element(),
            )
        }
        _ => providers
            .take()
            .filter(|_| providers_in_control)
            .map(IntoElement::into_any_element),
    };

    let usual = account.place == AccountPlace::Usual;
    let removable = on_remove.clone().filter(|_| !busy);
    let again = on_sign_in.clone().filter(|_| !signed_out && !busy);
    let signs_out = on_sign_out
        .clone()
        .filter(|_| usual && !signed_out && account.state != AccountState::Checking && !busy);
    let has_menu = again.is_some()
        || on_rename.is_some()
        || on_move.is_some()
        || removable.is_some()
        || signs_out.is_some();
    let menu = has_menu.then(|| {
        let more = t.more(&account.name);
        let rename_state = renaming.clone();
        let mut menu = Menu::new(
            (id.clone(), "menu"),
            IconButton::new((id.clone(), "more"), IconName::More, more.clone())
                .size(IconButtonSize::Small),
            more,
        )
        .align(Align::End)
        .width(260.)
        .return_focus(move |cx| !*rename_state.read(cx));
        if let Some(again) = again {
            let account = account.id.clone();
            let mut item = MenuItem::new(t.sign_in_again)
                .icon(IconName::External)
                .on_select(move |_, window, cx| again(&account, window, cx));
            if usual {
                item = item.description(t.sign_in_again_usual(&agent));
            }
            menu = menu.child(item);
        }
        if on_rename.is_some() {
            let renaming = renaming.clone();
            menu = menu.child(MenuItem::new(t.rename).icon(IconName::Pencil).on_select(
                move |_, _, cx| {
                    renaming.update(cx, |renaming, cx| {
                        *renaming = true;
                        cx.notify();
                    })
                },
            ));
        }
        if let Some(on_move) = &on_move {
            let (up, down) = (on_move.clone(), on_move.clone());
            let (up_account, down_account) = (account.id.clone(), account.id.clone());
            menu = menu
                .child(
                    MenuItem::new(t.up)
                        .icon(IconName::Up)
                        .disabled(first)
                        .on_select(move |_, window, cx| up(&up_account, true, window, cx)),
                )
                .child(
                    MenuItem::new(t.down)
                        .icon(IconName::Down)
                        .disabled(last)
                        .on_select(move |_, window, cx| down(&down_account, false, window, cx)),
                );
        }
        if removable.is_some() || signs_out.is_some() {
            menu = menu.child(MenuSeparator::new());
        }
        if let Some(sign_out) = signs_out {
            let account = account.id.clone();
            menu = menu.child(
                MenuItem::new(t.sign_out)
                    .icon(IconName::Remove)
                    .tone(MenuTone::Danger)
                    .description(t.sign_out_usual(&agent))
                    .on_select(move |_, window, cx| sign_out(&account, window, cx)),
            );
        }
        if let Some(remove) = removable {
            let account_id = account.id.clone();
            menu = menu.child(
                MenuItem::new(t.remove)
                    .icon(IconName::Remove)
                    .tone(MenuTone::Danger)
                    .description(match &account.place {
                        AccountPlace::Usual => t.remove_usual(&agent),
                        AccountPlace::Own => t.remove_own.to_owned(),
                        AccountPlace::Adopted { .. } => t.remove_adopted.to_owned(),
                    })
                    .on_select(move |_, window, cx| remove(&account_id, window, cx)),
            );
        }
        menu
    });

    let name: Said = match (is_renaming, on_rename) {
        (true, Some(on_rename)) => Said::element(rename_form(
            (id.clone(), "rename").into(),
            account.id.clone(),
            account.unsent.clone().unwrap_or(account.name.clone()),
            on_rename,
            renaming,
            window,
            cx,
        )),
        _ => Said::element(
            El::new()
                .tag("span")
                .attr("title", account.name.clone())
                .text(account.name.clone()),
        ),
    };
    let mut item = SettingItem::new(id, name).mark(
        el(&STYLES, "place")
            .tag("span")
            .attr("aria-hidden", "true")
            .text(number.to_string()),
    );
    if signed_out {
        item = item.class(&STYLES, "yours");
    }
    if matches!(account.state, AccountState::Out { .. }) {
        item = item.class(&STYLES, "resting");
    }
    if let Some(detail) = detail {
        item = item.detail(detail);
    }
    if let Some(aside) = aside {
        item = item.aside(aside);
    }
    if let Some(menu) = menu {
        item = item.actions(menu);
    }
    if let Some(control) = control {
        item = item.control(control);
    }
    item
}

/// The name, being changed: a field with the name in it; Enter keeps what it holds, trimmed, an empty one says so.
fn rename_form(
    id: ElementId,
    account: SharedString,
    name: SharedString,
    on_rename: Rename,
    renaming: gpui_kit::Entity<bool>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = &words().kit.setup.accounts;
    let leaving = renaming.clone();
    let kept = window.use_keyed_state((id.clone(), "value"), cx, |_, _| (name.clone(), false));
    let (_, empty) = kept.read(cx).clone();
    let (submitting, typing) = (kept.clone(), kept);
    let submit = Rc::new(move |window: &mut Window, cx: &mut App| {
        let value: SharedString = submitting.read(cx).0.trim().to_owned().into();
        if value.is_empty() {
            return submitting.update(cx, |kept, cx| {
                kept.1 = true;
                cx.notify();
            });
        }
        on_rename(&account, value, window, cx);
        renaming.update(cx, |renaming, cx| {
            *renaming = false;
            cx.notify();
        });
    });
    // Renaming starts in the field, chosen from the menu, its name chosen whole.
    let shown = window.use_keyed_state((id.clone(), "shown"), cx, |_, _| false);
    let asked = Rc::new(Cell::new(!*shown.read(cx)));
    shown.update(cx, |shown, _| *shown = true);
    let field = Field::new((id.clone(), "field"))
        .focus_when(asked)
        .selects_on_focus()
        .attr("data-own-escape", "")
        .aria_label(t.name_field)
        .default_value(name.to_string())
        .invalid(empty)
        .on_change(move |value, _, cx| {
            let value = value.clone();
            typing.update(cx, |kept, cx| {
                *kept = (value, false);
                cx.notify();
            })
        });
    let form = el(&STYLES, "rename")
        .tag("form")
        .id((id.clone(), "form"))
        // Escape leaves the name as it was.
        .on(div()
            .id((id.clone(), "form"))
            .on_key_down(move |event, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    leaving.update(cx, |renaming, cx| {
                        *renaming = false;
                        cx.notify();
                    });
                }
            }))
        .child(el(&STYLES, "renameField").tag("input").styling(field))
        .when(empty, |form| {
            form.element(FieldError::new((id, "error"), t.empty_name))
        });
    Provide::new(Rc::new(Form::new(submit)), form).into_any_element()
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::observe::Node;
    use gpui_kit::{IntoElement, Role, VisualTestContext};
    use serde_json::json;

    use super::{AccountEntry, AccountState, Accounts, AccountsSignIn, Removed};
    use crate::account_sign_in::AccountSignIn;
    use crate::harness::{app, click, frame, keys, nodes, open};

    /// `ACCOUNTS`, as the stories' fixture has them.
    fn accounts() -> Vec<AccountEntry> {
        serde_json::from_value(json!([
            {
                "id": "acc_usual", "name": "Personal", "place": { "kind": "usual" },
                "state": { "kind": "ready", "paid": "plan" }, "who": "you@kestrel.dev", "plan": "ChatGPT Pro",
            },
            {
                "id": "acc_work", "name": "Northwind", "place": { "kind": "own" },
                "state": { "kind": "ready", "paid": "plan" }, "who": "dana@northwind.io", "plan": "ChatGPT Team",
            },
            {
                "id": "acc_client", "name": "Client",
                "place": { "kind": "adopted", "folder": "~/.codex-client", "from": "codex-profiles" },
                "state": { "kind": "out", "back": "14:00" },
            },
            { "id": "acc_side", "name": "side", "place": { "kind": "own" }, "state": { "kind": "signedOut" } },
            {
                "id": "acc_key", "name": "API key", "place": { "kind": "own" },
                "state": { "kind": "ready", "paid": "key" }, "who": "OpenAI key ····4f2a",
            },
        ]))
        .expect("the accounts read")
    }

    fn find(nodes: &[Node], role: Role, name: &str) -> Option<Node> {
        nodes
            .iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
            .cloned()
    }

    fn named(cx: &mut VisualTestContext, role: Role, name: &str) -> Node {
        find(&nodes(cx), role, name).unwrap_or_else(|| panic!("no {role:?} named {name}"))
    }

    fn count(cx: &mut VisualTestContext, role: Role, name: &str) -> usize {
        nodes(cx)
            .iter()
            .filter(|node| node.node.role() == role && node.node.label() == Some(name))
            .count()
    }

    /// What each line of the list says, its words joined.
    fn items(cx: &mut VisualTestContext) -> Vec<String> {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, _| {
            let lines = althar_kit::observe::painted_text(window);
            althar_kit::observe::nodes(window)
                .iter()
                .filter(|node| node.node.role() == Role::ListItem)
                .map(|node| {
                    lines[node.lines.clone()]
                        .iter()
                        .map(|line| line.text.to_string())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect()
        })
    }

    type Heard = Rc<RefCell<Vec<String>>>;

    // "is signed out, signed in again or removed from its menu, each saying what becomes of the agent’s own"
    // (`AccountsUsualSignOut.test.tsx`).
    #[test]
    fn the_usual_folders_account_is_signed_out_signed_in_again_or_removed_from_its_menu() {
        let heard = Heard::default();
        let mut app = app();
        let said = heard.clone();
        let cx = open(&mut app, move |_, _| {
            let said = said.clone();
            Accounts::new("accounts", "Codex", accounts())
                .on_sign_in(|_, _, _| {})
                .on_remove(|_, _, _| {})
                .on_sign_out(move |id, _, _| said.borrow_mut().push(id.to_string()))
                .into_any_element()
        });
        let more = named(cx, Role::Button, "More for Personal").bounds.center();
        click(more, cx);
        assert_eq!(
            named(cx, Role::MenuItem, "Sign in again")
                .node
                .description(),
            Some("Codex's own command switches too")
        );
        assert_eq!(
            named(cx, Role::MenuItem, "Remove").node.description(),
            Some("Codex's own sign-in stays")
        );
        let sign_out = named(cx, Role::MenuItem, "Sign out");
        assert_eq!(
            sign_out.node.description(),
            Some("Signs out Codex's own command too")
        );
        click(sign_out.bounds.center(), cx);
        assert_eq!(*heard.borrow(), ["acc_usual"]);
    }

    /// Its sign-in closed with the focus in it, the way to add one has it again: Enter adds another.
    #[test]
    fn a_sign_in_that_closes_gives_the_focus_back_to_the_way_to_add_one() {
        let signing = Rc::new(std::cell::Cell::new(false));
        let mut app = app();
        app.update(gpui_kit::base::init);
        let at = signing.clone();
        let cx = open(&mut app, move |_, _| {
            let (adds, cancels) = (at.clone(), at.clone());
            let list = Accounts::new("accounts", "Codex", accounts()).on_add(move |window, _| {
                adds.set(true);
                window.refresh();
            });
            match at.get() {
                true => list.sign_in(AccountsSignIn {
                    account: None,
                    at: None,
                    node: AccountSignIn::new(
                        "sign-in",
                        serde_json::from_value(json!({
                            "agent": "Codex", "position": 6, "step": { "kind": "choose" }, "ways": {},
                        }))
                        .expect("the sheet's props"),
                    )
                    .on_cancel(move |window, _| {
                        cancels.set(false);
                        window.refresh();
                    })
                    .into_any_element(),
                }),
                false => list,
            }
            .into_any_element()
        });
        let add = named(cx, Role::Button, "Add an account").bounds.center();
        click(add, cx);
        assert!(signing.get());
        for (key, open) in [("escape", false), ("enter", true), ("escape", false)] {
            frame(cx);
            keys(key, cx);
            assert_eq!(signing.get(), open, "{key}");
        }
    }

    // "leaves any other account to be removed, as before".
    #[test]
    fn leaves_any_other_account_to_be_removed_as_before() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Accounts::new("accounts", "Codex", accounts())
                .on_sign_in(|_, _, _| {})
                .on_remove(|_, _, _| {})
                .on_sign_out(|_, _, _| {})
                .into_any_element()
        });
        let more = named(cx, Role::Button, "More for Northwind")
            .bounds
            .center();
        click(more, cx);
        named(cx, Role::MenuItem, "Remove");
        assert_eq!(count(cx, Role::MenuItem, "Sign out"), 0);
        assert_eq!(
            named(cx, Role::MenuItem, "Sign in again")
                .node
                .description(),
            None
        );
    }

    // "offers no sign-out where the agent has no command that signs out, nor once it is signed out".
    #[test]
    fn offers_no_sign_out_where_the_agent_has_no_command_that_signs_out_nor_once_it_is_signed_out()
    {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Accounts::new("accounts", "Codex", accounts())
                .on_sign_in(|_, _, _| {})
                .on_remove(|_, _, _| {})
                .into_any_element()
        });
        let more = named(cx, Role::Button, "More for Personal").bounds.center();
        click(more, cx);
        named(cx, Role::MenuItem, "Sign in again");
        assert_eq!(count(cx, Role::MenuItem, "Sign out"), 0);
        keys("escape", cx);

        let signed_out = || {
            let mut accounts = accounts();
            accounts[0].state = AccountState::SignedOut;
            accounts
        };
        // Signed out, its line signs it in, and its menu only removes it.
        let mut app = crate::harness::app();
        let cx = open(&mut app, move |_, _| {
            Accounts::new("accounts", "Codex", signed_out())
                .on_sign_in(|_, _, _| {})
                .on_sign_out(|_, _, _| {})
                .into_any_element()
        });
        assert_eq!(count(cx, Role::Button, "Sign in"), 2);
        assert_eq!(count(cx, Role::Button, "More for Personal"), 0);
        let mut app = crate::harness::app();
        let cx = open(&mut app, move |_, _| {
            Accounts::new("accounts", "Codex", signed_out())
                .on_sign_in(|_, _, _| {})
                .on_remove(|_, _, _| {})
                .on_sign_out(|_, _, _| {})
                .into_any_element()
        });
        let more = named(cx, Role::Button, "More for Personal").bounds.center();
        click(more, cx);
        named(cx, Role::MenuItem, "Remove");
        assert_eq!(count(cx, Role::MenuItem, "Sign out"), 0);
    }

    // "stands in its place a moment, with Undo, and keeps the list over the empty state while it is the last".
    #[test]
    fn an_account_just_removed_stands_in_its_place_a_moment_with_undo() {
        let undone = Rc::new(RefCell::new(0));
        let rest = || {
            let mut accounts = accounts();
            accounts.retain(|account| account.id != "acc_work");
            accounts
        };
        let shown = |agent: &'static str,
                     accounts: Vec<AccountEntry>,
                     removed: Option<(&'static str, usize)>| {
            let undone = undone.clone();
            move |_: &mut gpui_kit::Window, _: &mut gpui_kit::App| {
                let list = Accounts::new("accounts", agent, accounts.clone());
                match removed {
                    None => list,
                    Some((name, at)) => {
                        let undone = undone.clone();
                        list.removed(Removed {
                            name: name.into(),
                            at,
                            on_undo: Rc::new(move |_, _| *undone.borrow_mut() += 1),
                        })
                    }
                }
                .into_any_element()
            }
        };
        let mut app = app();
        let cx = open(&mut app, shown("Codex", rest(), Some(("Northwind", 1))));
        assert!(items(cx)[1].contains("Removed Northwind"));
        let undo = named(cx, Role::Button, "Undo").bounds.center();
        click(undo, cx);
        assert_eq!(*undone.borrow(), 1);
        // Where it stood past the end of a shorter list, it goes last.
        let mut app = crate::harness::app();
        let first = rest().into_iter().take(1).collect();
        let cx = open(&mut app, shown("Codex", first, Some(("Northwind", 5))));
        assert!(items(cx).last().unwrap().contains("Removed Northwind"));
        let mut app = crate::harness::app();
        let cx = open(&mut app, shown("OpenCode", vec![], Some(("main", 0))));
        let said = items(cx).join("\n");
        assert!(said.contains("Removed main"));
        assert!(!said.contains("No accounts yet"));
        let mut app = crate::harness::app();
        let cx = open(&mut app, shown("OpenCode", vec![], None));
        assert!(items(cx).join("\n").contains("No accounts yet"));
    }

    #[test]
    fn renaming_starts_from_the_name_that_didnt_go_through() {
        let heard = Heard::default();
        let mut app = app();
        let said = heard.clone();
        let cx = open(&mut app, move |_, _| {
            let said = said.clone();
            let mut accounts = accounts();
            accounts[1].unsent = Some("Work".into());
            Accounts::new("accounts", "Codex", accounts)
                .on_rename(move |id, name, _, _| said.borrow_mut().push(format!("{id} {name}")))
                .into_any_element()
        });
        let more = named(cx, Role::Button, "More for Northwind")
            .bounds
            .center();
        click(more, cx);
        let rename = named(cx, Role::MenuItem, "Rename").bounds.center();
        click(rename, cx);
        frame(cx);
        let field = named(cx, Role::TextInput, "Name");
        assert_eq!(field.node.value(), Some("Work"));
        keys("enter", cx);
        assert_eq!(*heard.borrow(), ["acc_work Work"]);
    }
}
