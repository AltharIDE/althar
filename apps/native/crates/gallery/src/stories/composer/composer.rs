//! `composer/Composer`: `<Composer value placeholder onChange onSubmit picker? meter? above? notice? … />`.

use std::{rc::Rc, time::Duration};

use althar_kit_composer::{
    comments::{CommentChip, ComposerComment},
    composer::{
        AddedBy, AddedFile, Composer, ComposerFile, ComposerHandlers, ComposerImage, ComposerProps,
        Dictation, DictationInput, FailedRecording, QueuedMessage, SharedHistory,
        history::{ComposerStep, put_back},
    },
    context_ring::{ContextRing, ContextRingProps},
};
use gpui_kit::{
    AnyElement, App, Entity, IntoElement, ParentElement as _, SharedString, Styled as _, Task,
    Window, div, px,
};

use althar_kit::{aria::AriaExt as _, css::El, observe::Observe as _, text::inline::Inline};
use gpui_kit::{InteractiveElement as _, StatefulInteractiveElement as _};
use serde::Deserialize as _;

use crate::tree::{Handler, Props, Registry};

const STORIES: &str = "src/composer/Composer/Composer.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component("src/composer/Composer/Composer.tsx", "Composer", composer);
    registry.local(STORIES, "Example", example);
    registry.local(STORIES, "SendWhileDictating", send_while_dictating);
    registry.local(STORIES, "FirstTime", first_time);
    registry.local(STORIES, "Picker", |props, window, cx| {
        super::model_pick::picker(props.id(), window, cx)
    });
}

/// The microphones a Mac with a headset and a USB microphone names (`INPUTS`).
fn inputs() -> Vec<DictationInput> {
    [
        ("built-in", "MacBook Pro Microphone"),
        ("airpods", "AirPods Pro"),
        ("usb", "Shure MV7"),
    ]
    .into_iter()
    .map(|(id, label)| DictationInput {
        id: id.into(),
        label: label.into(),
    })
    .collect()
}

/// What a voice looks like to the bars (`voice`): a slow swell with some grain, the same on every run.
fn voice(t: u32) -> Vec<f32> {
    (0..12)
        .map(|i| {
            let (t, i) = (t as f32, i as f32);
            ((t + i) * 0.7).sin().abs() * ((t - i) * 0.31).cos().abs()
        })
        .collect()
}

/// The words the transcriber hears by default (`SAID`).
const SAID: &str = "Also check the webhook retry path while you are in there.";

/// `0:04`.
fn clock(seconds: u32) -> String {
    format!("0:{seconds:02}")
}

/// What the stories' host keeps: what is written, the microphone, what is attached and queued, and the recording.
#[derive(Default)]
struct Host {
    value: SharedString,
    input: Option<SharedString>,
    images: Vec<ComposerImage>,
    files: Vec<ComposerFile>,
    note: Option<SharedString>,
    queue: Vec<QueuedMessage>,
    seconds: Option<u32>,
    tick: u32,
    /// How many files were added, to name each.
    added: u32,
    /// The recording's timers, while it runs.
    timers: Option<Task<()>>,
    /// What was taken off, to put back with Undo: kept beside the draft, as the desktop keeps it.
    history: SharedHistory,
}

/// Takes one off a list of the host's, as a step Undo puts back where it was (`takeOff`).
fn take_off<T: Clone + 'static>(
    host: &Entity<Host>,
    list: fn(&mut Host) -> &mut Vec<T>,
    id: fn(&T) -> &SharedString,
) -> WithId {
    let host = host.clone();
    Rc::new(
        move |key: SharedString, window: &mut Window, cx: &mut App| {
            let (one, before) = {
                let mut found = None;
                host.update(cx, |host, _| {
                    let items = list(host);
                    if let Some(at) = items.iter().position(|x| id(x) == &key) {
                        let before: Vec<SharedString> =
                            items[..at].iter().map(|x| id(x).clone()).collect();
                        found = Some((items.remove(at), before));
                    }
                });
                match found {
                    Some(found) => found,
                    None => return,
                }
            };
            let (back, again, history) =
                (host.clone(), host.clone(), host.read(cx).history.clone());
            let (put, gone) = (one.clone(), key.clone());
            history.borrow_mut().push(ComposerStep {
                undo: Rc::new(move |cx: &mut App| {
                    let before: Vec<&str> = before.iter().map(|x| x.as_ref()).collect();
                    back.update(cx, |host, _| {
                        let items = list(host);
                        *items = put_back(items, put.clone(), &before, |x| id(x).as_ref());
                    });
                    true
                }),
                redo: Rc::new(move |cx: &mut App| {
                    let gone = gone.clone();
                    again.update(cx, |host, _| list(host).retain(|x| id(x) != &gone));
                    true
                }),
            });
            window.refresh();
        },
    )
}

