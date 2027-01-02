//! `setup/Charter`: `<Charter>`, `<Clause label …>`, `<CharterKey text? />`, `<RuleWord mono? />`, `<ChoiceWord …>`,
//! `<CommandToken pattern match? onRemove? />`, `<AddCommand label />`, `<NewCommand value invalid? … />` and
//! `<NewCommandHint pattern match … />`, and their stories' own `KindWord` (a kind of request as a word, which keeps
//! where it sits) and `Adding` (a command being added, which keeps what is typed and how it matches).

use althar_kit::foundations::CommandMatch;
use althar_kit_setup::charter::{
    AddCommand, Charter, CharterKey, CharterKeyProps, ChoiceWord, ChoiceWordOption,
    ChoiceWordProps, Clause, ClauseProps, CommandToken, CommandTokenProps, NewCommand,
    NewCommandHint, NewCommandHintProps, NewCommandProps, RuleWord, holds_words,
};
use althar_words::Part;
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window,
};
use serde::Deserialize;

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/Charter/Charter.tsx";
const STORIES: &str = "src/setup/Charter/Charter.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "Charter", charter);
    registry.component(MODULE, "Clause", clause);
    registry.component(MODULE, "CharterKey", charter_key);
    registry.component(MODULE, "RuleWord", rule_word);
    registry.inline(MODULE, "RuleWord");
    registry.component(MODULE, "ChoiceWord", choice_word);
    registry.inline(MODULE, "ChoiceWord");
    registry.component(MODULE, "CommandToken", command_token);
    registry.inline(MODULE, "CommandToken");
    registry.component(MODULE, "AddCommand", add_command);
    registry.inline(MODULE, "AddCommand");
    registry.component(MODULE, "NewCommand", new_command);
    registry.inline(MODULE, "NewCommand");
    registry.component(MODULE, "NewCommandHint", new_command_hint);
    registry.local(STORIES, "KindWord", kind_word);
    registry.local(STORIES, "Adding", adding);
}

/// A sentence, made of its props and the nodes in its words.
fn clause_of(props: &Props) -> Clause {
    let mut clause = Clause::new(props.id(), "").props(props.de::<ClauseProps>());
    for node in props.nodes("children") {
        clause = match node.text() {
            Some(words) => clause.words(words),
            None => clause.inline(node),
        };
    }
    if let Some(below) = props.node("below") {
        clause = clause.below(below);
    }
    clause
}

fn charter(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut charter = Charter::new(props.id());
    for node in props.nodes("children") {
        charter = if node.is(MODULE, "Clause") {
            match node.props() {
                Some(own) => charter.clause(clause_of(&own)),
                None => charter.child(node),
            }
        } else {
            charter.child(node)
        };
    }
    charter.into_any_element()
}

/// Drawn on its own, as a story that shows one sentence does.
fn clause(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    Charter::new((props.id(), "list"))
        .clause(clause_of(props))
        .into_any_element()
}

fn charter_key(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    CharterKey::new()
        .props(props.de::<CharterKeyProps>())
        .into_any_element()
}

fn rule_word(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    RuleWord::new(props.id(), props.text("children"))
        .mono(props.bool("mono"))
        .into_any_element()
}

fn choice_word(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut word = ChoiceWord::new(props.id(), props.de::<ChoiceWordProps>());
    if let Some(on) = props.handler("onChange") {
        word = word.on_change(move |value, _, _| on.call(value));
    }
    word.into_any_element()
}

fn command_token(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut token = CommandToken::new(props.id(), "").props(props.de::<CommandTokenProps>());
    if let Some(on) = props.handler("onRemove") {
        token = token.on_remove(on.listener());
    }
    token.into_any_element()
}

fn add_command(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut add = AddCommand::new(props.id(), props.text("label"));
    if let Some(on) = props.handler("onClick") {
        add = add.on_click(on.listener());
    }
    add.into_any_element()
}

fn new_command(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    NewCommand::new(props.id(), props.de::<NewCommandProps>()).into_any_element()
}

fn new_command_hint(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut hint = NewCommandHint::new(props.id(), props.de::<NewCommandHintProps>());
    if props.raw("onMatchChange").is_some() {
        hint = hint.on_match_change(|_, _, _| {});
    }
    hint.into_any_element()
}

