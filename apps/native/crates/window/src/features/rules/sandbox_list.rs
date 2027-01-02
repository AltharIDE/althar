//! A sandbox list, opened (the renderer's `SandboxList.tsx`): a field to add to it at the top, which says where what's
//! typed will go before it goes (or that it's there already, lighting it up), and why it can't go once Enter is pressed;
//! then its entries by what they're for ([`super::sandbox_groups`]), each a token whose program or domain stands out, so
//! what sorts them is what the eye finds.

use std::rc::Rc;

use althar_kit::aria::{Aria, AriaExt as _, Live};
use althar_kit::css::{El, Module, el};
use althar_kit::forced::{self, Kind};
use althar_kit::foundations::{Icon, IconName};
use althar_kit::observe::Observe as _;
use althar_kit::primitives::{Field, Form, Kbd, Pressable, Provide};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, KeyDownEvent, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div,
};

use super::sandbox_groups::{
    SandboxKind, command_start_of, domain_of, group_name, group_of_typed, groups_of, host_of,
    program_of, runs_outside,
};

static STYLES: Module = Module::new("renderer/features/rules/SandboxList.module.css");

/// How many a list has, in words.
pub fn count_of(list: SandboxKind, values: &[String]) -> String {
    let t = &words().app.settings.sandbox_list;
    let count = values.len() as f64;
    match list {
        SandboxKind::Commands => t.commands.count(count),
        SandboxKind::Hosts => t.hosts.count(count),
    }
}

/// What was typed, as the list keeps it; none where it can't be one of its entries.
fn entry_of(list: SandboxKind, typed: &str) -> Option<String> {
    match list {
        SandboxKind::Commands => command_start_of(typed),
        SandboxKind::Hosts => host_of(typed),
    }
}

/// Why what was typed can't go in.
fn refusal_of(list: SandboxKind, typed: &str) -> &'static str {
    let r = &words().app.settings.sandbox_list.refused;
    match list {
        SandboxKind::Hosts if typed.contains('*') => r.wild_site,
        SandboxKind::Hosts => r.not_a_site,
        SandboxKind::Commands if runs_outside(typed) => r.no_command,
        SandboxKind::Commands => r.bun,
    }
}

/// Where what sorts an entry is in it: a command's program, a whole word or the end of a path; a site's domain.
pub fn stands_out(list: SandboxKind, value: &str) -> Option<(usize, usize)> {
    let key = match list {
        SandboxKind::Commands => program_of(value).program,
        SandboxKind::Hosts => domain_of(value),
    };
    if key.is_empty() {
        return None;
    }
    let at = match list {
        SandboxKind::Hosts => value.rfind(&key)?,
        SandboxKind::Commands => {
            value
                .match_indices(&key)
                .find(|(at, _)| {
                    let starts = value[..*at]
                        .chars()
                        .next_back()
                        .is_none_or(|one| one.is_whitespace() || one == '/');
                    let ends = value[at + key.len()..]
                        .chars()
                        .next()
                        .is_none_or(char::is_whitespace);
                    starts && ends
                })?
                .0
        }
    };
    Some((at, at + key.len()))
}

fn entry(list: SandboxKind, value: &str) -> El {
    let code = El::new().tag("code");
    match stands_out(list, value) {
        None => code.text(value.to_owned()),
        Some((from, to)) => {
            let mut code = code;
            if from > 0 {
                code = code.text(value[..from].to_owned());
            }
            code = code.child(El::new().tag("b").text(value[from..to].to_owned()));
            if to < value.len() {
                code = code.text(value[to..].to_owned());
            }
            code
        }
    }
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type On = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnAdding = Rc<dyn Fn(&dyn Fn(&mut Adding))>;

/// What the field to add holds, and what was added that wasn't kept, waiting for it while it holds something else.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Adding {
    pub typed: String,
    pub unkept: Vec<String>,
    /// How often it was given what it holds, rather than typed in: the field is given it again.
    given: usize,
}

impl Adding {
    /// The field done with what it held: empty, or the first of what wasn't kept.
    fn next(&mut self) {
        self.typed = if self.unkept.is_empty() {
            String::new()
        } else {
            self.unkept.remove(0)
        };
        self.given += 1;
    }