/// How long a frame is.
const FRAME_NS: u64 = 1_000_000_000 / 60;

/// Starts the recording's timers: a second each second, a tick of the bars every 140 ms. What a timer sets is styled
/// at the page's next frame on the web (the conformance suite's README, "When"): each is given at the first frame
/// (every 1/60 s) at or after it is due, so what it sets going starts where the web's does.
fn start(host: &Entity<Host>, window: &mut Window, cx: &mut App) {
    let kept = host.downgrade();
    let task = window.spawn(cx, async move |cx| {
        let mut ms = 0u32;
        let begun = cx.update(|_, cx| althar_kit::motion::now(cx));
        let Ok(begun) = begun else { return };
        loop {
            ms += 20;
            let due = Duration::from_millis(u64::from(ms));
            let due = match ms.is_multiple_of(1000) || ms.is_multiple_of(140) {
                true => Duration::from_nanos((due.as_nanos() as u64).div_ceil(FRAME_NS) * FRAME_NS),
                false => due,
            };
            // From when it began, as an interval keeps its beat: a wait that ends late makes the next one shorter.
            let Ok(now) = cx.update(|_, cx| althar_kit::motion::now(cx)) else {
                return;
            };
            cx.background_executor()
                .timer(due.saturating_sub(now.saturating_duration_since(begun)))
                .await;
            // Nothing it sets changes at the rest, and a story of ten composers draws them all again for each one's.
            if !ms.is_multiple_of(1000) && !ms.is_multiple_of(140) {
                continue;
            }
            let Some(host) = kept.upgrade() else { return };
            let ok = cx.update(|window, cx| {
                host.update(cx, |host, _| {
                    if ms.is_multiple_of(1000) {
                        host.seconds = host.seconds.map(|n| n + 1);
                    }
                    if ms.is_multiple_of(140) {
                        host.tick += 1;
                    }
                });
                window.refresh();
            });
            if ok.is_err() {
                return;
            }
        }
    });
    host.update(cx, |host, _| host.timers = Some(task));
}

