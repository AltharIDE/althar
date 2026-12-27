//! The web composer's component tests (`ComposerCommands`, `ComposerHistory`, `ComposerSteer`, `ComposerDictation`
//! and `Commands/picks`' component cases), as the native `Composer` takes them: a window with the composer in it,
//! its field focused, its words typed and its keys pressed, what a consumer is told read back.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use althar_kit::foundations::IconName;
use gpui_kit::{IntoElement as _, Role, SharedString, VisualTestContext};

use super::*;
use crate::{
    commands::{CommandDetail, CommandOption, ComposerCommand, ComposerPick, PickSource},
    harness::{app, click, frame, keys, open, with_role},
};

/// What a consumer keeps of a composer: its words and what it was told.
#[derive(Default)]
struct Log {
    value: String,
    submitted: Vec<String>,
    now: Vec<String>,
    ran: Vec<String>,
    stops: usize,
    stopped_dictation: usize,
    busy: bool,
    steer: bool,
    dictation: Option<Dictation>,
    /// The images attached, by name (their ids too).
    images: Vec<String>,
    history: Option<SharedHistory>,
}

type Shared = Rc<RefCell<Log>>;

/// Hands the composer's props and the composer to a test to dress as it needs, each frame.
fn host(
    log: &Shared,
    props: impl Fn(&mut ComposerProps, &Log) + 'static,
    dress: impl Fn(Composer, &Log) -> Composer + 'static,
) -> impl Fn(&mut Window, &mut App) -> gpui_kit::AnyElement + 'static {
    let log = log.clone();
    move |_, _| {
        let mut p = ComposerProps {
            value: log.borrow().value.clone().into(),
            placeholder: "Tell the lead".into(),
            ..ComposerProps::default()
        };
        {
            let log = log.borrow();
            p.busy = log.busy;
            p.steer = log.steer;
            p.dictation = log.dictation.clone();
            p.images = log
                .images
                .iter()
                .map(|name| ComposerImage {
                    id: name.clone().into(),
                    name: name.clone().into(),
                    ..ComposerImage::default()
                })
                .collect();
        }
        props(&mut p, &log.borrow());
        let handle = |log: &Shared, then: fn(&mut Log, String)| -> Option<On<SharedString>> {
            let log = log.clone();
            Some(Rc::new(move |words: SharedString, window, _| {
                then(&mut log.borrow_mut(), words.to_string());
                window.refresh();
            }))
        };
        let on = ComposerHandlers {
            on_change: handle(&log, |log, words| log.value = words),
            on_submit: handle(&log, |log, words| log.submitted.push(words)),
            on_send_now: handle(&log, |log, words| log.now.push(words)),
            on_stop_agent: Some(Rc::new({
                let log = log.clone();
                move |_, _| log.borrow_mut().stops += 1
            })),
            on_stop_dictation: Some(Rc::new({
                let log = log.clone();
                move |window, _| {
                    log.borrow_mut().stopped_dictation += 1;
                    window.refresh();
                }
            })),
            on_remove_image: log.borrow().history.is_some().then(|| -> On<SharedString> {
                Rc::new({
                    let log = log.clone();
                    move |id, window, _| {
                        let history = log.borrow().history.clone();
                        let mut now = log.borrow_mut();
                        let Some(at) = now.images.iter().position(|one| **one == *id) else {
                            return;
                        };
                        let before: Vec<String> = now.images[..at].to_vec();
                        let one = now.images.remove(at);
                        drop(now);
                        if let Some(history) = history {
                            let (back, again) = (log.clone(), log.clone());
                            let gone = one.clone();
                            history.borrow_mut().push(history::ComposerStep {
                                undo: Rc::new(move |_| {
                                    let mut now = back.borrow_mut();
                                    let before: Vec<&str> =
                                        before.iter().map(String::as_str).collect();
                                    now.images = history::put_back(
                                        &now.images,
                                        one.clone(),
                                        &before,
                                        |x: &String| x.as_str(),
                                    );
                                    true
                                }),
                                redo: Rc::new(move |_| {
                                    again.borrow_mut().images.retain(|x| *x != gone);
                                    true
                                }),
                            });
                        }
                        window.refresh();
                    }
                })
            }),
            ..ComposerHandlers::default()
        };
        let mut composer = Composer::new("composer", p).handlers(on);
        if let Some(history) = log.borrow().history.clone() {
            composer = composer.history(history);
        }
        dress(composer, &log.borrow()).into_any_element()
    }
}

/// The field focused, as a person's Tab to it does.
fn focus(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.focus_next(cx));
    frame(cx);
}

fn type_(words: &str, cx: &mut VisualTestContext) {
    cx.simulate_input(words);
    frame(cx);
}

fn names(role: Role, cx: &mut VisualTestContext) -> Vec<String> {
    with_role(role, cx)
        .iter()
        .map(|node| node.node.label().unwrap_or_default().to_string())
        .collect()
}

fn rows(cx: &mut VisualTestContext) -> Vec<String> {
    names(Role::ListBoxOption, cx)
}

fn listed(cx: &mut VisualTestContext) -> bool {
    !with_role(Role::ListBox, cx).is_empty()
}

fn button(name: &str, cx: &mut VisualTestContext) -> Option<althar_kit::observe::Node> {
    with_role(Role::Button, cx)
        .into_iter()
        .find(|node| node.node.label() == Some(name))
}

fn press(name: &str, cx: &mut VisualTestContext) {
    let node = button(name, cx).unwrap_or_else(|| panic!("no button {name}"));
    click(node.bounds.center(), cx);
}

fn log() -> Shared {
    Rc::new(RefCell::new(Log::default()))
}

fn said(log: &Shared, words: &str) {
    log.borrow_mut().value = words.into();
}

fn value(log: &Shared) -> String {
    log.borrow().value.clone()
}

/// A command of the web test's, run logged as `name:words`.
fn commands_of(log: &Shared) -> Vec<ComposerCommand> {
    let ran = |log: &Shared, name: &'static str| {
        let log = log.clone();
        move |words: &str, _: &mut Window, _: &mut App| {
            log.borrow_mut().ran.push(format!("{name}:{words}"))
        }
    };
    let mut goal = ComposerCommand::new(
        "goal",
        "Keep the lead working toward an objective",
        IconName::Goal,
        ran(log, "goal"),
    );
    goal.now = Some("Active".into());
    goal.takes = Some("a new objective".into());
    goal.options = vec![
        CommandOption {
            name: "pause".into(),
            does: Some("Stop working toward it for now".into()),
            run: Some(Rc::new({
                let log = log.clone();
                move |_, _| log.borrow_mut().ran.push("pause".into())
            })),
            ..CommandOption::default()
        },
        CommandOption {
            name: "edit".into(),
            does: Some("Change the objective".into()),
            fill: Some("edit Ship it".into()),
            ..CommandOption::default()
        },
    ];
    goal.detail = Some(CommandDetail {
        title: "Goal".into(),
        now: Some("Active · 3 of 12 turns".into()),
        body: Some("Ship it".into()),
        note: Some("Waits for the fonts.".into()),
    });
    goal.action = Some(Rc::new(|words: &str| {
        (!words.is_empty()).then(|| "Replace the goal".into())
    }));
    let mut compact = ComposerCommand::new(
        "compact",
        "Compact the conversation",
        IconName::Compress,
        ran(log, "compact"),
    );
    compact.now = Some("48% full".into());
    let mut aside = ComposerCommand::new(
        "aside",
        "Ask on the side",
        IconName::Comment,
        ran(log, "aside"),
    );
    aside.unavailable = Some("Not in a task".into());
    vec![goal, compact, aside]
}

