//! `setup/AddServerDialog`: adding an MCP server: its name, and the address it is reached at or the command that
//! starts it; then, if it needs them, the headers it is sent or the variables it runs with, whose values may be
//! `${VARIABLE}` references. Each problem is said at its field, and focus goes to the first. With Same servers
//! everywhere on, every agent gets it; off, the person's agents show by their marks, pressed in or out (the signed-in
//! ones pressed to begin with), and it goes into each one pressed. Opened from one often added, it comes filled in.
//! The call can fail in part, so its words show under the form.
//!
//! The first problem's field takes focus where it is a field; the agents' pills (`Press at least one agent`) don't
//! take it yet.

use std::{cell::Cell, cell::RefCell, rc::Rc};

use althar_kit::{
    css::{El, el},
    forced::{self, Kind},
    foundations::{BrandMark, Icon, IconName},
    observe::{Observe as _, ObservePart as _},
    primitives::{
        Button, ButtonVariant, Dialog, Field, FieldError, IconButton, IconButtonSize, LinkButton,
        Pressable, Problem, Segmented, SegmentedOption,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};

use super::{
    STYLES,
    tools::{NewServerView, ServerStarter, StarterWay, ToolAgentView},
};

/// A field in the module's `.mono`: on the web the class is the field's own (`className={s.mono}`), its 12px over
/// the field's 12.5px. The kit's `Field` takes no class, so the size is said to it, and the face comes down from
/// the class around it.
fn mono(field: Field) -> El {
    el(&STYLES, "mono").element(
        field
            .text_size(gpui_kit::px(12.))
            .line_height(gpui_kit::px(12. * 1.45)),
    )
}

type Do = Rc<dyn Fn(&mut Window, &mut App)>;
type OnAdd = Rc<dyn Fn(&NewServerView, Vec<SharedString>, &mut Window, &mut App)>;

/// A command line in its words, as a shell splits it: quotes keep spaces in a word. `None` where a quote isn't closed.
pub fn split_command(line: &str) -> Option<Vec<String>> {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    for ch in line.trim().chars() {
        if let Some(open) = quote {
            if ch == open {
                quote = None;
            } else {
                word.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
            started = true;
        } else if ch.is_whitespace() {
            if started {
                words.push(std::mem::take(&mut word));
            }
            word.clear();
            started = false;
        } else {
            word.push(ch);
            started = true;
        }
    }
    if quote.is_some() {
        return None;
    }
    if started {
        words.push(word);
    }
    Some(words)
}

fn is_name(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn is_variable(value: &str) -> bool {
    let mut chars = value.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn is_header(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "!#$%&'*+.^_`|~-".contains(ch))
}

fn is_address(value: &str) -> bool {
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"));
    rest.is_some_and(|rest| {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        !host.is_empty() && !value.chars().any(char::is_whitespace)
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Address,
    Command,
}

#[derive(Clone)]
struct Pair {
    id: usize,
    key: String,
    value: String,
}

/// What the form holds as it is filled in.
#[derive(Clone)]
struct Form {
    name: String,
    way: Way,
    address: String,
    command: String,
    pairs: Vec<Pair>,
    next: usize,
    picked: Vec<SharedString>,
    tried: bool,
}

/// Adding an MCP server: a name, an address or a command, its headers or variables, and which agents get it.
#[derive(IntoElement)]
pub struct AddServerDialog {
    id: ElementId,
    start: Option<ServerStarter>,
    sync: bool,
    agents: Vec<ToolAgentView>,
    taken: Vec<SharedString>,
    busy: bool,
    error: Option<SharedString>,
    on_add: Option<OnAdd>,
    on_close: Do,
}

impl AddServerDialog {
    pub fn new(
        id: impl Into<ElementId>,
        sync: bool,
        agents: Vec<ToolAgentView>,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AddServerDialog {
        AddServerDialog {
            id: id.into(),
            start: None,
            sync,
            agents,
            taken: Vec::new(),
            busy: false,
            error: None,
            on_add: None,
            on_close: Rc::new(on_close),
        }
    }

    /// One often added, to fill the form in.
    pub fn start(mut self, start: Option<ServerStarter>) -> AddServerDialog {
        self.start = start;
        self
    }

    /// Names already used by a server of the person's.
    pub fn taken(mut self, taken: Vec<SharedString>) -> AddServerDialog {
        self.taken = taken;
        self
    }

    pub fn busy(mut self, busy: bool) -> AddServerDialog {
        self.busy = busy;
        self
    }

    /// What the call couldn't do, in words: it may have added the server to some agents and not others.
    pub fn error(mut self, error: Option<SharedString>) -> AddServerDialog {
        self.error = error;
        self
    }

    pub fn on_add(
        mut self,
        on: impl Fn(&NewServerView, Vec<SharedString>, &mut Window, &mut App) + 'static,
    ) -> AddServerDialog {
        self.on_add = Some(Rc::new(on));
        self
    }
}

/// What is wrong with the form, in the order the fields stand: its key and words.
fn problems_of(form: &Form, sync: bool, taken: &[SharedString]) -> Vec<(String, SharedString)> {
    let t = &words().kit.setup.add_server_dialog;
    let mut problems: Vec<(String, SharedString)> = Vec::new();
    let trimmed = form.name.trim();
    if trimmed.is_empty() {
        problems.push(("name".into(), t.needs_name.into()));
    } else if !is_name(trimmed) {
        problems.push(("name".into(), t.bad_name.into()));
    } else if taken.iter().any(|one| one.as_ref() == trimmed) {
        problems.push(("name".into(), t.taken(trimmed).into()));
    }
    match form.way {
        Way::Address => {
            if form.address.trim().is_empty() {
                problems.push(("runs".into(), t.needs_address.into()));
            } else if !is_address(form.address.trim()) {
                problems.push(("runs".into(), t.bad_address.into()));
            }
        }
        Way::Command => {
            if form.command.trim().is_empty() {
                problems.push(("runs".into(), t.needs_command.into()));
            } else if split_command(&form.command).is_none() {
                problems.push(("runs".into(), t.open_quote.into()));
            }
        }
    }
    let mut seen: Vec<String> = Vec::new();
    for pair in &form.pairs {
        let key = pair.key.trim();
        if key.is_empty() && pair.value.trim().is_empty() {
            continue;
        }
        let said: Option<&str> = if key.is_empty() {
            Some(t.needs_pair_name)
        } else if form.way == Way::Command && !is_variable(key) {
            Some(t.bad_variable)
        } else if form.way == Way::Address && !is_header(key) {
            Some(t.bad_header)
        } else if seen.contains(&key.to_lowercase()) {
            Some(t.twice)
        } else {
            None
        };
        if let Some(said) = said {
            problems.push((format!("pair-{}", pair.id), said.into()));
        }
        seen.push(key.to_lowercase());
    }
    if !sync && form.picked.is_empty() {
        problems.push(("agents".into(), t.needs_agent.into()));
    }
    problems
}

impl RenderOnce for AddServerDialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.add_server_dialog;
        let tw = &words().kit.setup.tool_words;
        let id = self.id.clone();
        let (start, agents, sync) = (self.start.clone(), self.agents.clone(), self.sync);
        let form = window.use_keyed_state((id.clone(), "form"), cx, move |_, _| Form {
            name: start
                .as_ref()
                .map(|start| start.name.to_string())
                .unwrap_or_default(),
            way: match start.as_ref().map(|start| start.way) {
                Some(StarterWay::Command) => Way::Command,
                _ => Way::Address,
            },
            address: start
                .as_ref()
                .filter(|start| start.way == StarterWay::Address)
                .map(|start| start.runs.to_string())
                .unwrap_or_default(),
            command: start
                .as_ref()
                .filter(|start| start.way == StarterWay::Command)
                .map(|start| start.runs.to_string())
                .unwrap_or_default(),
            pairs: Vec::new(),
            next: 0,
            picked: agents
                .iter()
                .filter(|agent| agent.signed_in == Some(true))
                .map(|agent| agent.id.clone())
                .collect(),
            tried: false,
        });
        let asked = window.use_keyed_state((id.clone(), "focus"), cx, |_, _| {
            Rc::new(RefCell::new(None::<String>))
        });
        let focusing: Option<String> = asked.read(cx).borrow_mut().take();
        let now = form.read(cx).clone();
        let problems = problems_of(&now, sync, &self.taken);
        let shown: Vec<(String, SharedString)> = if now.tried {
            problems.clone()
        } else {
            Vec::new()
        };
        let problem_of = |key: &str| -> Option<SharedString> {
            shown
                .iter()
                .find(|(one, _)| one == key)
                .map(|(_, words)| words.clone())
        };
        let change = {
            let form = form.clone();
            move |cx: &mut App, to: Box<dyn FnOnce(&mut Form)>| {
                form.update(cx, |form, cx| {
                    to(form);
                    cx.notify();
                })
            }
        };

        let submit: Do = {
            let (form, on_add, agents, focus) = (
                form.clone(),
                self.on_add.clone(),
                self.agents.clone(),
                asked.read(cx).clone(),
            );
            let taken = self.taken.clone();
            Rc::new(move |window, cx| {
                let current = form.read(cx).clone();
                let problems = problems_of(&current, sync, &taken);
                form.update(cx, |form, cx| {
                    form.tried = true;
                    cx.notify();
                });
                if let Some((first, _)) = problems.first() {
                    *focus.borrow_mut() = Some(first.clone());
                    window.refresh();
                    return;
                }
                let given: Vec<&Pair> = current
                    .pairs
                    .iter()
                    .filter(|pair| !pair.key.trim().is_empty())
                    .collect();
                let values: std::collections::BTreeMap<SharedString, SharedString> = given
                    .iter()
                    .map(|pair| {
                        (
                            SharedString::from(pair.key.trim().to_owned()),
                            SharedString::from(pair.value.clone()),
                        )
                    })
                    .collect();
                let words = split_command(&current.command).unwrap_or_default();
                let server = match current.way {
                    Way::Address => NewServerView {
                        name: current.name.trim().to_owned().into(),
                        url: Some(current.address.trim().to_owned().into()),
                        headers: (!given.is_empty()).then_some(values),
                        ..NewServerView::default()
                    },
                    Way::Command => NewServerView {
                        name: current.name.trim().to_owned().into(),
                        command: Some(words.first().cloned().unwrap_or_default().into()),
                        args: Some(
                            words
                                .iter()
                                .skip(1)
                                .map(|word| SharedString::from(word.clone()))
                                .collect(),
                        ),
                        env: (!given.is_empty()).then_some(values),
                        ..NewServerView::default()
                    },
                };
                let to: Vec<SharedString> = match sync {
                    true => agents.iter().map(|agent| agent.id.clone()).collect(),
                    false => current.picked.clone(),
                };
                if let Some(on_add) = &on_add {
                    on_add(&server, to, window, cx);
                }
            })
        };

        let field_for = |key: &str, field: Field| -> Field {
            let field = match problem_of(key) {
                Some(said) => field.invalid(true).description(said),
                None => field,
            };
            match &focusing {
                Some(want) if want == key => field.focus_when(Rc::new(Cell::new(true))),
                _ => field,
            }
        };
        let error_of = |key: &str| -> Option<AnyElement> {
            problem_of(key).map(|said| {
                FieldError::new(
                    (id.clone(), SharedString::from(format!("{key}-error"))),
                    said,
                )
                .into_any_element()
            })
        };

        // Name.
        let name_field = {
            let change = change.clone();
            field_for(
                "name",
                Field::new((id.clone(), "name"))
                    .spell_check(false)
                    .aria_label(t.name)
                    .default_value(now.name.clone())
                    .placeholder(t.name_placeholder)
                    .on_change(move |value, _, cx| {
                        let value = value.to_string();
                        change(cx, Box::new(move |form| form.name = value));
                    }),
            )
        };
        let mut name_row = el(&STYLES, "formRow")
            .child(el(&STYLES, "formLabel").tag("label").text(t.name))
            .element(name_field);
        if let Some(error) = error_of("name") {
            name_row = name_row.element(error);
        }

        // Address or command.
        let way_bar = {
            let change = change.clone();
            Segmented::new(
                (id.clone(), "way"),
                vec![
                    SegmentedOption::new("address", t.address),
                    SegmentedOption::new("command", t.command),
                ],
                Some(
                    match now.way {
                        Way::Address => "address",
                        Way::Command => "command",
                    }
                    .into(),
                ),
            )
            .label(t.how)
            .on_change(move |value, _, cx| {
                let way = if value.as_ref() == "command" {
                    Way::Command
                } else {
                    Way::Address
                };
                change(cx, Box::new(move |form| form.way = way));
            })
        };
        let runs_field = {
            let change = change.clone();
            let (key, label, placeholder, value) = match now.way {
                Way::Address => (
                    "runs-address",
                    t.address_label,
                    t.address_placeholder,
                    now.address.clone(),
                ),
                Way::Command => (
                    "runs-command",
                    t.command_label,
                    t.command_placeholder,
                    now.command.clone(),
                ),
            };
            let way = now.way;
            field_for(
                "runs",
                Field::new((id.clone(), key))
                    .spell_check(false)
                    .aria_label(label)
                    .placeholder(placeholder)
                    .default_value(value)
                    .on_change(move |value, _, cx| {
                        let value = value.to_string();
                        change(
                            cx,
                            Box::new(move |form| match way {
                                Way::Address => form.address = value,
                                Way::Command => form.command = value,
                            }),
                        );
                    }),
            )
        };
        let mut runs_row = el(&STYLES, "formRow")
            .child(
                el(&STYLES, "formBar")
                    .child(el(&STYLES, "formLabel").tag("label").text(match now.way {
                        Way::Address => t.address_label,
                        Way::Command => t.command_label,
                    }))
                    .element(way_bar),
            )
            .child(mono(runs_field));
        if let Some(error) = error_of("runs") {
            runs_row = runs_row.element(error);
        }

        // Headers or variables.
        let address = now.way == Way::Address;
        let mut pairs = el(&STYLES, "pairs")
            .tag("fieldset")
            .on(div()
                .id((id.clone(), "pairs"))
                .role(Role::Group)
                .aria_label(if address { t.headers } else { t.env }))
            .observed()
            .child(
                El::new()
                    .tag("legend")
                    .class(&STYLES, "formLabel")
                    // A `<legend>` sits in the fieldset's border, outside its grid: the grid's 8px gap doesn't
                    // follow it, so its 6px margin is all there is (6 - 8 = -2).
                    .style("margin-bottom", "-2px")
                    .text(if address { t.headers } else { t.env }),
            );
        for (at, pair) in now.pairs.iter().enumerate() {
            let key = format!("pair-{}", pair.id);
            let pair_id = pair.id;
            let name_input = {
                let change = change.clone();
                field_for(
                    &key,
                    Field::new((
                        id.clone(),
                        SharedString::from(format!("pair-name-{pair_id}")),
                    ))
                    .spell_check(false)
                    .aria_label(t.pair_name_of(at as f64))
                    .placeholder(if address {
                        t.header_name_placeholder
                    } else {
                        t.variable_name_placeholder
                    })
                    .default_value(pair.key.clone())
                    .on_change(move |value, _, cx| {
                        let value = value.to_string();
                        change(
                            cx,
                            Box::new(move |form| {
                                if let Some(one) =
                                    form.pairs.iter_mut().find(|one| one.id == pair_id)
                                {
                                    one.key = value;
                                }
                            }),
                        );
                    }),
                )
            };
            let value_input = {
                let change = change.clone();
                Field::new((
                    id.clone(),
                    SharedString::from(format!("pair-value-{pair_id}")),
                ))
                .spell_check(false)
                .aria_label(t.pair_value_of(at as f64))
                .placeholder(if address {
                    t.header_value_placeholder
                } else {
                    t.variable_value_placeholder
                })
                .default_value(pair.value.clone())
                .on_change(move |value, _, cx| {
                    let value = value.to_string();
                    change(
                        cx,
                        Box::new(move |form| {
                            if let Some(one) = form.pairs.iter_mut().find(|one| one.id == pair_id) {
                                one.value = value;
                            }
                        }),
                    );
                })
            };
            let remove = {
                let change = change.clone();
                IconButton::new(
                    (
                        id.clone(),
                        SharedString::from(format!("pair-remove-{pair_id}")),
                    ),
                    IconName::Close,
                    t.remove_pair(at as f64),
                )
                .size(IconButtonSize::Small)
                .on_click(move |_, _, cx| {
                    change(
                        cx,
                        Box::new(move |form| form.pairs.retain(|one| one.id != pair_id)),
                    )
                })
            };
            let mut row = el(&STYLES, "pairRow").child(
                el(&STYLES, "pair")
                    .child(mono(name_input))
                    .child(mono(value_input))
                    .element(remove),
            );
            if let Some(error) = error_of(&key) {
                row = row.element(error);
            }
            pairs = pairs.child(row);
        }
        let add_pair = {
            let change = change.clone();
            LinkButton::new(
                (id.clone(), "add-pair"),
                if address {
                    t.add_header
                } else {
                    t.add_variable
                },
            )
            .on_click(move |_, _, cx| {
                change(
                    cx,
                    Box::new(|form| {
                        form.next += 1;
                        let id = form.next;
                        form.pairs.push(Pair {
                            id,
                            key: String::new(),
                            value: String::new(),
                        });
                    }),
                )
            })
        };
        let mut foot = el(&STYLES, "pairFoot").tag("span").element(add_pair);
        if !now.pairs.is_empty() {
            foot = foot.child(el(&STYLES, "quiet").tag("span").text(t.secrets));
        }
        pairs = pairs.child(foot);

        // Which agents get it.
        let who: El = if sync {
            let names: Vec<&str> = self
                .agents
                .iter()
                .map(|agent| agent.name.as_ref())
                .collect();
            el(&STYLES, "quiet")
                .tag("p")
                .text(t.every_agent(&tw.and(&names)))
        } else {
            let mut picks = el(&STYLES, "picks")
                .on(div()
                    .id((id.clone(), "picks"))
                    .role(Role::Group)
                    .aria_label(t.add_to))
                .observed();
            for agent in &self.agents {
                let on = now.picked.contains(&agent.id);
                let pick_id: ElementId =
                    (id.clone(), SharedString::from(format!("pick-{}", agent.id))).into();
                let (change, agent_id) = (change.clone(), agent.id.clone());
                let (root, pointer) = Pressable {
                    pressed: Some(on),
                    on_click: Some(Rc::new(
                        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                            let agent_id = agent_id.clone();
                            change(
                                cx,
                                Box::new(move |form| {
                                    if on {
                                        form.picked.retain(|one| one != &agent_id);
                                    } else {
                                        form.picked.push(agent_id);
                                    }
                                }),
                            )
                        },
                    )),
                    ..Pressable::new(
                        pick_id.clone(),
                        agent.name.clone(),
                        forced::take(Kind::new("button")),
                    )
                }
                .build(window, cx);
                picks = picks.child(
                    el(&STYLES, if on { "pick" } else { "pick pickOut" })
                        .tag("button")
                        .attr("aria-pressed", if on { "true" } else { "false" })
                        .id(pick_id)
                        .pointer(pointer)
                        .on(root)
                        .finish(|pick| pick.observe().into_any_element())
                        .child(
                            // Named as the web's motion names it: it fades as its agent is left out.
                            el(&STYLES, "pickMark")
                                .tag("span")
                                .on(div().id("mark"))
                                .finish(|mark| mark.part("pickMark").into_any_element())
                                .attr("aria-hidden", "true")
                                .element(match agent.brand {
                                    Some(brand) => {
                                        BrandMark::new(brand).size(13.).into_any_element()
                                    }
                                    None => Icon::new(IconName::Plug).size(13.).into_any_element(),
                                }),
                        )
                        .child(el(&STYLES, "truncate").tag("span").text(agent.name.clone())),
                );
            }
            let mut row = el(&STYLES, "formRow")
                .child(el(&STYLES, "formLabel").tag("span").text(t.add_to))
                .child(picks);
            if let Some(error) = error_of("agents") {
                row = row.element(error);
            }
            row.child(el(&STYLES, "quiet").tag("span").text(t.writes_into))
        };

        let mut formed = el(&STYLES, "form")
            .child(name_row)
            .child(runs_row)
            .child(pairs)
            .child(who);
        if let Some(error) = &self.error {
            formed = formed.element(Problem::new((id.clone(), "error"), error.clone()));
        }
        let (close, close_too) = (self.on_close.clone(), self.on_close.clone());
        let submit_here = submit.clone();
        Dialog::new((id.clone(), "dialog"), t.title, move |window, cx| {
            close(window, cx)
        })
        .width(560.)
        .tall(true)
        .holding(self.busy)
        .on_submit(move |window, cx| submit_here(window, cx))
        .actions([
            Button::new((id.clone(), "cancel"), t.cancel)
                .variant(ButtonVariant::Quiet)
                .on_click(move |_, window, cx| close_too(window, cx))
                .into_any_element(),
            Button::new((id.clone(), "add"), t.add)
                .variant(ButtonVariant::Signal)
                .submit(true)
                .busy(self.busy)
                .into_any_element(),
        ])
        .child(formed)
    }
}