/// `Example`: a host standing in for the app, as the stories wire the composer (`Composer.stories.tsx`).
fn example(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let recording = props.get::<bool>("recording").unwrap_or(false);
    let streaming = props.get::<bool>("streaming").unwrap_or(false);
    let pace = props.get::<f64>("pace").unwrap_or(1.) as usize;
    let transcript: Vec<String> = props
        .get::<Vec<String>>("transcript")
        .unwrap_or_else(|| SAID.split(' ').map(String::from).collect());
    let busy = props.get::<bool>("busy").unwrap_or(false);
    let takes_files = props.get::<bool>("takesFiles").unwrap_or(false);
    let first = window.use_keyed_state((id.clone(), "fresh"), cx, |_, _| true);
    let host = window.use_keyed_state((id.clone(), "host"), cx, |_, _| {
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum Waiting {
            Said(SharedString),
            With {
                text: SharedString,
                attached: SharedString,
            },
        }
        let waiting = props.get::<Vec<Waiting>>("waiting").unwrap_or_default();
        Host {
            value: props.get::<String>("initial").unwrap_or_default().into(),
            images: props.get("pictures").unwrap_or_default(),
            files: props.get("documents").unwrap_or_default(),
            queue: waiting
                .into_iter()
                .enumerate()
                .map(|(at, said)| match said {
                    Waiting::Said(text) => QueuedMessage {
                        id: format!("q{at}").into(),
                        text,
                        ..QueuedMessage::default()
                    },
                    Waiting::With { text, attached } => QueuedMessage {
                        id: format!("q{at}").into(),
                        text,
                        attached: Some(attached),
                        ..QueuedMessage::default()
                    },
                })
                .collect(),
            seconds: recording.then_some(4),
            ..Host::default()
        }
    });
    if *first.read(cx) {
        first.update(cx, |first, _| *first = false);
        if recording {
            start(&host, window, cx);
        }
    }
    let now = host.read(cx);
    let heard = streaming.then(|| {
        let words = transcript.len().min(3 + pace * (now.tick as usize / 4));
        SharedString::from(transcript[..words].join(" "))
    });

    // What the story takes away of the host's own (`picker={undefined}`).
    let without = |key: &str| props.takes_away("src/composer/Composer/Composer.tsx", key);
    // The dictation a story gives replaces the host's own, as `{...rest}` does on the web.
    let given = props.at("dictation");
    let dictation = match &given {
        Some(given) => given.de::<Dictation>(),
        None => Dictation {
            elapsed: now.seconds.map(|n| clock(n).into()),
            levels: Some(voice(now.tick)),
            interim: heard,
            at: props.get("at"),
            kbd: Some("⌘⇧D".into()),
            inputs: Some(props.get("inputs").unwrap_or_else(inputs)),
            input: now.input.clone(),
            ..Dictation::default()
        },
    };
    let composer_props = ComposerProps {
        value: now.value.clone(),
        placeholder: "Tell the lead".into(),
        hint: (!without("hint")).then(|| "/".into()),
        busy,
        steer: props.get::<bool>("steer").unwrap_or(false),
        suggestion: props.get("suggestion"),
        dictation: (!without("dictation")).then_some(dictation),
        queued: now.queue.clone(),
        images: now.images.clone(),
        files: now.files.clone(),
        file_note: props.get("fileNote").or(now.note.clone()),
        stop: props.get("stop"),
    };

    let set = |f: fn(&mut Host, SharedString)| {
        let host = host.clone();
        Rc::new(
            move |value: SharedString, window: &mut Window, cx: &mut App| {
                host.update(cx, |host, _| f(host, value));
                window.refresh();
            },
        ) as Rc<dyn Fn(SharedString, &mut Window, &mut App)>
    };
    let story_send_now = props.handler("onSendNow");
    let send_now = {
        let host = host.clone();
        Rc::new(
            move |text: SharedString, window: &mut Window, cx: &mut App| {
                if let Some(on) = &story_send_now {
                    on.call(text.to_string());
                }
                host.update(cx, |host, _| host.value = SharedString::default());
                window.refresh();
            },
        ) as Rc<dyn Fn(SharedString, &mut Window, &mut App)>
    };
    let story_submit = props.handler("onSubmit");
    let submit = {
        let host = host.clone();
        Rc::new(
            move |text: SharedString, window: &mut Window, cx: &mut App| {
                // A story's own onSubmit takes the host's place, as `{...rest}` does.
                if let Some(on) = &story_submit {
                    on.call(text.to_string());
                    return;
                }
                host.update(cx, |host, _| {
                    if busy {
                        let attached = host.images.len() + host.files.len();
                        let id = format!("q{}-{}", host.queue.len(), text.len());
                        host.queue.push(QueuedMessage {
                            id: id.into(),
                            text: text.clone(),
                            attached: (attached > 0)
                                .then(|| format!("{attached} attachments").into()),
                            ..QueuedMessage::default()
                        });
                    }
                    host.value = SharedString::default();
                    host.images.clear();
                    host.history.borrow_mut().clear();
                    host.files.clear();
                });
                window.refresh();
            },
        ) as Rc<dyn Fn(SharedString, &mut Window, &mut App)>
    };
    let queued_send_now = {
        let (host, send) = (host.clone(), props.handler("onSendNow"));
        Rc::new(move |id: SharedString, window: &mut Window, cx: &mut App| {
            let text = host
                .read(cx)
                .queue
                .iter()
                .find(|q| q.id == id)
                .map(|q| q.text.clone());
            if let (Some(text), Some(send)) = (text, &send) {
                send.call(text.to_string());
            }
            host.update(cx, |host, _| host.queue.retain(|q| q.id != id));
            window.refresh();
        }) as Rc<dyn Fn(SharedString, &mut Window, &mut App)>
    };
    let (start_host, stop_host) = (host.clone(), host.clone());
    let said = transcript.join(" ");
    let on = ComposerHandlers {
        on_change: Some(set(|host, value| host.value = value)),
        on_submit: Some(submit),
        on_send_now: Some(send_now),
        on_stop_agent: plain(props.handler("onStopAgent")),
        on_edit_queued: Some(set(|host, id| {
            if let Some(q) = host.queue.iter().find(|q| q.id == id) {
                host.value = q.text.clone();
            }
            host.queue.retain(|q| q.id != id);
        })),
        on_send_queued_now: Some(queued_send_now),
        on_unqueue: Some(set(|host, id| host.queue.retain(|q| q.id != id))),
        on_add_files: takes_files.then(|| {
            let host = host.clone();
            // As the stories' host adds them: a picture drawn small, anything else a chip with its size; one named
            // huge… refused with a note.
            Rc::new(
                move |added: Vec<AddedFile>, _: AddedBy, window: &mut Window, cx: &mut App| {
                    host.update(cx, |host, _| {
                        let refused = added.iter().find(|file| file.name.starts_with("huge"));
                        host.note = refused.map(|file| {
                            format!("{} is larger than 50 MB, so it can’t be sent.", file.name)
                                .into()
                        });
                        for file in added.iter().filter(|file| !file.name.starts_with("huge")) {
                            host.added += 1;
                            if file.is_picture() {
                                host.images.push(ComposerImage {
                                    id: format!("added-{}", host.added).into(),
                                    name: file.name.clone(),
                                    src: shot_before(),
                                    ..ComposerImage::default()
                                });
                            } else {
                                // Of no kind and with no extension, it is a folder, as a drop gives it.
                                let folder = file.folder || !file.name.contains('.');
                                let size = if file.size < 1024 {
                                    format!("{} B", file.size)
                                } else {
                                    format!("{} KB", (file.size as f64 / 1024.).round())
                                };
                                host.files.push(ComposerFile {
                                    id: format!("file-{}", host.added).into(),
                                    name: file.name.clone(),
                                    meta: Some(if folder {
                                        "3 files · 2 KB".into()
                                    } else {
                                        size.into()
                                    }),
                                    folder,
                                    ..ComposerFile::default()
                                });
                            }
                        }
                    });
                    window.refresh();
                },
            ) as _
        }),
        on_remove_image: takes_files.then(|| take_off(&host, |host| &mut host.images, |x| &x.id)),
        on_remove_file: takes_files.then(|| take_off(&host, |host| &mut host.files, |x| &x.id)),
        on_start_dictation: match &given {
            Some(given) => plain(given.handler("onStart")),
            None => Some(Rc::new(move |window: &mut Window, cx: &mut App| {
                start_host.update(cx, |host, _| host.seconds = Some(0));
                start(&start_host, window, cx);
            })),
        },
        on_stop_dictation: match &given {
            Some(given) => plain(given.handler("onStop")),
            None => Some(Rc::new(move |window: &mut Window, cx: &mut App| {
                let said = said.clone();
                stop_host.update(cx, |host, _| {
                    host.seconds = None;
                    host.timers = None;
                    let before = host.value.trim_end().to_string();
                    host.value = if before.is_empty() {
                        said
                    } else {
                        format!("{before} {said}")
                    }
                    .into();
                });
                window.refresh();
            })),
        },
        on_open_inputs: None,
        on_choose_input: match &given {
            Some(given) => given.handler("onChooseInput").map(|on| {
                Rc::new(
                    move |id: Option<SharedString>, _: &mut Window, _: &mut App| {
                        on.call(id.map(|id| id.to_string()))
                    },
                ) as _
            }),
            None => {
                let host = host.clone();
                Some(Rc::new(
                    move |id: Option<SharedString>, window: &mut Window, cx: &mut App| {
                        host.update(cx, |host, _| host.input = id);
                        window.refresh();
                    },
                ) as _)
            }
        },
    };
    let meter = props.node("meter").unwrap_or_else(|| {
        let opus = super::model_pick::models()
            .into_iter()
            .find(|x| x.id.as_ref() == "claude-opus-5");
        ContextRing::new((id.clone(), "meter"), 122., 1000.)
            .props(ContextRingProps {
                used: 122.,
                total: 1000.,
                model: opus,
                ..ContextRingProps::default()
            })
            .into_any_element()
    });
    let history = host.read(cx).history.clone();
    let mut composer = Composer::new((id.clone(), "composer"), composer_props).handlers(on);
    if !without("picker") {
        let picker = super::model_pick::picker((id.clone(), "picker").into(), window, cx);
        composer = composer.picker(picker);
    }
    if !without("meter") {
        composer = composer.meter(meter);
    }
    if takes_files {
        composer = composer.history(history);
    }
    for above in props.nodes("above") {
        composer = composer.above(above);
    }
    for notice in line(props, "notice") {
        composer = composer.notice(notice);
    }
    if let Some(tray) = props.node("tray") {
        composer = composer.tray(tray);
    }
    // `<div style={{ maxWidth: 700, paddingTop: 60 }}>`.
    div()
        .max_w(px(700.))
        .pt(px(60.))
        .child(composer)
        .into_any_element()
}

