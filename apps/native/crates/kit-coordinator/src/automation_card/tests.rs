//! The stories' plays (`AutomationCard.stories.tsx`), which are the web's tests of it, as a person presses and types
//! in a window.

use std::{cell::RefCell, rc::Rc, time::Duration};

use althar_kit::{ActiveTheme as _, Appearance, Theme, observe::Node, text::Typed as _};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, IntoElement, KeyDownEvent, KeyUpEvent, Keystroke,
    Modifiers, ParentElement as _, Render, Role, Styled as _, TestAppContext, TestDispatcher,
    VisualTestContext, Window, div, px,
};

use althar_kit::primitives::SelectOption;

use super::{another::Time, *};

type Draw = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;
type Log = Rc<RefCell<Vec<String>>>;

struct Harness {
    draw: Draw,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        div()
            .size_full()
            .p(px(16.))
            .root_type(&theme)
            .flex()
            .items_start()
            .child(div().w(px(660.)).child((self.draw)(window, cx)))
    }
}

fn open(
    app: &mut TestAppContext,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> &mut VisualTestContext {
    app.update(|cx| {
        gpui_kit::base::init(cx);
        althar_kit::fonts::load(cx);
        Theme::set(Appearance::Light, cx);
    });
    let (_, cx) = app.add_window_view(|window, cx| {
        let view = cx.new(|_| Harness {
            draw: Box::new(draw),
        });
        gpui_kit::base::Root::new(view, window, cx)
    });
    // Focus going out is heard only in the window the person is in.
    cx.update(|window, _| window.activate_window());
    settle(cx);
    cx
}

fn app() -> TestAppContext {
    TestAppContext::build(TestDispatcher::new(0), None)
}

fn frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        althar_kit::observe::begin_frame(window);
        window.keep_painted_text(true);
        window.simulate_next_frame(cx);
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn settle(cx: &mut VisualTestContext) {
    frame(cx);
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    frame(cx);
    frame(cx);
}

fn nodes(cx: &mut VisualTestContext) -> Vec<Node> {
    cx.update(|window, _| althar_kit::observe::nodes(window))
}

fn find(role: Role, name: &str, cx: &mut VisualTestContext) -> Option<Node> {
    nodes(cx)
        .into_iter()
        .find(|node| node.node.role() == role && node.node.label() == Some(name))
}

fn node(role: Role, name: &str, cx: &mut VisualTestContext) -> Node {
    find(role, name, cx).unwrap_or_else(|| {
        let all: Vec<_> = nodes(cx)
            .iter()
            .map(|node| (node.node.role(), node.node.label().map(str::to_owned)))
            .collect();
        panic!("no {role:?} named {name:?} in {all:?}")
    })
}

fn press(role: Role, name: &str, cx: &mut VisualTestContext) {
    let at = node(role, name, cx).bounds.center();
    cx.simulate_click(at, Modifiers::none());
    settle(cx);
}

fn button(name: &str, cx: &mut VisualTestContext) {
    press(Role::Button, name, cx);
}

fn key(key: &str, cx: &mut VisualTestContext) {
    let keystroke =
        cx.update(|_, cx| Keystroke::parse_with_os(key, cx.platform_info().os).unwrap());
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    settle(cx);
}

fn typed(words: &str, cx: &mut VisualTestContext) {
    cx.simulate_input(words);
    settle(cx);
}

/// Whether the window painted `words`, in one line.
fn shows(words: &str, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| {
        althar_kit::observe::painted_text(window)
            .iter()
            .any(|painted| painted.text.contains(words))
    })
}

fn choice(value: &str, label: &str) -> AutomationChoice {
    AutomationChoice {
        value: value.to_owned().into(),
        label: label.to_owned().into(),
        ..AutomationChoice::default()
    }
}

fn data() -> AutomationCardProps {
    AutomationCardProps {
        name: "Nightly bump".into(),
        project: "Kestrel".into(),
        prompt: "Bump the dependencies.".into(),
        when: vec![AutomationStart {
            value: "time".into(),
            label: "On a schedule".into(),
            choices: vec![
                choice("weekdays", "Every weekday at 9:00"),
                choice("nightly", "Every night at 2:00"),
            ],
            timed: true,
        }],
        when_value: "nightly".into(),
        when_words: "Every night at 2:00".into(),
        next: Some("tonight at 2:00".into()),
        ends: vec![
            choice("draft", "Open a draft pull request"),
            choice("review", "Review each new pull request"),
        ],
        ends_value: "draft".into(),
        time: Some(AutomationTime {
            days: vec![1, 2, 3, 4, 5],
            at: "09:00".into(),
        }),
        review: Some(AutomationReview::default()),
        ..AutomationCardProps::default()
    }
}