    /// `value` wasn't kept: to add again, once the field is free.
    pub fn not_kept(&mut self, value: &str) {
        if self.typed == value || self.unkept.iter().any(|one| one == value) {
            return;
        }
        self.unkept.push(value.to_owned());
        if self.typed.is_empty() {
            self.next();
        }
    }
}

#[derive(IntoElement)]
pub struct SandboxList {
    list: SandboxKind,
    values: Vec<String>,
    adding: Adding,
    on_adding: OnAdding,
    on_add: On,
    on_remove: On,
}

impl SandboxList {
    pub fn new(
        list: SandboxKind,
        values: Vec<String>,
        adding: Adding,
        on_adding: impl Fn(&dyn Fn(&mut Adding)) + 'static,
        on_add: impl Fn(&str, &mut Window, &mut App) + 'static,
        on_remove: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> SandboxList {
        SandboxList {
            list,
            values,
            adding,
            on_adding: Rc::new(on_adding),
            on_add: Rc::new(on_add),
            on_remove: Rc::new(on_remove),
        }
    }
}

/// Whether adding what is typed was tried, and what was just added, or found there already: lit where it is.
#[derive(Default)]
struct Tried {
    tried: bool,
    lit: Option<String>,
}

impl RenderOnce for SandboxList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().app.settings.sandbox_list;
        let list = self.list;
        let label = match list {
            SandboxKind::Commands => t.commands.add,
            SandboxKind::Hosts => t.hosts.add,
        };
        let state = window.use_keyed_state("sandbox-adding", cx, |_, _| Tried::default());
        let (tried, lit) = {
            let state = state.read(cx);
            (state.tried, state.lit.clone())
        };
        let Adding { typed, given, .. } = self.adding;
        let value = entry_of(list, &typed);
        let there = value.as_ref().is_some_and(|one| self.values.contains(one));
        let goes = value
            .as_ref()
            .map(|one| group_of_typed(list, one, &self.values));
        let refused = tried && !typed.trim().is_empty() && value.is_none();
        let add: Then = {
            let (state, on_adding, on_add) =
                (state.clone(), self.on_adding.clone(), self.on_add.clone());
            let (typed, value) = (typed.clone(), value.clone());
            Rc::new(move |window, cx| {
                if typed.trim().is_empty() {
                    return;
                }
                if let Some(value) = value.as_ref().filter(|_| !there) {
                    on_add(value, window, cx);
                }
                if let Some(value) = &value {
                    on_adding(&|adding| {
                        adding.unkept.retain(|one| one != value);
                        adding.next();
                    });
                }
                state.update(cx, |state, cx| {
                    state.tried = value.is_none();
                    if value.is_some() {
                        state.lit = value.clone();
                    }
                    cx.notify();
                });
            })
        };
        let says_words = if refused {
            refusal_of(list, &typed).to_owned()
        } else {
            match &goes {
                None => String::new(),
                Some(group) if there => format!("{} {}", t.already, group_name(group)),
                Some(group) => format!("{} {}", t.goes, group_name(group)),
            }
        };
        let field = {
            let (state, on_adding) = (state.clone(), self.on_adding.clone());
            Field::new("sandbox-typed")
                .default_value(typed.clone())
                .given_again_on(given.to_string())
                .spell_check(false)
                .placeholder(label)
                .aria_label(label)
                .description(says_words)
                .invalid(refused)
                .on_change(move |value, _, cx| {
                    on_adding(&|adding| adding.typed = value.to_string());
                    state.update(cx, |state, cx| {
                        state.tried = false;
                        cx.notify();
                    });
                })
        };
        let mut says = el(&STYLES, "adderSays")
            .tag("span")
            .id("sandbox-says")
            .finish(|host| {
                host.aria(Aria {
                    live: Some(Live::Polite),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            });
        if refused {
            says = says
                .attr("data-problem", "true")
                .text(refusal_of(list, &typed));
        } else if let Some(group) = &goes {
            says = says
                .text(format!("{} ", if there { t.already } else { t.goes }))
                .child(El::new().tag("b").text(group_name(group)));
            if !there {
                says = says.text(" ").inline(Kbd::new("↵"));
            }
        }
        // Escape is done with what the field holds, where it holds something; empty, it goes on to what is around it.
        let escape = {
            let (state, on_adding) = (state.clone(), self.on_adding.clone());
            let holds = !typed.is_empty();
            move |event: &KeyDownEvent, _: &mut Window, cx: &mut App| {
                if holds && event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    on_adding(&Adding::next);
                    state.update(cx, |state, cx| {
                        state.tried = false;
                        cx.notify();
                    });
                }
            }
        };
        let adder = el(&STYLES, "adder")
            .tag("form")
            .on(div().id("sandbox-adder").capture_key_down(escape))
            .child(
                el(&STYLES, "adderIcon")
                    .tag("svg")
                    .styling(Icon::new(IconName::Plus).size(13.)),
            )
            .element(Provide::new(
                Rc::new(Form::new(add)),
                el(&STYLES, "adderField").styling(field),
            ))
            .child(says);
        let groups = groups_of(list, &self.values);
        let mut drawn = el(&STYLES, "groups");
        let none = groups.is_empty();
        for group in groups {
            let name = group_name(&group.name);
            let mut tokens = (el(&STYLES, "list").tag("ul"))
                .on(div()
                    .id(SharedString::from(format!("sandbox-list-{}", group.name)))
                    .role(Role::List))
                .observed();
            for one in &group.items {
                let id = SharedString::from(format!("sandbox-remove-{one}"));
                let label = SharedString::from(t.remove(one));
                let (on_remove, of) = (self.on_remove.clone(), one.clone());
                let (root, pointer) = Pressable {
                    on_click: Some(Rc::new(move |_, window, cx| on_remove(&of, window, cx))),
                    ..Pressable::new(
                        id.clone().into(),
                        label.clone(),
                        forced::take(Kind::new("button")),
                    )
                }
                .build(window, cx);
                tokens = tokens.child(
                    el(&STYLES, "token")
                        .tag("li")
                        .when(lit.as_ref() == Some(one), |token| {
                            token.attr("data-lit", "true")
                        })
                        .when(value.as_ref() == Some(one), |token| {
                            token.attr("data-match", "true")
                        })
                        .on(div()
                            .id(SharedString::from(format!("sandbox-token-{one}")))
                            .role(Role::ListItem))
                        .observed()
                        .child(entry(list, one))
                        .child(
                            el(&STYLES, "remove")
                                .tag("button")
                                .id(id)
                                .pointer(pointer)
                                .on(root)
                                .finish(|button| button.observe().into_any_element())
                                .glyph(Icon::new(IconName::Close).size(9.)),
                        ),
                );
            }
            drawn = drawn.child(
                el(&STYLES, "group")
                    .tag("section")
                    .when(goes.as_ref() == Some(&group.name), |section| {
                        section.attr("data-goes", "true")
                    })
                    .on(div()
                        .id(SharedString::from(format!("sandbox-group-{}", group.name)))
                        .role(Role::Region)
                        .aria_label(name.clone()))
                    .observed()
                    .child(
                        el(&STYLES, "groupName")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .text(format!("{name} "))
                            .child(
                                el(&STYLES, "count")
                                    .tag("span")
                                    .text(group.items.len().to_string()),
                            ),
                    )
                    .child(tokens),
            );
        }
        el(&STYLES, "sandbox")
            .child(adder)
            .when(!none, |sandbox| sandbox.child(drawn))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_wasnt_kept_is_there_to_add_again_after_what_was_typed_since() {
        let mut adding = Adding::default();
        adding.not_kept("pypi.org");
        assert_eq!(adding.typed, "pypi.org");
        // Refused twice, or with something else typed since: once, and after it.
        adding.typed = "crates.io".to_owned();
        for one in ["pypi.org", "github.com", "pypi.org"] {
            adding.not_kept(one);
        }
        let mut held = vec![adding.typed.clone()];
        for _ in 0..3 {
            adding.next();
            held.push(adding.typed.clone());
        }
        assert_eq!(held, ["crates.io", "pypi.org", "github.com", ""]);
    }

    #[test]
    fn what_sorts_an_entry_stands_out() {
        let out =
            |list, value: &'static str| stands_out(list, value).map(|(from, to)| &value[from..to]);
        assert_eq!(
            stands_out(SandboxKind::Commands, "$HOME/.cargo/bin/cargo run"),
            Some((17, 22))
        );
        assert_eq!(out(SandboxKind::Commands, "bunx vp test"), Some("vp"));
        assert_eq!(out(SandboxKind::Hosts, "api.acme.dev"), Some("acme.dev"));
    }
}