type WithId = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
type Plain = Rc<dyn Fn(&mut Window, &mut App)>;

fn with_id(handler: Option<Handler>) -> Option<WithId> {
    handler.map(|on| {
        Rc::new(move |id: SharedString, _: &mut Window, _: &mut App| on.call(id.to_string())) as _
    })
}

fn plain(handler: Option<Handler>) -> Option<Plain> {
    handler.map(|on| Rc::new(move |_: &mut Window, _: &mut App| on.call(())) as _)
}

/// A story whose render keeps what is typed in its own state (`const [value, setValue] = useState('')`).
const KEEPS_ITS_VALUE: &str = "composer-composer--sends-on-enter";

pub fn composer(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let dictation = props.at("dictation");
    let mut composed = props.de::<ComposerProps>();
    let mut on_change = with_id(props.handler("onChange"));
    if props.story() == KEEPS_ITS_VALUE {
        let value =
            window.use_keyed_state((props.id(), "value"), cx, |_, _| SharedString::default());
        composed.value = value.read(cx).clone();
        let told = on_change.take();
        on_change = Some(Rc::new(
            move |words: SharedString, window: &mut Window, cx: &mut App| {
                value.update(cx, |value, _| *value = words.clone());
                if let Some(told) = &told {
                    told(words, window, cx);
                }
                window.refresh();
            },
        ));
    }
    let on = ComposerHandlers {
        on_change,
        on_submit: with_id(props.handler("onSubmit")),
        on_send_now: with_id(props.handler("onSendNow")),
        on_stop_agent: plain(props.handler("onStopAgent")),
        on_edit_queued: with_id(props.handler("onEditQueued")),
        on_send_queued_now: with_id(props.handler("onSendQueuedNow")),
        on_unqueue: with_id(props.handler("onUnqueue")),
        on_add_files: props.handler("onAddFiles").map(|on| {
            Rc::new(
                move |added: Vec<AddedFile>, _: AddedBy, _: &mut Window, _: &mut App| {
                    on.call(
                        added
                            .iter()
                            .map(|file| file.name.to_string())
                            .collect::<Vec<_>>(),
                    )
                },
            ) as _
        }),
        on_remove_image: with_id(props.handler("onRemoveImage")),
        on_remove_file: with_id(props.handler("onRemoveFile")),
        on_start_dictation: plain(dictation.as_ref().and_then(|d| d.handler("onStart"))),
        on_stop_dictation: plain(dictation.as_ref().and_then(|d| d.handler("onStop"))),
        on_open_inputs: None,
        on_choose_input: dictation
            .as_ref()
            .and_then(|d| d.handler("onChooseInput"))
            .map(|on| {
                Rc::new(
                    move |id: Option<SharedString>, _: &mut Window, _: &mut App| {
                        on.call(id.map(|id| id.to_string()))
                    },
                ) as _
            }),
    };
    let mut composer = Composer::new(props.id(), composed)
        .handlers(on)
        .commands(super::commands::commands_of(props, "commands"))
        .picks(
            props
                .get::<Vec<althar_kit_composer::commands::PickSource>>("picks")
                .unwrap_or_default(),
        );
    let comments = props
        .get::<Vec<ComposerComment>>("comments")
        .unwrap_or_default();
    if !comments.is_empty() {
        let (open, remove) = (
            props.handler("onOpenComment"),
            props.handler("onRemoveComment"),
        );
        let id = props.id();
        composer = composer.comments(
            comments
                .into_iter()
                .map(|comment| {
                    let key = comment.id.clone();
                    let mut chip =
                        CommentChip::new((id.clone(), format!("comment-{key}")), comment);
                    if let Some(on) = open.clone() {
                        let key = key.clone();
                        chip = chip.on_open(move |_, _| on.call(key.to_string()));
                    }
                    if let Some(on) = remove.clone() {
                        chip = chip.on_remove(move |_, _| on.call(key.to_string()));
                    }
                    chip
                })
                .collect(),
        );
    }
    if let Some(picker) = props.node("picker") {
        composer = composer.picker(picker);
    }
    if let Some(meter) = props.node("meter") {
        composer = composer.meter(meter);
    }
    for above in props.nodes("above") {
        composer = composer.above(above);
    }
    for notice in line(props, "notice") {
        composer = composer.notice(notice);
    }
    if let Some(carried) = props.node("carried") {
        composer = composer.carried(carried);
    }
    if let Some(tray) = props.node("tray") {
        composer = composer.tray(tray);
    }
    composer.into_any_element()
}