/// The card wired as a consumer would, its choices kept in `props`, what it says written to `log`.
fn card(props: Rc<RefCell<AutomationCardProps>>, log: Log) -> AnyElement {
    let data = props.borrow().clone();
    let say = |log: &Log, words: String| log.borrow_mut().push(words);
    let mut card = AutomationCard::new("card", data.clone(), |pick, _, _| {
        div().child(pick.owner).into_any_element()
    })
    .limits([AutomationLimit {
        name: "Stops after".into(),
        said: "45 minutes".into(),
        was: None,
    }]);
    macro_rules! change {
        ($name:ident, |$value:ident, $data:ident| $body:block) => {{
            let props = props.clone();
            card = card.$name(move |$value, window, _| {
                let $data = &mut *props.borrow_mut();
                $body;
                window.refresh();
            });
        }};
    }
    change!(on_when_change, |value, data| { data.when_value = value });
    change!(on_ends_change, |value, data| { data.ends_value = value });
    change!(on_time_change, |time, data| {
        let label = format!("Every {} days at {}", time.days.len(), time.at);
        data.when[0].choices.push(choice("own", &label));
        data.when_value = "own".into();
    });
    let add = props.clone();
    let skip = props.clone();
    card = card
        .on_add_reviewer(move |window, _| {
            add.borrow_mut().review = Some(AutomationReview {
                on: true,
                was: None,
            });
            window.refresh();
        })
        .on_skip_reviewer(move |window, _| {
            skip.borrow_mut().review = Some(AutomationReview::default());
            window.refresh();
        });
    let (undo, open, on, once) = (log.clone(), log.clone(), log.clone(), log.clone());
    card = card
        .on_undo(move |_, _| say(&undo, "undo".into()))
        .on_open(move |_, _| say(&open, "open".into()))
        .on_turn_on(move |_, _| say(&on, "turn on".into()))
        .on_try_once(move |_, _| say(&once, "try once".into()));
    if data.stage == AutomationStage::Kept {
        change!(on_prompt_change, |value, data| { data.prompt = value });
    }
    card.into_any_element()
}

type Shown = (Rc<RefCell<AutomationCardProps>>, Log);

fn shown(data: AutomationCardProps) -> Shown {
    (Rc::new(RefCell::new(data)), Log::default())
}

fn drawn<'a>(app: &'a mut TestAppContext, (props, log): &Shown) -> &'a mut VisualTestContext {
    let (props, log) = (props.clone(), log.clone());
    open(app, move |_, _| card(props.clone(), log.clone()))
}

#[test]
fn a_time_is_typed_in_its_segments() {
    let mut time = Time::read("09:00");
    time.select_all();
    assert!(time.key("backspace"));
    assert_eq!(time.value(), None);
    for letter in ["0", "7", ":", "3", "0"] {
        time.key(letter);
    }
    assert_eq!(time.value().as_deref(), Some("07:30"));
    time.key("left");
    time.key("up");
    assert_eq!(time.value().as_deref(), Some("08:30"));
    time.key("right");
    for _ in 0..31 {
        time.key("down");
    }
    assert_eq!(time.value().as_deref(), Some("08:59"));
    // A digit no second could follow is the whole segment.
    let mut time = Time::default();
    time.key("9");
    time.key("9");
    assert_eq!(time.value().as_deref(), Some("09:09"));
    assert!(!time.key("x"));
}

#[test]
fn proposed_it_adds_and_skips_a_reviewer_and_turns_on() {
    let mut app = app();
    let state = shown(data());
    let cx = drawn(&mut app, &state);
    assert!(shows("Automation · Kestrel", cx));
    assert!(shows("next tonight", cx));
    button("Every night at 2:00", cx);
    press(Role::MenuItemRadio, "Every weekday at 9:00", cx);
    node(Role::Button, "Every weekday at 9:00", cx);
    assert!(shows("None", cx));
    button("Add a reviewer", cx);
    assert!(shows("Reviewer for each run", cx));
    button("Skip", cx);
    assert!(shows("None", cx));
    button("Try it once now", cx);
    button("Turn on", cx);
    assert_eq!(*state.1.borrow(), ["try once", "turn on"]);
}