/// The words put in the field from outside it, as a consumer gives them, and the frame after.
fn give(log: &Shared, words: &str, cx: &mut VisualTestContext) {
    said(log, words);
    frame(cx);
}

/// gpui-base binds Redo to ⌘⇧Z on a Mac and Ctrl+Y elsewhere.
fn redo_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-shift-z"
    } else {
        "ctrl-y"
    }
}

fn painted(cx: &mut VisualTestContext) -> String {
    crate::harness::lines(cx).join("|")
}

fn commanding(log: &Shared) -> impl Fn(&mut Window, &mut App) -> gpui_kit::AnyElement + 'static {
    let l = log.clone();
    host(log, |_, _| {}, move |c, _| c.commands(commands_of(&l)))
}

mod commands {
    use super::*;

    #[test]
    fn offers_no_send_now_beside_a_command_while_the_agent_works() {
        let log = log();
        log.borrow_mut().busy = true;
        said(&log, "/goal ");
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        assert!(button("Send now", cx).is_none());
        assert!(button("Send", cx).is_some());
    }

    #[test]
    fn opens_on_a_slash_with_every_command_what_it_does_and_where_it_stands() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        focus(cx);
        type_("/", cx);
        assert_eq!(
            rows(cx),
            [
                "/goal Keep the lead working toward an objective Active",
                "/compact Compact the conversation 48% full",
                "/aside Ask on the side Not in a task",
            ]
        );
        let selected: Vec<_> = with_role(Role::ListBoxOption, cx)
            .iter()
            .map(|row| row.node.is_selected())
            .collect();
        assert_eq!(selected, [Some(true), Some(false), Some(false)]);
    }

    #[test]
    fn narrows_as_the_name_is_typed_by_its_start_first_then_by_what_it_does() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        focus(cx);
        type_("/co", cx);
        assert_eq!(rows(cx), ["/compact Compact the conversation 48% full"]);
        give(&log, "/side", cx);
        assert_eq!(rows(cx), ["/aside Ask on the side Not in a task"]);
        give(&log, "/zz", cx);
        assert!(!listed(cx));
    }

    #[test]
    fn picks_a_command_that_takes_something_into_the_field_and_opens_into_what_it_acts_on() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        focus(cx);
        type_("/", cx);
        keys("enter", cx);
        assert_eq!(value(&log), "/goal ");
        assert!(log.borrow().ran.is_empty());
        let words = painted(cx);
        for shown in ["Ship it", "Active · 3 of 12 turns", "Waits for the fonts."] {
            assert!(words.contains(shown), "{shown} in {words}");
        }
        assert_eq!(
            rows(cx),
            [
                "pause Stop working toward it for now",
                "edit Change the objective"
            ]
        );
    }

    #[test]
    fn does_one_that_takes_nothing_as_it_is_picked_and_sends_nothing() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        focus(cx);
        type_("/", cx);
        keys("down enter", cx);
        assert_eq!(log.borrow().ran, ["compact:"]);
        assert_eq!(value(&log), "");
        assert!(log.borrow().submitted.is_empty());
    }

    #[test]
    fn moves_round_the_list_with_the_arrows() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        focus(cx);
        type_("/", cx);
        keys("up up enter", cx);
        assert_eq!(log.borrow().ran, ["compact:"]);
    }

    #[test]
    fn does_nothing_with_one_that_cant_be_done_here() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        focus(cx);
        type_("/as", cx);
        keys("enter", cx);
        assert_eq!(value(&log), "/as");
        assert!(log.borrow().submitted.is_empty());
        assert!(log.borrow().ran.is_empty());
    }

    #[test]
    fn does_what_it_takes_as_it_is_picked_or_puts_it_in_the_field_to_go_on_from() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        focus(cx);
        type_("/goal pa", cx);
        assert_eq!(rows(cx), ["pause Stop working toward it for now"]);
        keys("enter", cx);
        assert_eq!(log.borrow().ran, ["pause"]);
        assert_eq!(value(&log), "");
        type_("/goal ed", cx);
        keys("enter", cx);
        assert_eq!(value(&log), "/goal edit Ship it");
        assert_eq!(log.borrow().ran, ["pause"]);
    }

    #[test]
    fn does_it_with_the_words_after_its_name_the_last_row_saying_what_enter_does() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        focus(cx);
        type_("/goal Get the spec passing", cx);
        assert_eq!(rows(cx), ["Replace the goal"]);
        keys("enter", cx);
        assert_eq!(log.borrow().ran, ["goal:Get the spec passing"]);
        assert!(log.borrow().submitted.is_empty());
        assert_eq!(value(&log), "");
    }

    #[test]
    fn shows_an_option_in_letters_longer_than_its_name() {
        use crate::commands::{CommandOption, CommandState, command_state};

        // The Kelvin sign is three bytes, and k, one, in small letters.
        let mut command = crate::commands::ComposerCommand::new(
            "one",
            "",
            althar_kit::foundations::IconName::Clip,
            |_, _, _| {},
        );
        command.options = vec![CommandOption {
            name: "ok".into(),
            ..CommandOption::default()
        }];
        let typed = "/one o\u{212a}";
        let CommandState::Picked(picked) = command_state(typed, &[command]) else {
            panic!("not picked");
        };
        assert!(picked.exact.is_some());
        super::super::commanding::command_words(typed, &picked);
    }

    #[test]
    fn does_it_from_the_send_button_too() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        focus(cx);
        type_("/goal Ship", cx);
        press("Replace the goal", cx);
        assert_eq!(log.borrow().ran, ["goal:Ship"]);
        assert!(log.borrow().submitted.is_empty());
    }

    #[test]
    fn sends_nothing_for_a_command_with_nothing_to_do_yet() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        focus(cx);
        type_("/goal ", cx);
        keys("escape enter", cx);
        assert!(log.borrow().ran.is_empty());
        assert!(log.borrow().submitted.is_empty());
        assert_eq!(value(&log), "/goal ");
    }

    #[test]
    fn shuts_on_escape_and_a_slash_then_goes_as_words() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        focus(cx);
        type_("/go", cx);
        assert!(listed(cx));
        keys("escape", cx);
        assert!(!listed(cx));
        keys("enter", cx);
        assert_eq!(log.borrow().submitted, ["/go"]);
    }

    #[test]
    fn sends_a_slash_that_names_no_command_as_words() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        focus(cx);
        type_("/etc/hosts has the entry", cx);
        keys("enter", cx);
        assert_eq!(log.borrow().submitted, ["/etc/hosts has the entry"]);
    }

    #[test]
    fn takes_a_command_or_one_of_what_it_takes_into_the_field_with_tab() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        focus(cx);
        type_("/c", cx);
        keys("tab", cx);
        assert_eq!(value(&log), "/compact ");
        assert!(log.borrow().ran.is_empty());
        assert_eq!(rows(cx), ["Compact the conversation"]);
        keys("enter", cx);
        assert_eq!(log.borrow().ran, ["compact:"]);
        type_("/goal p", cx);
        keys("tab", cx);
        assert_eq!(value(&log), "/goal pause");
    }

    #[test]
    fn writes_what_it_takes_ahead_of_the_caret() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        focus(cx);
        type_("/goal ", cx);
        keys("escape", cx);
        let words = painted(cx);
        assert!(words.contains("/goal"), "{words}");
        assert!(words.contains("a new objective"), "{words}");
        // The command is a span of its own in the words drawn over the field, in Althar's colour (`.commandName`).
        let drawn = crate::harness::classed("commandWords", cx);
        let spans: Vec<(String, String)> = drawn[0]
            .spans
            .iter()
            .map(|span| (span.classes.join(" "), span.text.to_string()))
            .collect();
        assert_eq!(
            spans[0],
            ("commandName".into(), "/goal ".into()),
            "{spans:?}"
        );
    }

    #[test]
    fn is_a_letter_like_any_other_without_commands() {
        let log = log();
        said(&log, "/goal ship");
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        focus(cx);
        assert!(!listed(cx));
        keys("enter", cx);
        assert_eq!(log.borrow().submitted, ["/goal ship"]);
    }

    #[test]
    fn opens_a_picked_command_with_nothing_to_show_into_its_own_head() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, commanding(&log));
        focus(cx);
        type_("/aside ", cx);
        let words = painted(cx);
        assert!(words.contains("/aside"), "{words}");
        assert!(words.contains("Not in a task"), "{words}");
        assert!(!listed(cx));
    }
}