/// Where `SendWhileDictating`'s recording is.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    #[default]
    Recording,
    Writing,
    Idle,
}

/// What `SendWhileDictating` keeps.
#[derive(Default)]
struct Dictated {
    value: SharedString,
    phase: Phase,
    failed: bool,
    sent: Vec<String>,
    seconds: u32,
    tick: u32,
    images: Vec<ComposerImage>,
    timers: Option<Task<()>>,
}

/// Runs what `SendWhileDictating`'s phase does, as its effects do: while recording, a second each second and a tick of the
/// bars every 140 ms; once stopped, what was said is written down 600 ms on (or fails to be), unless it holds. Another
/// phase's stops as this one's starts. What a timer sets shows at the first frame at or after it is due ([`start`]).
fn run_dictated(
    kept: &Entity<Dictated>,
    hold: bool,
    fails: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let recording = kept.read(cx).phase == Phase::Recording;
    let weak = kept.downgrade();
    let begun = althar_kit::motion::now(cx);
    let task = window.spawn(cx, async move |cx| {
        let mut ms = 0u32;
        loop {
            ms = match recording {
                // The next of either.
                true => ((ms / 140 + 1) * 140).min((ms / 1000 + 1) * 1000),
                false if hold => return,
                false => 600,
            };
            let due =
                Duration::from_nanos((u64::from(ms) * 1_000_000).div_ceil(FRAME_NS) * FRAME_NS);
            let Ok(now) = cx.update(|_, cx| althar_kit::motion::now(cx)) else {
                return;
            };
            cx.background_executor()
                .timer(due.saturating_sub(now.saturating_duration_since(begun)))
                .await;
            let Some(kept) = weak.upgrade() else { return };
            let going = cx.update(|window, cx| {
                kept.update(cx, |kept, _| {
                    if recording {
                        kept.seconds += u32::from(ms.is_multiple_of(1000));
                        kept.tick += u32::from(ms.is_multiple_of(140));
                        return;
                    }
                    if fails {
                        kept.failed = true;
                    } else {
                        let before = kept.value.trim_end().to_string();
                        kept.value = if before.is_empty() {
                            SAID.to_string()
                        } else {
                            format!("{before} {SAID}")
                        }
                        .into();
                    }
                    kept.phase = Phase::Idle;
                });
                window.refresh();
            });
            if going.is_err() || !recording {
                return;
            }
        }
    });
    kept.update(cx, |kept, _| kept.timers = Some(task));
}