#[test]
fn its_limits_fold_out_of_its_foot_and_away() {
    let mut app = app();
    let cx = drawn(&mut app, &shown(data()));
    assert!(!shows("45 minutes", cx));
    button("Its limits", cx);
    assert!(shows("45 minutes", cx));
    button("Hide its limits", cx);
    assert!(!shows("45 minutes", cx));
}

#[test]
fn a_review_of_pull_requests_has_no_reviewer_row() {
    let mut app = app();
    let state = shown(AutomationCardProps {
        ends_value: "review".into(),
        review: None,
        ..data()
    });
    let cx = drawn(&mut app, &state);
    assert!(!shows("Add a reviewer", cx));
    node(Role::Button, "Review each new pull request", cx);
}

#[test]
fn another_time_takes_days_and_a_time_in_place() {
    let mut app = app();
    let cx = drawn(&mut app, &shown(data()));
    button("Every night at 2:00", cx);
    press(Role::MenuItem, "Another time…", cx);
    node(Role::Group, "Days", cx);
    // The first day has focus: Space toggles it.
    key("space", cx);
    let monday = node(Role::Button, "Monday", cx);
    assert_eq!(
        monday.node.toggled(),
        Some(gpui_kit::accesskit::Toggled::False)
    );
    key("space", cx);
    for day in ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday"] {
        button(day, cx);
    }
    button("Done", cx);
    assert!(shows("Pick a day first", cx));
    button("Saturday", cx);
    assert!(!shows("Pick a day first", cx));
    press(Role::TimeInput, "Time", cx);
    key("secondary-a", cx);
    key("backspace", cx);
    typed("07:30", cx);
    button("Done", cx);
    node(Role::Button, "Every 1 days at 07:30", cx);
    // Left with Escape, or Cancel, nothing changes.
    button("Every 1 days at 07:30", cx);
    press(Role::MenuItem, "Another time…", cx);
    key("escape", cx);
    assert!(find(Role::Group, "Days", cx).is_none());
    button("Every 1 days at 07:30", cx);
    press(Role::MenuItem, "Another time…", cx);
    button("Cancel", cx);
    assert!(find(Role::Group, "Days", cx).is_none());
}

/// `EventCard`: on times and events, its label and its filters kept in `props`.
fn events(value: &str) -> AutomationCardProps {
    let mut data = data();
    data.when.push(AutomationStart {
        value: "pullRequest".into(),
        label: "A pull request".into(),
        choices: vec![choice("opened", "opens"), choice("merged", "merges")],
        timed: false,
    });
    data.when.push(AutomationStart {
        value: "issue".into(),
        label: "An issue".into(),
        choices: vec![
            choice("issueOpened", "opens"),
            AutomationChoice {
                asks: Some(AutomationChoiceAsks::Label),
                ..choice("labelled", "gets a label")
            },
        ],
        timed: false,
    });
    data.when_value = value.to_owned().into();
    let compare = |value: &'static str, label: &'static str| AutomationMatch {
        value: value.into(),
        label: label.into(),
        pattern: (value == "matches").then(|| "^(fix|feat)".into()),
    };
    let field = |value: &'static str, label: &'static str| SelectOption {
        value: value.into(),
        label: label.into(),
        ..SelectOption::default()
    };
    data.label_matches = vec![compare("is", "is"), compare("matches", "matches regex")];
    data.only = Some(AutomationOnly {
        filters: Vec::new(),
        fields: vec![field("title", "Title"), field("author", "Author")],
        matches: vec![
            compare("contains", "contains"),
            compare("matches", "matches regex"),
        ],
        most: 10,
    });
    data
}