mod steer {
    use super::*;

    fn busy(steer: bool) -> (Shared, gpui_kit::TestAppContext) {
        let log = log();
        {
            let mut now = log.borrow_mut();
            now.busy = true;
            now.steer = steer;
            now.value = "Use the fixture log.".into();
        }
        (log, app())
    }

    #[test]
    fn queues_by_default_and_command_enter_steers() {
        let (log, mut app) = busy(false);
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        focus(cx);
        keys("enter", cx);
        assert_eq!(log.borrow().submitted, ["Use the fixture log."]);
        assert!(log.borrow().now.is_empty());
        keys("secondary-enter", cx);
        assert_eq!(log.borrow().now.len(), 1);
        assert!(button("Queue", cx).is_some());
    }

    #[test]
    fn steers_set_to_and_command_enter_or_queue_queues() {
        let (log, mut app) = busy(true);
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        focus(cx);
        keys("enter", cx);
        assert_eq!(log.borrow().now, ["Use the fixture log."]);
        assert!(log.borrow().submitted.is_empty());
        keys("secondary-enter", cx);
        assert_eq!(log.borrow().submitted.len(), 1);
        press("Queue", cx);
        assert_eq!(log.borrow().submitted.len(), 2);
        assert_eq!(log.borrow().now.len(), 1);
    }
}

mod dictation {
    use super::*;

    fn listening() -> Dictation {
        Dictation {
            elapsed: Some("0:05".into()),
            ..Dictation::default()
        }
    }

    fn shot(log: &Shared) {
        log.borrow_mut().images = vec!["shot.png".into()];
    }

    fn set(log: &Shared, change: impl FnOnce(&mut Log)) {
        change(&mut log.borrow_mut());
    }