/// `SendWhileDictating`: a host whose transcriber takes a moment, to send while it writes down what was said.
fn send_while_dictating(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let hold = props.get::<bool>("hold").unwrap_or(false);
    let fails = props.get::<bool>("fails").unwrap_or(false);
    let kept = window.use_keyed_state((id.clone(), "dictated"), cx, |_, _| Dictated {
        value: props.get::<String>("typed").unwrap_or_default().into(),
        seconds: 4,
        images: vec![ComposerImage {
            id: "i1".into(),
            name: "refunds-before.png".into(),
            src: shot_before(),
            reading: false,
        }],
        ..Dictated::default()
    });
    if kept.read(cx).timers.is_none() {
        run_dictated(&kept, hold, fails, window, cx);
    }
    let now = kept.read(cx);
    let dictation = Dictation {
        elapsed: (now.phase == Phase::Recording).then(|| clock(now.seconds).into()),
        levels: Some(voice(now.tick)),
        busy: now.phase == Phase::Writing,
        failed: now.failed.then_some(FailedRecording(1)),
        kbd: Some("⌘⇧D".into()),
        ..Dictation::default()
    };
    let composer_props = ComposerProps {
        value: now.value.clone(),
        placeholder: "Tell the lead".into(),
        hint: Some("/".into()),
        dictation: Some(dictation),
        images: now.images.clone(),
        ..ComposerProps::default()
    };
    let sent = match now.sent.is_empty() {
        true => "Nothing sent".to_string(),
        false => format!("Sent: {}", now.sent.join(" | ")),
    };
    let (change, submit, start, stop) = (kept.clone(), kept.clone(), kept.clone(), kept.clone());
    let on = ComposerHandlers {
        on_change: Some(Rc::new(
            move |value: SharedString, window: &mut Window, cx: &mut App| {
                change.update(cx, |kept, _| kept.value = value);
                window.refresh();
            },
        )),
        on_submit: Some(Rc::new(
            move |text: SharedString, window: &mut Window, cx: &mut App| {
                submit.update(cx, |kept, _| {
                    let images = kept.images.len();
                    kept.sent.push(format!("{text} + {images} image"));
                    kept.value = SharedString::default();
                    kept.images.clear();
                });
                window.refresh();
            },
        )),
        on_start_dictation: Some(Rc::new(move |window: &mut Window, cx: &mut App| {
            start.update(cx, |kept, _| {
                kept.phase = Phase::Recording;
                kept.seconds = 0;
            });
            run_dictated(&start, hold, fails, window, cx);
            window.refresh();
        })),
        on_stop_dictation: Some(Rc::new(move |window: &mut Window, cx: &mut App| {
            stop.update(cx, |kept, _| kept.phase = Phase::Writing);
            run_dictated(&stop, hold, fails, window, cx);
            window.refresh();
        })),
        ..ComposerHandlers::default()
    };
    let composer = Composer::new((id.clone(), "composer"), composer_props)
        .handlers(on)
        .picker(super::model_pick::picker(
            (id.clone(), "picker").into(),
            window,
            cx,
        ));
    // `<output data-testid="sent" style={{ display: 'block', marginTop: 12, font: '12px var(--mono)' }}>`.
    let output = div()
        .id((id, "sent"))
        .role(gpui_kit::Role::Status)
        .mt(px(12.))
        .text_size(px(12.))
        // `font: 12px var(--mono)`: the shorthand's normal line height, JetBrains Mono's 1.32, which Chromium rounds
        // to the pixel.
        .line_height(px(16.))
        .font_family(althar_kit::fonts::Family::Mono.name())
        .child(sent)
        .aria(althar_kit::aria::Aria {
            live: Some(althar_kit::aria::Live::Polite),
            ..althar_kit::aria::Aria::default()
        })
        .observe();
    div()
        .max_w(px(700.))
        .pt(px(60.))
        .child(composer)
        .child(El::new().attr("data-testid", "sent").element(output))
        .into_any_element()
}