fn event_card(props: Rc<RefCell<AutomationCardProps>>, log: Log) -> AnyElement {
    let mut data = props.borrow().clone();
    if data.when[0]
        .choices
        .iter()
        .any(|one| one.value == data.when_value)
    {
        data.only = None;
    }
    let starts = data.when.clone();
    let (when, start, label, only) = (props.clone(), props.clone(), props.clone(), props.clone());
    let on = log.clone();
    AutomationCard::new("card", data, |_, _, _| div().into_any_element())
        .on_when_change(move |value, window, _| {
            when.borrow_mut().when_value = value;
            window.refresh();
        })
        .on_start_change(move |value, window, _| {
            let first = starts.iter().find(|one| one.value == value).unwrap();
            start.borrow_mut().when_value = first.choices[0].value.clone();
            window.refresh();
        })
        .on_time_change(|_, _, _| {})
        .on_label_change(move |chosen, window, _| {
            log.borrow_mut()
                .push(format!("{} {}", chosen.compare, chosen.value));
            let mut props = label.borrow_mut();
            props.label = Some(chosen);
            props.when_value = "labelled".into();
            window.refresh();
        })
        .on_only_change(move |filters, window, _| {
            only.borrow_mut().only.as_mut().unwrap().filters = filters;
            window.refresh();
        })
        .wrong(|compared| {
            (compared.compare == "matches"
                && compared.value.matches('(').count() != compared.value.matches(')').count())
            .then(|| "This isn’t a valid regex".into())
        })
        .on_turn_on(move |_, _| on.borrow_mut().push("turn on".into()))
        .into_any_element()
}

/// Picks one of a menu's choices, from the button that opens it.
fn pick(from: &str, choice: &str, cx: &mut VisualTestContext) {
    button(from, cx);
    press(Role::MenuItemRadio, choice, cx);
}

fn drawn_events<'a>(app: &'a mut TestAppContext, state: &Shown) -> &'a mut VisualTestContext {
    let (props, log) = (state.0.clone(), state.1.clone());
    open(app, move |_, _| event_card(props.clone(), log.clone()))
}

#[test]
fn what_starts_it_is_picked_first_then_its_events_one_asking_for_a_label_beside_it() {
    let mut app = app();
    let state = shown(AutomationCardProps {
        // The label it was last on.
        label: Some(AutomationLabel {
            compare: "is".into(),
            value: "docs".into(),
        }),
        ..events("nightly")
    });
    let cx = drawn_events(&mut app, &state);
    assert!(!shows("Only if", cx));
    pick("On a schedule", "An issue", cx);
    assert!(shows("Only if", cx));
    // Picked and not kept: the pick says it, its label asked for beside it; turned on without one, it says so.
    pick("opens", "gets a label", cx);
    node(Role::Button, "gets a label", cx);
    assert!(node(Role::TextInput, "Label", cx).focused);
    assert!(!shows("Name a label first", cx));
    button("Turn on", cx);
    assert!(shows("Name a label first", cx));
    assert!(node(Role::TextInput, "Label", cx).node.invalid().is_some());
    assert_eq!(state.0.borrow().when_value.as_ref(), "issueOpened");
    assert!(state.1.borrow().is_empty());
    // Back to the event it is still on: the label goes.
    pick("gets a label", "opens", cx);
    assert!(find(Role::TextInput, "Label", cx).is_none());
    // Escape drops it too, with what was typed.
    pick("opens", "gets a label", cx);
    typed("x", cx);
    key("escape", cx);
    assert!(find(Role::TextInput, "Label", cx).is_none());
    assert!(state.1.borrow().is_empty(), "nor is the last label kept");
    node(Role::Button, "opens", cx);
    // Named, it is on it, and stays beside its event to be changed.
    pick("opens", "gets a label", cx);
    typed("bug", cx);
    key("enter", cx);
    assert_eq!(*state.1.borrow(), ["is bug"]);
    assert_eq!(node(Role::TextInput, "Label", cx).node.value(), Some("bug"));
    button("Turn on", cx);
    assert_eq!(*state.1.borrow(), ["is bug", "turn on"]);
    // Another time… is said as it is set, and dropped the same way.
    pick("An issue", "On a schedule", cx);
    assert!(find(Role::TextInput, "Label", cx).is_none());
    button("Every weekday at 9:00", cx);
    press(Role::MenuItem, "Another time…", cx);
    node(Role::Group, "Days", cx);
    button("Turn on", cx);
    assert!(shows("Press Done to set this time", cx));
    assert_eq!(state.1.borrow().len(), 2);
    pick("Another time…", "Every weekday at 9:00", cx);
    assert!(find(Role::Group, "Days", cx).is_none());
}