    /// The wheel turned by `down` px over the middle of the field.
    fn wheel(down: f32, cx: &mut VisualTestContext) {
        let field = with_role(Role::MultilineTextInput, cx).remove(0).bounds;
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: field.center(),
            delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                gpui_kit::px(0.),
                gpui_kit::px(-down),
            )),
            ..Default::default()
        });
        (0..3).for_each(|_| frame(cx));
    }

    /// The first and the last of the words arriving that are in sight of the field, by their number.
    fn in_sight(cx: &mut VisualTestContext) -> (u32, u32) {
        let lines = cx.update(|window, _| althar_kit::observe::painted_text(window));
        let numbers: Vec<u32> = (lines.iter())
            .filter(|line| {
                let shown = line.bounds.intersect(&line.content_mask).size.height;
                shown > line.bounds.size.height / 2.
            })
            .flat_map(|line| line.text.split_whitespace())
            .filter_map(|word| word.strip_prefix('w')?.parse().ok())
            .collect();
        (numbers[0], numbers[numbers.len() - 1])
    }

    /// The tray closed with the focus in it, the microphone has it again: Enter opens it afresh.
    #[test]
    fn its_microphone_takes_the_focus_back_as_its_tray_closes() {
        use crate::dictation_tray::{DictationState, DictationTray};
        let log = log();
        set(&log, |log| log.dictation = Some(Dictation::default()));
        let asks = Rc::new(std::cell::Cell::new(false));
        let mut app = app();
        let (opens, at) = (asks.clone(), asks.clone());
        let draws = host(
            &log,
            |_, _| {},
            move |composer, _| {
                let (opens, closes) = (opens.clone(), at.clone());
                let composer = composer.handlers(ComposerHandlers {
                    on_start_dictation: Some(Rc::new(move |window: &mut Window, _: &mut App| {
                        opens.set(true);
                        window.refresh();
                    })),
                    ..ComposerHandlers::default()
                });
                match at.get() {
                    true => composer.tray(
                        DictationTray::new(
                            "tray",
                            DictationState::Offer {
                                size: "480 MB".into(),
                            },
                        )
                        .on_download(|_, _| {})
                        .on_dismiss(move |window, _| {
                            closes.set(false);
                            window.refresh();
                        }),
                    ),
                    false => composer,
                }
            },
        );
        let cx = open(&mut app, draws);
        let presses = |name: &str, cx: &mut VisualTestContext| {
            let all = with_role(Role::Button, cx);
            let names: Vec<_> = all.iter().map(|node| node.node.label()).collect();
            let node = (all.iter())
                .find(|node| node.node.label() == Some(name))
                .unwrap_or_else(|| panic!("{name}, among {names:?}"));
            click(node.bounds.center(), cx);
            (0..3).for_each(|_| frame(cx));
        };
        presses("Dictate", cx);
        assert!(asks.get());
        // The focus is in the tray, on what was pressed there.
        presses("Download", cx);
        for (key, open) in [("escape", false), ("enter", true)] {
            keys(key, cx);
            (0..3).for_each(|_| frame(cx));
            assert_eq!(asks.get(), open, "{key}");
        }
    }

    /// The field is the same one once its words stop arriving: what it keeps, its focus and its scroll among it, is
    /// known by its id.
    #[test]
    fn is_the_same_field_after_dictation() {
        let log = log();
        set(&log, |log| {
            log.dictation = Some(Dictation {
                interim: Some("words arriving".into()),
                ..listening()
            });
        });
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        (0..3).for_each(|_| frame(cx));
        let during = with_role(Role::MultilineTextInput, cx).remove(0).id;
        set(&log, |log| log.dictation = None);
        (0..3).for_each(|_| frame(cx));
        let after = with_role(Role::MultilineTextInput, cx).remove(0).id;
        assert_eq!(during, after);
    }

    /// What the empty field says while it listens goes as the first words arrive over it, and is back once they are gone.
    #[test]
    fn says_it_listens_until_words_arrive_and_never_under_them() {
        let log = log();
        set(&log, |log| log.dictation = Some(listening()));
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        let says = |cx: &mut VisualTestContext| {
            cx.update(|window, _| window.keep_painted_text(true));
            frame(cx);
            let lines = cx.update(|window, _| althar_kit::observe::painted_text(window));
            // What the field itself holds is painted letter by letter.
            let seen: String = (lines.iter())
                .filter(|line| line.color.a * line.opacity > 0.01)
                .map(|line| line.text.as_ref())
                .collect();
            (seen.contains("Listening…"), seen.contains("Hello"))
        };
        assert_eq!(says(cx), (true, false));
        for (heard, says_it) in [(Some("Hello, hello"), false), (None, true)] {
            set(&log, |log| {
                log.dictation = Some(Dictation {
                    interim: heard.map(Into::into),
                    ..listening()
                });
            });
            assert_eq!(says(cx), (says_it, !says_it));
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        }
    }

    /// The newest words arriving stay in sight; the wheel over the field scrolls them, further words then leave them
    /// where they are, and they are followed again from their end.
    #[test]
    fn keeps_the_newest_words_in_sight_as_they_arrive_until_scrolled_up_from() {
        let words = |to: u32| -> SharedString {
            (1..=to)
                .map(|at| format!("w{at}"))
                .collect::<Vec<_>>()
                .join(" ")
                .into()
        };
        let log = log();
        let hear = |to: u32| {
            set(&log, |log| {
                log.dictation = Some(Dictation {
                    interim: Some(words(to)),
                    ..listening()
                });
            });
        };
        hear(900);
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        (0..3).for_each(|_| frame(cx));
        assert_eq!(in_sight(cx).1, 900);
        hear(960);
        (0..3).for_each(|_| frame(cx));
        let (first, last) = in_sight(cx);
        assert_eq!(last, 960);
        // Scrolled up, it shows earlier words, and more of them coming moves nothing.
        wheel(-100., cx);
        let up = in_sight(cx);
        assert!(up.0 < first && up.1 < last, "{up:?} of {:?}", (first, last));
        hear(1100);
        (0..3).for_each(|_| frame(cx));
        assert_eq!(in_sight(cx), up);
        // Back at the end, it follows them again.
        wheel(5000., cx);
        assert_eq!(in_sight(cx).1, 1100);
        hear(1200);
        (0..3).for_each(|_| frame(cx));
        assert_eq!(in_sight(cx).1, 1200);
    }

    #[test]
    fn puts_the_cursor_after_the_draft_it_comes_back_with() {
        let log = log();
        said(&log, "Keep the limiter. Also check the retry path.");
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        focus(cx);
        type_("!", cx);
        assert_eq!(value(&log), "Keep the limiter. Also check the retry path.!");
    }

    #[test]
    fn says_quietly_when_what_was_said_was_written_down_while_you_were_away() {
        let log = log();
        set(&log, |l| {
            l.dictation = Some(Dictation {
                arrived: true,
                ..Dictation::default()
            })
        });
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        assert!(painted(cx).contains("Written down while you were away"));
        set(&log, |l| l.dictation = Some(Dictation::default()));
        frame(cx);
        assert!(!painted(cx).contains("Written down while you were away"));
    }

    #[test]
    fn interrupts_from_the_field_only_while_the_stop_button_is_shown() {
        let log = log();
        set(&log, |l| l.busy = true);
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        focus(cx);
        keys("secondary-.", cx);
        assert_eq!(log.borrow().stops, 1);
        keys(".", cx);
        assert_eq!(log.borrow().stops, 1);
        give(&log, "draft", cx);
        keys("secondary-.", cx);
        give(&log, "", cx);
        set(&log, |l| l.busy = false);
        frame(cx);
        keys("secondary-.", cx);
        assert_eq!(log.borrow().stops, 1);
    }

    #[test]
    fn stops_the_recording_and_sends_once_what_was_said_is_in_the_field() {
        let log = log();
        shot(&log);
        set(&log, |l| l.dictation = Some(listening()));
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        focus(cx);
        keys("enter", cx);
        assert_eq!(log.borrow().stopped_dictation, 1);
        assert!(log.borrow().submitted.is_empty());
        // Being written down: it waits, and the button says so.
        set(&log, |l| {
            l.dictation = Some(Dictation {
                busy: true,
                ..Dictation::default()
            })
        });
        frame(cx);
        assert!(button("Finishing the transcription", cx).is_some());
        assert!(log.borrow().submitted.is_empty());
        give(&log, "Check the retry path.", cx);
        set(&log, |l| l.dictation = Some(Dictation::default()));
        frame(cx);
        frame(cx);
        assert_eq!(log.borrow().submitted, ["Check the retry path."]);
        assert!(button("Finishing the transcription", cx).is_none());
    }

    /// While words arrive, the field is theirs: typing would land where they are about to.
    #[test]
    fn takes_no_typing_while_dictating() {
        let log = log();
        said(&log, "Typed.");
        set(&log, |l| l.dictation = Some(listening()));
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        focus(cx);
        cx.simulate_input("x");
        frame(cx);
        assert_eq!(log.borrow().value, "Typed.");
        set(&log, |l| l.dictation = Some(Dictation::default()));
        frame(cx);
        cx.simulate_input("x");
        frame(cx);
        assert_eq!(log.borrow().value, "Typed.x");
    }

    /// A paste right after typing is a step of its own, as it is on the web.
    #[test]
    fn a_paste_is_a_step_of_its_own() {
        let log = log();
        set(&log, |l| l.history = Some(SharedHistory::default()));
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        focus(cx);
        cx.simulate_input("ab");
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("pasted".into()));
        keys("secondary-v", cx);
        frame(cx);
        assert_eq!(log.borrow().value, "abpasted");
        keys("secondary-z", cx);
        assert_eq!(log.borrow().value, "ab");
    }

    /// Taken off, a comment leaves the composer the focus its button had, so Undo is a key away.
    #[test]
    fn a_comment_taken_off_leaves_the_composer_the_focus() {
        let log = log();
        let undone = Rc::new(std::cell::Cell::new(0));
        let history = SharedHistory::default();
        set(&log, |l| l.history = Some(history.clone()));
        let on = Rc::new(std::cell::Cell::new(true));
        let mut app = app();
        let cx = open(
            &mut app,
            host(&log, |_, _| {}, {
                let (undone, on) = (undone.clone(), on.clone());
                move |c, _| {
                    if !on.get() {
                        return c;
                    }
                    let (history, undone, on) = (history.clone(), undone.clone(), on.clone());
                    let comment = crate::comments::ComposerComment {
                        id: "c1".into(),
                        n: 1,
                        note: "Say what happened.".into(),
                        ..Default::default()
                    };
                    c.comments(vec![CommentChip::new("c1", comment).on_remove(
                        move |window, _| {
                            on.set(false);
                            let undone = undone.clone();
                            history.borrow_mut().push(history::ComposerStep {
                                undo: Rc::new(move |_| {
                                    undone.set(undone.get() + 1);
                                    true
                                }),
                                redo: Rc::new(|_| true),
                            });
                            window.refresh();
                        },
                    )])
                }
            }),
        );
        press("Remove comment 1", cx);
        keys("secondary-z", cx);
        assert_eq!(undone.get(), 1);
    }

    /// Whose turn it ends is the consumer's to say; the kit's own word is the lead.
    #[test]
    fn says_whose_turn_stopping_ends() {
        let log = log();
        set(&log, |l| l.busy = true);
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        press("Interrupt the lead", cx);
        assert_eq!(log.borrow().stops, 1);
        let named = host(
            &log,
            |p, _| p.stop = Some("Interrupt the coordinator".into()),
            |c, _| c,
        );
        let mut app = crate::harness::app();
        let cx = open(&mut app, named);
        assert!(button("Interrupt the lead", cx).is_none());
        press("Interrupt the coordinator", cx);
        assert_eq!(log.borrow().stops, 2);
    }

    #[test]
    fn does_not_stop_what_is_already_being_written_down_and_waits_for_it() {
        let log = log();
        shot(&log);
        said(&log, "Typed.");
        set(&log, |l| {
            l.dictation = Some(Dictation {
                busy: true,
                ..Dictation::default()
            })
        });
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        press("Send", cx);
        assert_eq!(log.borrow().stopped_dictation, 0);
        assert!(log.borrow().submitted.is_empty());
        give(&log, "Typed. And said.", cx);
        set(&log, |l| l.dictation = Some(Dictation::default()));
        frame(cx);
        frame(cx);
        assert_eq!(log.borrow().submitted, ["Typed. And said."]);
    }

    /// The web's `failed` is an object told apart by identity, so a second failure while one is kept is a new one; the
    /// port holds whether there is one. A failure where there was none is the case it can tell.
    #[test]
    fn sends_nothing_when_it_ended_in_a_new_failure_and_says_why_until_it_is_dealt_with() {
        let log = log();
        shot(&log);
        said(&log, "Typed.");
        set(&log, |l| l.dictation = Some(listening()));
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        focus(cx);
        keys("enter", cx);
        set(&log, |l| {
            l.dictation = Some(Dictation {
                busy: true,
                ..Dictation::default()
            })
        });
        frame(cx);
        set(&log, |l| {
            l.dictation = Some(Dictation {
                failed: Some(FailedRecording(1)),
                ..Dictation::default()
            })
        });
        frame(cx);
        frame(cx);
        assert!(log.borrow().submitted.is_empty());
        assert!(painted(cx).contains("Not sent"), "{}", painted(cx));
        // It can be put away without dealing with the failure.
        let dismiss = with_role(Role::Button, cx)
            .into_iter()
            .find(|node| node.node.label().is_some_and(|l| l.contains("Dismiss")))
            .expect("a Dismiss button");
        click(dismiss.bounds.center(), cx);
        assert!(!painted(cx).contains("Not sent"));
        set(&log, |l| l.dictation = Some(Dictation::default()));
        frame(cx);
        assert!(!painted(cx).contains("Not sent"));
    }

    #[test]
    fn goes_on_with_what_is_there_when_it_ended_with_an_earlier_failure_still_kept() {
        let log = log();
        shot(&log);
        said(&log, "Typed.");
        let kept = || Some(FailedRecording(1));
        set(&log, |l| {
            l.dictation = Some(Dictation {
                failed: kept(),
                ..listening()
            })
        });
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        focus(cx);
        keys("enter", cx);
        give(&log, "Typed. Said.", cx);
        set(&log, |l| {
            l.dictation = Some(Dictation {
                failed: kept(),
                ..Dictation::default()
            })
        });
        frame(cx);
        frame(cx);
        assert_eq!(log.borrow().submitted, ["Typed. Said."]);
    }

    #[test]
    fn holds_back_what_failed_while_an_earlier_failure_was_still_kept() {
        let log = log();
        said(&log, "Typed.");
        let failed = |which| Dictation {
            failed: Some(FailedRecording(which)),
            ..Dictation::default()
        };
        set(&log, |l| {
            l.dictation = Some(Dictation {
                failed: Some(FailedRecording(1)),
                ..listening()
            })
        });
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        focus(cx);
        keys("enter", cx);
        set(&log, |l| l.dictation = Some(failed(2)));
        frame(cx);
        frame(cx);
        assert!(log.borrow().submitted.is_empty());
        assert!(painted(cx).contains("Not sent"), "{}", painted(cx));
    }

    #[test]
    fn sends_now_with_command_enter_when_the_voice_note_is_all_there_is_once_it_is_written_down() {
        let log = log();
        set(&log, |l| {
            l.busy = true;
            l.dictation = Some(listening());
        });
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        focus(cx);
        keys("secondary-enter", cx);
        assert_eq!(log.borrow().stopped_dictation, 1);
        give(&log, "Said.", cx);
        set(&log, |l| l.dictation = Some(Dictation::default()));
        frame(cx);
        frame(cx);
        assert_eq!(log.borrow().now, ["Said."]);
        assert!(log.borrow().submitted.is_empty());
    }

    #[test]
    fn sends_at_once_when_nothing_dictates() {
        let log = log();
        shot(&log);
        said(&log, "Typed.");
        set(&log, |l| l.dictation = Some(Dictation::default()));
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        focus(cx);
        keys("enter", cx);
        assert_eq!(log.borrow().submitted, ["Typed."]);
        assert_eq!(log.borrow().stopped_dictation, 0);
    }
}