/// The screenshot the stories attach (`fixtures/thread/shots.ts`' `SHOT_BEFORE`), as the export wrote it.
fn shot_before() -> Option<SharedString> {
    let shot = crate::data::Data::new()
        .fixture("thread/shots#/SHOT_BEFORE/src")
        .ok()?;
    String::deserialize(&shot).ok().map(Into::into)
}

/// What `FirstTime` keeps: no speech model at first; how much of it has come down; the recording.
#[derive(Default)]
struct FirstTimeHost {
    value: SharedString,
    open: bool,
    got: Option<u32>,
    seconds: Option<u32>,
    busy: bool,
    timers: Option<Task<()>>,
}

/// `FirstTime`'s clock: the model comes down 60 MB each 100 ms, then it listens, a second each second; a recording
/// stopped is written down 300 ms on.
fn run_first_time(kept: &Entity<FirstTimeHost>, window: &mut Window, cx: &mut App) {
    let weak = kept.downgrade();
    let task = window.spawn(cx, async move |cx| {
        let (mut ms, mut writing_since) = (0u32, None::<u32>);
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
            ms += 20;
            let Some(kept) = weak.upgrade() else { return };
            let going = cx.update(|window, cx| {
                kept.update(cx, |host, _| {
                    if let Some(got) = host.got.filter(|got| *got < 480)
                        && ms.is_multiple_of(100)
                    {
                        let got = (got + 60).min(480);
                        host.got = Some(got);
                        // Landed while you waited at the tray: it listens.
                        if got == 480 {
                            host.open = false;
                            host.seconds = Some(0);
                        }
                    }
                    if let Some(seconds) = host.seconds.as_mut()
                        && ms.is_multiple_of(1000)
                    {
                        *seconds += 1;
                    }
                    if host.busy {
                        let since = *writing_since.get_or_insert(ms);
                        if ms - since >= 300 {
                            host.busy = false;
                            writing_since = None;
                            let before = host.value.trim_end().to_string();
                            host.value = if before.is_empty() {
                                SAID.to_string()
                            } else {
                                format!("{before} {SAID}")
                            }
                            .into();
                        }
                    }
                });
                window.refresh();
            });
            if going.is_err() {
                return;
            }
        }
    });
    kept.update(cx, |kept, _| kept.timers = Some(task));
}