#[test]
fn only_if_narrows_an_event_a_line_each_none_half_written_kept() {
    let mut app = app();
    let state = shown(events("opened"));
    let cx = drawn_events(&mut app, &state);
    let kept = || -> Vec<String> {
        (state.0.borrow().only.as_ref().unwrap().filters.iter())
            .map(|one| format!("{} {} {}", one.field, one.compare, one.value))
            .collect()
    };
    assert!(shows("Any", cx));
    button("Add a filter", cx);
    assert!(node(Role::TextInput, "Title", cx).focused);
    typed("fix(", cx);
    assert!(kept().is_empty());
    // Tab, which the app binds.
    cx.update(|window, cx| window.focus_next(cx));
    settle(cx);
    assert_eq!(kept(), ["title contains fix("]);
    // The same text as a regex doesn't read: it says so, and nothing turns on with it.
    press(Role::ComboBox, "How Title is compared", cx);
    press(Role::ListBoxOption, "matches regex", cx);
    assert!(shows("This isn’t a valid regex", cx));
    assert_eq!(kept(), ["title contains fix("]);
    button("Turn on", cx);
    assert!(state.1.borrow().is_empty());
    press(Role::TextInput, "Title", cx);
    key("end", cx);
    typed("es|)", cx);
    assert!(!shows("This isn’t a valid regex", cx));
    // Another, on another field; the first taken away again.
    button("Add a filter", cx);
    assert_eq!(kept(), ["title matches fix(es|)"]);
    assert!(node(Role::TextInput, "Author", cx).focused);
    // Its match pressed, the field is left as it is: a pattern that doesn't read says so at once.
    typed("(", cx);
    press(Role::ComboBox, "How Author is compared", cx);
    press(Role::ListBoxOption, "matches regex", cx);
    assert!(shows("This isn’t a valid regex", cx));
    press(Role::ComboBox, "How Author is compared", cx);
    press(Role::ListBoxOption, "contains", cx);
    press(Role::TextInput, "Author", cx);
    key("secondary-a", cx);
    typed("dependabot", cx);
    key("enter", cx);
    assert!(shows("and", cx));
    button("Remove the Title filter", cx);
    assert!(find(Role::TextInput, "Title", cx).is_none());
    assert_eq!(
        node(Role::TextInput, "Author", cx).node.value(),
        Some("dependabot")
    );
    assert_eq!(kept(), ["author contains dependabot"]);
    button("Turn on", cx);
    assert_eq!(*state.1.borrow(), ["turn on"]);
}

#[test]
fn changed_while_on_it_is_undone_or_opened() {
    let mut app = app();
    let state = shown(AutomationCardProps {
        stage: AutomationStage::Changed,
        holds: true,
        next: Some("Sunday at 3:00".into()),
        when_was: Some("Every night at 2:00".into()),
        ..data()
    });
    let cx = drawn(&mut app, &state);
    assert!(shows("Automation, changed · Kestrel", cx));
    assert!(shows("Holds from its next run, Sunday at 3:00.", cx));
    button("Undo", cx);
    button("Open in Automations", cx);
    assert!(find(Role::Button, "Turn on", cx).is_none());
    assert_eq!(*state.1.borrow(), ["undo", "open"]);
}

#[test]
fn changed_and_off_it_is_updated() {
    let mut app = app();
    let state = shown(AutomationCardProps {
        stage: AutomationStage::Changed,
        ..data()
    });
    let cx = drawn(&mut app, &state);
    assert!(shows("Off until you update it", cx));
    button("Update", cx);
    assert_eq!(*state.1.borrow(), ["turn on"]);
}