/// Where a kind of request can sit, as the story lists them.
fn places() -> Vec<ChoiceWordOption> {
    [
        ("never", "Never", "Refused outright"),
        (
            "ask",
            "Always ask me",
            "Waits for you, whoever would answer",
        ),
        ("allow", "Always allowed", "Goes ahead without asking"),
        ("rest", "The rest", "With the rest: the coordinator decides"),
    ]
    .into_iter()
    .map(|(value, title, note)| ChoiceWordOption {
        value: value.into(),
        title: title.into(),
        note: Some(note.into()),
    })
    .collect()
}

/// `KindWord`: a kind of request as a word: the menu it opens moves it to another sentence.
fn kind_word(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let place = window.use_keyed_state((id.clone(), "place"), cx, |_, _| SharedString::from("ask"));
    let now = place.read(cx).clone();
    let on_change = props.handler("onChange");
    let word = ChoiceWord::new(
        (id, "word"),
        ChoiceWordProps {
            word: "deleting other branches".into(),
            label: "Deleting branches that aren’t the task’s".into(),
            options: places(),
            value: now,
            default_open: props.bool("defaultOpen"),
            ..ChoiceWordProps::default()
        },
    )
    .note_parts(vec![
        Part::Words("Catches ".into()),
        Part::Item("git push origin --delete old-spike".into()),
        Part::Words(" and ".into()),
        Part::Item("git push --prune".into()),
        Part::Words("; never the task’s own branch".into()),
    ])
    .on_change(move |value, _, cx| {
        place.update(cx, |place, cx| {
            *place = SharedString::from(value.to_owned());
            cx.notify();
        });
        if let Some(on_change) = &on_change {
            on_change.call(value);
        }
    });
    // Inline-level on the web: as wide as its word, in a block.
    gpui_kit::div().flex().child(word).into_any_element()
}

/// What `Adding` is given.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct AddingProps {
    error: Option<SharedString>,
    initial: SharedString,
    #[serde(rename = "match")]
    matches: Option<CommandMatch>,
}

/// `Adding`: a command being added in its sentence, with how it matches, what it holds for, and the keys under it.
fn adding(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let given = props.de::<AddingProps>();
    let pattern = window.use_keyed_state((id.clone(), "pattern"), cx, |_, _| given.initial.clone());
    let matches = window.use_keyed_state((id.clone(), "match"), cx, |_, _| {
        given.matches.unwrap_or(CommandMatch::Prefix)
    });
    let typed = pattern.read(cx).clone();
    let how = *matches.read(cx);
    let note = SharedString::from(holds_words(&typed, how));
    let described = match &given.error {
        Some(error) => SharedString::from(format!("{note} {error}")),
        None => note,
    };
    let hint = NewCommandHint::new(
        (id.clone(), "hint"),
        NewCommandHintProps {
            pattern: typed.clone(),
            matches: Some(how),
            error: given.error.clone(),
            error_id: Some("why".into()),
            note_id: Some("holds".into()),
        },
    )
    .on_match_change({
        let matches = matches.clone();
        move |next, _, cx| {
            matches.update(cx, |matches, cx| {
                *matches = next;
                cx.notify();
            })
        }
    });
    let field = NewCommand::new(
        (id.clone(), "field"),
        NewCommandProps {
            // The box grows with what is typed.
            value: typed.clone(),
            invalid: given.error.is_some(),
            aria_label: Some("A command, as it starts".into()),
        },
    )
    .described_by(described)
    .on_change(move |value, _, cx| {
        pattern.update(cx, |pattern, cx| {
            *pattern = value.clone();
            cx.notify();
        })
    });
    Charter::new((id.clone(), "list"))
        .clause(
            Clause::new((id.clone(), "clause"), "Go ahead")
                .words("They go ahead with ")
                .inline(
                    CommandToken::new((id.clone(), "token"), "bun test").on_remove(|_, _, _| {}),
                )
                .words(" and")
                .words(" ")
                .inline(field)
                .words(".")
                .below(hint),
        )
        .into_any_element()
}