/// `FirstTime`: a host standing in for the app, with no speech model at first, so the microphone opens the tray;
/// Download brings one down, it listens, and what was said lands at the cursor.
fn first_time(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    use althar_kit_composer::dictation_tray::{DictationState, DictationTray};

    let id = props.id();
    let kept = window.use_keyed_state((id.clone(), "first-time"), cx, |_, _| {
        FirstTimeHost::default()
    });
    if kept.read(cx).timers.is_none() {
        run_first_time(&kept, window, cx);
    }
    let now = kept.read(cx);
    let ready = now.got == Some(480);
    let downloading = now.got.is_some_and(|got| got < 480);
    let tray = now.open.then(|| match now.got.filter(|_| downloading) {
        Some(got) => DictationState::Downloading {
            got: format!("{got} MB"),
            size: "480 MB".into(),
            left: None,
            progress: got as f64 / 480.,
        },
        None => DictationState::Offer {
            size: "480 MB".into(),
        },
    });
    let dictation = Dictation {
        elapsed: now.seconds.map(|n| clock(n).into()),
        busy: now.busy,
        expanded: Some(now.open),
        progress: (downloading && !now.open).then(|| now.got.unwrap_or(0) as f32 / 480.),
        ..Dictation::default()
    };
    let composer_props = ComposerProps {
        value: now.value.clone(),
        placeholder: "Tell the lead".into(),
        dictation: Some(dictation),
        ..ComposerProps::default()
    };
    let (change, start, stop) = (kept.clone(), kept.clone(), kept.clone());
    let submit = props.handler("onSubmit");
    let on = ComposerHandlers {
        on_change: Some(Rc::new(
            move |value: SharedString, window: &mut Window, cx: &mut App| {
                change.update(cx, |host, _| host.value = value);
                window.refresh();
            },
        )),
        on_submit: submit.map(|on| {
            Rc::new(move |text: SharedString, _: &mut Window, _: &mut App| {
                on.call(text.to_string())
            }) as WithId
        }),
        on_start_dictation: Some(Rc::new(move |window: &mut Window, cx: &mut App| {
            start.update(cx, |host, _| match ready {
                true => host.seconds = Some(0),
                false => host.open = !host.open,
            });
            window.refresh();
        })),
        on_stop_dictation: Some(Rc::new(move |window: &mut Window, cx: &mut App| {
            stop.update(cx, |host, _| {
                host.seconds = None;
                host.busy = true;
            });
            window.refresh();
        })),
        ..ComposerHandlers::default()
    };
    let mut composer = Composer::new((id.clone(), "composer"), composer_props).handlers(on);
    if let Some(state) = tray {
        let (download, cancel, dismiss) = (kept.clone(), kept.clone(), kept.clone());
        composer = composer.tray(
            DictationTray::new((id.clone(), "tray"), state)
                .on_download(move |window, cx| {
                    download.update(cx, |host, _| host.got = Some(0));
                    window.refresh();
                })
                .on_cancel(move |window, cx| {
                    cancel.update(cx, |host, _| {
                        host.got = None;
                        host.open = false;
                    });
                    window.refresh();
                })
                .on_dismiss(move |window, cx| {
                    dismiss.update(cx, |host, _| host.open = false);
                    window.refresh();
                }),
        );
    }
    div()
        .max_w(px(700.))
        .pt(px(60.))
        .child(composer)
        .into_any_element()
}

/// A slot's nodes as the web lays them in its block: words with an inline button among them are one line of text,
/// the button a box in it (`<>GPT-6.1 Sol takes over … <button>Keep Claude Opus 5</button></>`), where
/// [`Props::node`] would set them side by side in a row.
fn line(props: &Props, key: &str) -> Vec<AnyElement> {
    let nodes = props.nodes(key);
    if nodes.len() < 2 || nodes.iter().all(|node| node.text().is_none()) {
        return (nodes.into_iter().map(IntoElement::into_any_element)).collect();
    }
    let line = nodes
        .into_iter()
        .fold(Inline::new(), |line, node| match node.text() {
            Some(words) => line.text(words),
            None => line.atom(node),
        });
    vec![line.into_any_element()]
}