#[test]
fn kept_its_prompt_is_changed_with_edit_and_done() {
    let mut app = app();
    let state = shown(AutomationCardProps {
        stage: AutomationStage::Kept,
        ..data()
    });
    let cx = drawn(&mut app, &state);
    assert!(!shows("Automation · Kestrel", cx));
    assert!(find(Role::Button, "Turn on", cx).is_none());
    button("Edit", cx);
    assert!(node(Role::MultilineTextInput, "What each run is asked", cx).focused);
    key("secondary-a", cx);
    key("backspace", cx);
    button("Done", cx);
    assert!(shows("Say what each run should do first.", cx));
    typed("Bump patches.", cx);
    assert!(!shows("Say what each run should do first.", cx));
    button("Done", cx);
    assert_eq!(state.0.borrow().prompt.as_ref(), "Bump patches.");
    // Done gives focus back to Edit: Enter opens it again.
    key("enter", cx);
    node(Role::MultilineTextInput, "What each run is asked", cx);
    key("escape", cx);
    // Escape leaves the words as they were.
    button("Edit", cx);
    typed(" And majors.", cx);
    key("escape", cx);
    assert_eq!(state.0.borrow().prompt.as_ref(), "Bump patches.");
    assert!(!shows("And majors", cx));
}

#[test]
fn writing_the_prompt_is_ready_to_type_and_says_what_it_lacks() {
    let mut app = app();
    let state = shown(AutomationCardProps {
        stage: AutomationStage::Kept,
        prompt: "".into(),
        writing: true,
        prompt_missing: true,
        ..data()
    });
    let cx = drawn(&mut app, &state);
    let field = node(Role::MultilineTextInput, "What each run is asked", cx);
    assert_eq!(
        field.node.description(),
        Some("Say what each run should do first.")
    );
    typed("Tidy", cx);
    assert_eq!(state.0.borrow().prompt.as_ref(), "Tidy");
}

#[test]
fn read_only_each_row_says_its_value() {
    let mut app = app();
    let props = AutomationCardProps {
        stage: AutomationStage::Changed,
        holds: true,
        next: None,
        ..data()
    };
    let cx = open(&mut app, move |_, _| {
        AutomationCard::new("card", props.clone(), |_, _, _| div().into_any_element())
            .into_any_element()
    });
    assert!(shows("Every night at 2:00", cx));
    assert!(find(Role::Button, "Every night at 2:00", cx).is_none());
    assert!(shows("Holds from its next run.", cx));
}

#[test]
fn folded_each_line_says_what_can_still_be_done() {
    let mut app = app();
    let cx = open(&mut app, |_, _| {
        let line = |id: &'static str, state| {
            AutomationNote::new(
                id,
                AutomationNoteProps {
                    name: "Morning review".into(),
                    state,
                    next: None,
                },
            )
            .on_open(|_, _| {})
            .on_turn_off(|_, _| {})
            .on_turn_on(|_, _| {})
        };
        div()
            .flex()
            .flex_col()
            .child(line("on", AutomationNoteState::On))
            .child(line("paused", AutomationNoteState::Paused))
            .child(line("deleted", AutomationNoteState::Deleted))
            .into_any_element()
    });
    let count = |name: &str, cx: &mut VisualTestContext| {
        nodes(cx)
            .iter()
            .filter(|node| node.node.label() == Some(name))
            .count()
    };
    assert!(shows("is paused.", cx));
    assert!(shows("was deleted.", cx));
    assert_eq!(count("Open in Automations", cx), 2);
    assert_eq!(count("Turn off", cx), 1);
    assert_eq!(count("Turn on", cx), 1);
}

#[test]
fn asked_it_folds_to_a_line_once_said() {
    for (ask, pressed, said) in [
        (AutomationAskKind::Resume, "Resume", "Resumed."),
        (AutomationAskKind::Run, "Run now", "Started a run."),
    ] {
        let mut app = app();
        let done = Rc::new(std::cell::Cell::new(false));
        let answered = done.clone();
        let cx = open(&mut app, move |_, _| {
            let answered = answered.clone();
            AutomationAsk::new(
                "ask",
                AutomationAskProps {
                    name: "Morning review".into(),
                    project: "Kestrel".into(),
                    ask,
                    schedule: "Every weekday at 9:00".into(),
                    done: answered.get(),
                    changed: false,
                    busy: false,
                },
            )
            .on_answer(move |window, _| {
                answered.set(true);
                window.refresh();
            })
            .into_any_element()
        });
        button(pressed, cx);
        assert!(done.get());
        assert!(shows(said, cx));
        assert!(shows("Morning review · Every weekday at 9:00", cx));
    }
}