mod history_in_the_composer {
    use super::*;

    fn with_images(words: &str) -> (Shared, gpui_kit::TestAppContext) {
        let log = log();
        {
            let mut now = log.borrow_mut();
            now.value = words.into();
            now.images = vec!["one.png".into(), "two.png".into()];
            now.history = Some(Rc::new(RefCell::new(history::ComposerHistory::default())));
        }
        (log, app())
    }

    fn shown(cx: &mut VisualTestContext) -> Vec<String> {
        names(Role::Image, cx)
    }

    /// The field focused by a press on it (the images' buttons come first among the tab stops).
    fn into_field(cx: &mut VisualTestContext) {
        let field = with_role(Role::MultilineTextInput, cx)
            .into_iter()
            .next()
            .expect("the field");
        click(field.bounds.center(), cx);
        keys("end", cx);
    }

    #[test]
    fn takes_back_words_and_attachments_in_turn_as_the_keys_say() {
        let (log, mut app) = with_images("Look");
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        press("Remove one.png", cx);
        assert_eq!(shown(cx), ["two.png"]);
        into_field(cx);
        keys("secondary-z", cx);
        assert_eq!(shown(cx), ["one.png", "two.png"]);
        keys(redo_key(), cx);
        assert_eq!(shown(cx), ["two.png"]);
    }

    /// The web's composer takes the focus itself as an image goes (its form), so ⌘Z works with no click into the field.
    #[test]
    fn takes_the_focus_as_an_image_is_taken_off_and_command_z_puts_it_back_where_it_was() {
        let (log, mut app) = with_images("Look");
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        press("Remove one.png", cx);
        assert_eq!(shown(cx), ["two.png"]);
        keys("secondary-z", cx);
        assert_eq!(shown(cx), ["one.png", "two.png"]);
    }

    #[test]
    fn takes_back_the_words_typed_after_an_image_went_the_letter_deleted_since_included_before_the_image()
     {
        let (log, mut app) = with_images("Look");
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        press("Remove two.png", cx);
        into_field(cx);
        type_("!", cx);
        keys("backspace", cx);
        assert_eq!(value(&log), "Look");
        keys("secondary-z", cx);
        assert_eq!(value(&log), "Look!");
        assert_eq!(shown(cx), ["one.png"]);
        keys("secondary-z", cx);
        assert_eq!(value(&log), "Look");
        assert_eq!(shown(cx), ["one.png"]);
        keys("secondary-z", cx);
        assert_eq!(shown(cx), ["one.png", "two.png"]);
    }

    /// The web's field hears its own Undo and Redo, from the menu, as `beforeinput`; here they are the field's
    /// actions, which a menu's items dispatch.
    #[test]
    fn makes_the_fields_own_undo_and_redo_from_the_menu_the_historys() {
        let (log, mut app) = with_images("Look");
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        press("Remove one.png", cx);
        into_field(cx);
        cx.dispatch_action(Undo);
        frame(cx);
        assert_eq!(shown(cx), ["one.png", "two.png"]);
        cx.dispatch_action(Redo);
        frame(cx);
        assert_eq!(shown(cx), ["two.png"]);
    }