/// `AskedThenChanged`.
#[test]
fn asked_of_one_changed_since_it_asks_nothing_and_offers_the_way_to_it() {
    let mut app = app();
    let opened = Rc::new(std::cell::Cell::new(false));
    let heard = opened.clone();
    let cx = open(&mut app, move |_, _| {
        let heard = heard.clone();
        AutomationAsk::new(
            "ask",
            AutomationAskProps {
                name: "Morning review".into(),
                project: "Kestrel".into(),
                ask: AutomationAskKind::Resume,
                schedule: "Every weekday at 9:00".into(),
                changed: true,
                ..Default::default()
            },
        )
        .on_answer(|_, _| {})
        .on_open(move |_, _| heard.set(true))
        .into_any_element()
    });
    assert!(shows(
        "It changed since this was asked. Look at it again first.",
        cx
    ));
    assert!(find(Role::Button, "Resume", cx).is_none());
    button("Open in Automations", cx);
    assert!(opened.get());
}

/// `ChangedThroughout`.
#[test]
fn changed_throughout_it_says_what_each_was_its_limits_out_from_the_start() {
    let mut app = app();
    let cx = open(&mut app, |_, _| {
        let data = AutomationCardProps {
            name: "Nightly upgrades".into(),
            name_was: Some("Nightly dependency bump".into()),
            prompt: "Bump every dependency.".into(),
            prompt_was: Some("Bump the patches.".into()),
            stage: AutomationStage::Changed,
            ..Default::default()
        };
        AutomationCard::new("card", data, |_, _, _| div().into_any_element())
            .limits([AutomationLimit {
                name: "Stops after".into(),
                said: "2 hours".into(),
                was: Some("45 minutes".into()),
            }])
            .into_any_element()
    });
    for was in ["Nightly dependency bump", "Bump the patches.", "45 minutes"] {
        assert!(shows(was, cx), "{was}");
    }
    button("Hide its limits", cx);
    assert!(!shows("45 minutes", cx));
}

/// What it was called breaks in the line of its name, as the words of a sentence do, and not as a block under it.
#[test]
fn a_long_old_name_goes_on_from_the_name_and_breaks_as_it_does() {
    let mut app = app();
    let cx = open(&mut app, |_, _| {
        let data = AutomationCardProps {
            name: "Nightly upgrades".into(),
            name_was: Some("dependencies, every one of them, ".repeat(5).into()),
            prompt: "Bump every dependency.".into(),
            stage: AutomationStage::Changed,
            ..Default::default()
        };
        AutomationCard::new("card", data, |_, _, _| div().into_any_element()).into_any_element()
    });
    let lines = cx.update(|window, _| althar_kit::observe::painted_text(window));
    assert!(
        (lines.iter()).any(|line| line
            .text
            .starts_with("Nightly upgrades dependencies, every one")),
        "{:?}",
        lines
            .iter()
            .map(|line| line.text.clone())
            .collect::<Vec<_>>()
    );
}

/// Edited and not done, it is there again as the card is: scrolled far from, the card isn't drawn.
#[test]
fn a_prompt_half_edited_is_there_again_as_the_card_is_drawn_again() {
    let shown = Rc::new(std::cell::Cell::new(true));
    let shows = shown.clone();
    let mut app = app();
    let cx = open(&mut app, move |_, _| {
        if !shows.get() {
            return div().into_any_element();
        }
        let props = AutomationCardProps {
            prompt: "Look.".into(),
            memory: Some("automation:1".into()),
            ..AutomationCardProps::default()
        };
        AutomationCard::new("card", props, |_, _, _| div().into_any_element())
            .on_prompt_change(|_, _, _| {})
            .into_any_element()
    });
    let t = &althar_words::words().kit.coordinator.automation_card;
    press(Role::Button, t.edit, cx);
    let field = |cx: &mut VisualTestContext| {
        let all = cx.update(|window, _| althar_kit::observe::nodes(window));
        let found = all
            .into_iter()
            .find(|one| one.node.label() == Some(t.prompt_label));
        found.expect("its field")
    };
    let at = field(cx).bounds.center();
    cx.simulate_click(at, Modifiers::none());
    cx.simulate_input("Also ");
    settle(cx);
    let was = field(cx).node.value().map(str::to_owned);
    assert_ne!(was.as_deref(), Some("Look."));
    for show in [false, true] {
        shown.set(show);
        settle(cx);
    }
    assert_eq!(field(cx).node.value(), was.as_deref());
}