    #[test]
    fn takes_back_words_put_in_other_than_by_typing_as_a_step_of_their_own() {
        let (log, mut app) = with_images("Look");
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        into_field(cx);
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(", pasted".into()));
        keys("secondary-v", cx);
        assert_eq!(value(&log), "Look, pasted");
        keys("secondary-z", cx);
        assert_eq!(value(&log), "Look");
        keys(redo_key(), cx);
        assert_eq!(value(&log), "Look, pasted");
    }

    /// Sent, its consumer empties it and its history: Undo has nothing to bring back, or it would go twice.
    #[test]
    fn a_message_sent_isnt_brought_back() {
        let (log, mut app) = with_images("Look");
        let history = log.borrow().history.clone().unwrap();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        into_field(cx);
        type_(" here", cx);
        keys("enter", cx);
        assert_eq!(log.borrow().submitted, ["Look here"]);
        history.borrow_mut().clear();
        give(&log, "", cx);
        keys("secondary-z", cx);
        assert_eq!(value(&log), "");
        // What is written after is taken back to nothing, and no further.
        type_("Next", cx);
        keys("secondary-z", cx);
        keys("secondary-z", cx);
        assert_eq!(value(&log), "");
    }

    #[test]
    fn takes_back_words_put_in_from_outside_the_field_a_step_of_their_own_among_attachments() {
        let (log, mut app) = with_images("Look");
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        press("Remove one.png", cx);
        give(&log, "Look, as dictated", cx);
        press("Remove two.png", cx);
        assert!(shown(cx).is_empty());
        into_field(cx);
        keys("secondary-z", cx);
        assert_eq!(shown(cx), ["two.png"]);
        assert_eq!(value(&log), "Look, as dictated");
        keys("secondary-z", cx);
        assert_eq!(value(&log), "Look");
        assert_eq!(shown(cx), ["two.png"]);
        keys("secondary-z", cx);
        assert_eq!(shown(cx), ["one.png", "two.png"]);
    }

    #[test]
    fn keeps_where_the_caret_was_as_the_field_is_left_for_words_put_in_from_outside_it_and_makes_no_step_of_it()
     {
        let (log, mut app) = with_images("Look here");
        let history = log.borrow().history.clone().unwrap();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        into_field(cx);
        keys("home right right right right", cx);
        cx.update(|window, cx| window.blur(cx));
        frame(cx);
        assert_eq!(
            history.borrow().known(),
            Some(&history::ComposerWords::at("Look here", 4))
        );
        let mut put = false;
        let undone = cx.update(|_, cx| {
            history
                .borrow_mut()
                .undo(Some(&mut |_: &history::ComposerWords| put = true), cx)
        });
        assert!(!undone && !put);
    }

    #[test]
    fn leaves_the_words_as_they_are_while_dictation_writes_into_them_and_still_puts_back_an_attachment()
     {
        let (log, mut app) = with_images("Look");
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        into_field(cx);
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(", pasted".into()));
        keys("secondary-v", cx);
        press("Remove one.png", cx);
        log.borrow_mut().dictation = Some(Dictation {
            elapsed: Some("0:02".into()),
            ..Dictation::default()
        });
        frame(cx);
        into_field(cx);
        keys("secondary-z", cx);
        assert_eq!(shown(cx), ["one.png", "two.png"]);
        keys("secondary-z", cx);
        assert_eq!(value(&log), "Look, pasted");
        log.borrow_mut().dictation = Some(Dictation::default());
        frame(cx);
        keys("secondary-z", cx);
        assert_eq!(value(&log), "Look");
    }
}

mod picking {
    use super::*;

    fn pick(name: &str, group: &str, does: Option<&str>) -> ComposerPick {
        ComposerPick {
            name: name.to_string().into(),
            group: group.to_string().into(),
            does: does.map(|does| does.to_string().into()),
            icon: None,
        }
    }

    fn source() -> PickSource {
        PickSource {
            sign: "/".into(),
            picks: vec![
                pick("review", "Skills", None),
                pick("release-notes", "Skills", None),
                pick("docs:search", "Skills", Some("Search the docs")),
                pick("init", "Agent’s commands", None),
            ],
            note: None,
        }
    }

    fn picking(
        log: &Shared,
        commands: Vec<ComposerCommand>,
        sources: Vec<PickSource>,
    ) -> impl Fn(&mut Window, &mut App) -> gpui_kit::AnyElement + 'static {
        log.borrow_mut().history = Some(Rc::new(RefCell::new(history::ComposerHistory::default())));
        host(
            log,
            |_, _| {},
            move |c, _| c.commands(commands.clone()).picks(sources.clone()),
        )
    }

    #[test]
    fn lists_the_picks_under_their_headings_and_enter_puts_one_in_the_words_rather_than_sending() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, picking(&log, Vec::new(), vec![source()]));
        focus(cx);
        type_("run /", cx);
        assert_eq!(names(Role::Group, cx), ["Skills", "Agent’s commands"]);
        keys("down enter", cx);
        assert_eq!(value(&log), "run /release-notes ");
        assert!(log.borrow().submitted.is_empty());
        assert!(!listed(cx));
        // Taken back whole by Undo.
        keys("secondary-z", cx);
        assert_eq!(value(&log), "run /");
    }

    #[test]
    fn takes_one_by_tab_too_and_escape_shuts_the_list_until_something_is_written() {
        let log = log();
        let mut app = app();
        let cx = open(&mut app, picking(&log, Vec::new(), vec![source()]));
        focus(cx);
        type_("/rev", cx);
        keys("escape", cx);
        assert!(!listed(cx));
        type_("i", cx);
        keys("tab", cx);
        assert_eq!(value(&log), "/review ");
    }

    #[test]
    fn sends_what_is_written_picks_and_all_once_the_list_is_shut() {
        let log = log();
        said(&log, "/review the change");
        let mut app = app();
        let cx = open(&mut app, picking(&log, Vec::new(), vec![source()]));
        focus(cx);
        // The caret starts at the draft's start natively (see `puts_the_cursor_after_the_draft_it_comes_back_with`).
        keys("end", cx);
        keys("enter", cx);
        assert_eq!(log.borrow().submitted, ["/review the change"]);
    }

    fn compact(log: &Shared) -> ComposerCommand {
        let log = log.clone();
        ComposerCommand::new(
            "compact",
            "Compact the context",
            IconName::Tool,
            move |words, _, _| log.borrow_mut().ran.push(format!("compact:{words}")),
        )
    }

    #[test]
    fn keeps_a_pick_taken_at_the_start_a_pick_where_a_command_of_althars_has_its_name_and_sends_it_with_the_words_after_it()
     {
        let log = log();
        let theirs = PickSource {
            sign: "/".into(),
            picks: vec![pick(
                "compact",
                "Claude Code’s commands",
                Some("Its own compact"),
            )],
            note: None,
        };
        let mut app = app();
        let cx = open(&mut app, picking(&log, vec![compact(&log)], vec![theirs]));
        focus(cx);
        type_("/comp", cx);
        assert_eq!(rows(cx).len(), 2);
        // Althar's first, then the agent's: the keys move onto the agent's.
        keys("down enter", cx);
        assert_eq!(value(&log), "/compact ");
        type_("now", cx);
        assert_eq!(value(&log), "/compact now");
        keys("enter", cx);
        assert!(log.borrow().ran.is_empty());
        assert_eq!(log.borrow().submitted, ["/compact now"]);
    }

    #[test]
    fn sends_words_given_back_that_start_with_such_a_pick_to_the_agent_rather_than_run_althars_command()
     {
        let log = log();
        said(&log, "/ship it to staging");
        let ship = {
            let log = log.clone();
            ComposerCommand::new(
                "ship",
                "Ship the change",
                IconName::Tool,
                move |words, _, _| log.borrow_mut().ran.push(format!("ship:{words}")),
            )
        };
        let theirs = PickSource {
            sign: "/".into(),
            picks: vec![pick("ship", "Skills", None)],
            note: None,
        };
        let mut app = app();
        let cx = open(&mut app, picking(&log, vec![ship], vec![theirs]));
        focus(cx);
        keys("end", cx);
        keys("enter", cx);
        assert!(log.borrow().ran.is_empty());
        assert_eq!(log.borrow().submitted, ["/ship it to staging"]);
        // Alone, the name is Althar's command, as the list offers it first.
        give(&log, "/ship", cx);
        assert!(rows(cx)[0].contains("Ship the change"), "{:?}", rows(cx));
    }

    #[test]
    fn sends_a_word_only_a_word_of_a_picks_name_starts_with_as_a_route_on_enter_unless_the_keys_moved_onto_one()
     {
        let log = log();
        let routes = PickSource {
            sign: "/".into(),
            picks: vec![pick("rapid-api", "Skills", None)],
            note: None,
        };
        let mut app = app();
        let cx = open(&mut app, picking(&log, Vec::new(), vec![routes]));
        focus(cx);
        type_("fix the handler for /api", cx);
        assert!(listed(cx));
        keys("enter", cx);
        assert_eq!(log.borrow().submitted, ["fix the handler for /api"]);
    }
}

mod microphone {
    use super::*;

    /// `ChoosingTheMicrophone`'s end: Escape shuts the microphones' menu, and focus goes back to its button.
    #[test]
    fn escape_shuts_the_microphones_and_focus_goes_back_to_their_button() {
        let log = log();
        let mut app = app();
        let cx = open(
            &mut app,
            host(
                &log,
                |p, _| {
                    p.dictation = Some(Dictation {
                        inputs: Some(Vec::new()),
                        ..Dictation::default()
                    })
                },
                |c, _| {
                    c.handlers(ComposerHandlers {
                        on_choose_input: Some(Rc::new(|_, _, _| {})),
                        ..ComposerHandlers::default()
                    })
                },
            ),
        );
        cx.simulate_accessibility_activation();
        press("Choose the microphone", cx);
        crate::harness::after(std::time::Duration::from_millis(400), cx);
        assert!(with_role(Role::Menu, cx).len() == 1, "the menu opens");
        keys("escape", cx);
        crate::harness::after(std::time::Duration::from_millis(400), cx);
        crate::harness::after(std::time::Duration::from_millis(400), cx);
        assert!(with_role(Role::Menu, cx).is_empty(), "the menu shuts");
        let chooser = button("Choose the microphone", cx).unwrap();
        let tree = cx
            .update(|window, _| window.debug_a11y_tree_json())
            .unwrap_or_default();
        let tree: serde_json::Value = serde_json::from_str(&tree).unwrap_or_default();
        let focus = tree["gpui_focus"].as_str().map(str::to_owned);
        let id = focus
            .as_deref()
            .and_then(|key| tree["nodes"][key]["accesskit_id"].as_str())
            .and_then(|id| id.parse::<u64>().ok());
        assert_eq!(
            id,
            Some(chooser.id),
            "focus goes back to the button: {focus:?}"
        );
    }
}

mod send_now {
    use gpui_kit::{ParentElement as _, Styled as _, div, px};

    use super::*;

    /// `NarrowFoot`: where the foot is narrower than 520 px, Send now says only its key, as its container query
    /// has it, and keeps its name.
    #[test]
    fn says_its_words_only_where_the_foot_has_room() {
        for (width, said) in [(700., true), (300., false)] {
            let log = log();
            log.borrow_mut().busy = true;
            log.borrow_mut().value = "Stop, the limiter belongs in charges.".into();
            let draw = host(&log, |_, _| {}, |c, _| c);
            let mut app = app();
            let cx = open(&mut app, move |window, cx| {
                div()
                    .w(px(width))
                    .child(draw(window, cx))
                    .into_any_element()
            });
            // The container's size holds from the frame after it was measured.
            frame(cx);
            let send_now = button("Send now", cx).expect("Send now is named");
            let words = crate::harness::words_of(&send_now, cx);
            assert_eq!(words.contains("Send now"), said, "{width} px: {words:?}");
        }
    }
}

mod narrowest {
    use gpui_kit::{ParentElement as _, Styled as _, div, px};

    use super::*;
    use crate::model_pick::{ModelPick, ModelPickProps};

    /// Narrowest, the picker is its mark and effort: its model's name goes, and how it is reached with it.
    #[test]
    fn the_picker_says_how_its_model_is_reached_only_beside_its_name() {
        for (width, said) in [(700., true), (300., false)] {
            let log = log();
            let draw = host(
                &log,
                |_, _| {},
                |composer, _| {
                    let model = serde_json::json!({
                        "id": "small", "name": "Small", "short": "Small", "via": "via the kestrel runtime",
                    });
                    composer.picker(ModelPick::new(
                        "pick",
                        ModelPickProps {
                            model: serde_json::from_value(model).unwrap(),
                            owner: "Lead".into(),
                            ..ModelPickProps::default()
                        },
                    ))
                },
            );
            let mut app = app();
            let cx = open(&mut app, move |window, cx| {
                div()
                    .w(px(width))
                    .child(draw(window, cx))
                    .into_any_element()
            });
            cx.simulate_accessibility_activation();
            // The container's size holds from the frame after it was measured.
            frame(cx);
            frame(cx);
            let tree = cx
                .update(|window, _| window.debug_a11y_tree_json())
                .unwrap_or_default();
            assert_eq!(tree.contains("via the kestrel runtime"), said, "{width} px");
        }
    }
}

mod on_the_edge {
    use gpui_kit::{ParentElement as _, Styled as _, div, px};

    use super::*;
    use crate::{
        harness::{text_of, with_attr},
        merging_pill::{MergingBack, MergingPill, MergingPillProps, MergingRow},
    };

    fn merging() -> Vec<MergingRow> {
        const PULL: &str = "https://github.com/kestrel/api/pull/";
        serde_json::from_value(serde_json::json!([
            {"key": "1", "label": "#1224", "title": "Plan card offers Runs on", "url": format!("{PULL}1224"), "state": "merged"},
            {"key": "2", "label": "#1226", "title": "Keep for later shelves a task", "url": format!("{PULL}1226"),
             "state": "sent_back", "reason": "its checks failed. Its lead is on it."},
            {"key": "3", "label": "Workers readiness", "title": "", "url": null, "state": "waiting",
             "once": "once its checks pass"}
        ]))
        .unwrap()
    }

    /// A composer 700 px wide, lower in the window so what floats on its top edge is in it.
    fn wide(composer: gpui_kit::AnyElement) -> gpui_kit::AnyElement {
        div()
            .w(px(700.))
            .pt(px(400.))
            .child(composer)
            .into_any_element()
    }

    /// A chip floats over the end of the thread: pointed at, what is under it isn't, as beside the chip it is.
    #[test]
    fn what_floats_keeps_the_pointer_from_what_is_under_it() {
        let log = log();
        let mut app = app();
        let draw = host(
            &log,
            |_, _| {},
            |c, _| {
                c.above(MergingPill::new(
                    "pill",
                    MergingPillProps {
                        rows: merging(),
                        ..MergingPillProps::default()
                    },
                ))
            },
        );
        let under = Rc::new(std::cell::Cell::new(false));
        let cx = open(&mut app, {
            let under = under.clone();
            move |window, cx| {
                let under = under.clone();
                let turn = div()
                    .id("turn")
                    .absolute()
                    .inset_0()
                    .on_hover(move |on, _, _| under.set(*on));
                div()
                    .relative()
                    .child(turn)
                    .child(wide(draw(window, cx)))
                    .into_any_element()
            }
        });
        frame(cx);
        let pill = (with_role(Role::Button, cx).into_iter())
            .find(|node| {
                node.node
                    .label()
                    .is_some_and(|label| label.starts_with("Merging:"))
            })
            .expect("the pill")
            .bounds;
        let none = gpui_kit::Modifiers::none();
        let beside = gpui_kit::point(pill.right() + px(60.), pill.center().y);
        cx.simulate_mouse_move(beside, None, none);
        assert!(under.get(), "beside it");
        cx.simulate_mouse_move(pill.center(), None, none);
        assert!(!under.get(), "on it");
    }

    /// `MergingPill.test.tsx`' "folds back on Escape, but not on a field's own Escape": Escape in the composer's field
    /// is the field's, and the card over it stays open.
    #[test]
    fn a_fields_own_escape_leaves_the_merging_card_open() {
        let log = log();
        let mut app = app();
        let draw = host(
            &log,
            |_, _| {},
            |c, _| {
                c.above(MergingPill::new(
                    "pill",
                    MergingPillProps {
                        rows: merging(),
                        default_open: true,
                        ..MergingPillProps::default()
                    },
                ))
            },
        );
        let cx = open(&mut app, move |window, cx| wide(draw(window, cx)));
        let field = with_role(Role::MultilineTextInput, cx).remove(0);
        click(field.bounds.center(), cx);
        assert!(field_focused(cx));
        keys("escape", cx);
        assert_eq!(with_role(Role::Region, cx).len(), 1);
    }

    fn field_focused(cx: &mut VisualTestContext) -> bool {
        with_role(Role::MultilineTextInput, cx)
            .iter()
            .any(|field| field.focused)
    }

    /// `MergingPill.test.tsx`: the pill and why one came back are in what floats on the composer's edge.
    #[test]
    fn the_merging_pill_sits_on_the_composers_edge_beside_what_else_floats_there() {
        let log = log();
        let mut app = app();
        let draw = host(
            &log,
            |_, _| {},
            |c, _| {
                c.above(MergingPill::new(
                    "pill",
                    MergingPillProps {
                        rows: merging(),
                        ..MergingPillProps::default()
                    },
                ))
                .notice(MergingBack::new(merging()))
            },
        );
        let cx = open(&mut app, move |window, cx| wide(draw(window, cx)));
        frame(cx);
        let edge = with_attr("data-composer-floats", cx);
        assert_eq!(edge.len(), 1);
        let pill = with_role(Role::Button, cx)
            .into_iter()
            .find(|node| {
                node.node
                    .label()
                    .is_some_and(|label| label.starts_with("Merging:"))
            })
            .expect("the pill");
        let (on, it) = (edge[0].bounds, pill.bounds);
        assert!(
            on.left() <= it.left()
                && it.right() <= on.right()
                && on.top() <= it.top()
                && it.bottom() <= on.bottom(),
            "the pill {it:?} on the edge {on:?}"
        );
        let said = text_of(&edge[0], cx);
        assert!(
            said.contains("#1226 sent back. Its checks failed. Its lead is on it."),
            "{said}"
        );
    }
}

/// The kit's `Quoted` and `UndoTakesItBack` stories: a quote put in from outside the field.
mod quoted {
    use super::*;

    #[test]
    fn undo_takes_back_what_was_written_after_a_quote_then_the_quote_whole() {
        let log = log();
        let history = SharedHistory::default();
        log.borrow_mut().history = Some(history.clone());
        let mut app = app();
        let cx = open(&mut app, host(&log, |_, _| {}, |c, _| c));
        let put = quote::quote_into(&mut history.borrow_mut(), "", "Queue them.");
        assert_eq!(put.text, "> Queue them.\n\n");
        give(&log, &put.text, cx);
        focus(cx);
        type_("Yes", cx);
        assert_eq!(value(&log), "> Queue them.\n\nYes");
        crate::harness::keys("secondary-z", cx);
        assert_eq!(value(&log), "> Queue them.\n\n");
        crate::harness::keys("secondary-z", cx);
        assert_eq!(value(&log), "");
    }
}

/// One composer takes another's place with the person in it, and a key pressed before the window has drawn that goes to
/// the one drawn: the window draws, then gives the key out.
#[test]
fn a_key_pressed_as_a_composer_takes_anothers_place_goes_to_it() {
    let mut app = app();
    let second = Rc::new(std::cell::Cell::new(false));
    let asked = Rc::new(std::cell::Cell::new(false));
    let submitted: Rc<RefCell<Vec<String>>> = Rc::default();
    let cx = open(&mut app, {
        let (second, asked, submitted) = (second.clone(), asked.clone(), submitted.clone());
        move |_, _| {
            let id = match second.get() {
                true => "second",
                false => "first",
            };
            let (asked, submitted) = (asked.clone(), submitted.clone());
            let props = ComposerProps {
                value: "Make it calmer".into(),
                placeholder: "Ask about it".into(),
                ..ComposerProps::default()
            };
            Composer::new(id, props)
                .handlers(ComposerHandlers {
                    on_submit: Some(Rc::new(move |words, _, _| {
                        submitted.borrow_mut().push(format!("{id}: {words}"));
                    })),
                    ..ComposerHandlers::default()
                })
                .takes_focus(move || asked.take().then_some(None))
                .into_any_element()
        }
    });
    focus(cx);
    second.set(true);
    asked.set(true);
    cx.update(|window, cx| {
        window.refresh();
        let enter = gpui_kit::Keystroke::parse("enter").expect("a key");
        window.dispatch_keystroke(enter, cx);
    });
    frame(cx);
    assert_eq!(*submitted.borrow(), ["second: Make it calmer"]);
}

/// Its field's Enter reached the field again through what the commands put in it, and every composer drawn stayed: its
/// words as they were laid out, and all its handlers hold.
#[test]
fn one_no_longer_drawn_is_let_go_with_its_handlers() {
    let mut app = app();
    let (held, shown) = (Rc::new(()), Rc::new(Cell::new(true)));
    let cx = open(&mut app, {
        let (held, shown) = (held.clone(), shown.clone());
        move |_, _| {
            if !shown.get() {
                return gpui_kit::div().into_any_element();
            }
            let held = held.clone();
            let on = ComposerHandlers {
                on_submit: Some(Rc::new(move |_, _, _| drop(held.clone()))),
                ..ComposerHandlers::default()
            };
            Composer::new("composer", ComposerProps::default())
                .handlers(on)
                .into_any_element()
        }
    });
    frame(cx);
    assert!(Rc::strong_count(&held) > 2);
    shown.set(false);
    // A frame without it, and the one its states went with is gone.
    (0..3).for_each(|_| frame(cx));
    assert_eq!(Rc::strong_count(&held), 2, "the test's and its screen's");
}
