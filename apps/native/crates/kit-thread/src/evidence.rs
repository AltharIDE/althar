//! `thread/Evidence`: a task's finished view: what it built, as its lead last said it, then what the lead showed of its
//! change working, at the end of its step: the pictures together, each opening full size; each command or test run a
//! row saying what it shows and how it exited, opening to what it printed; notes as they were said. Then what it
//! couldn't show, plainly, so the person knows what is still theirs to check. With none of them, nothing shows.

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::vocabulary::EvidenceKind,
    primitives::{Caret, Disclosure, DisclosureTrigger, Fold, HeadingLevel, OpenWith, Pressable},
};
use althar_kit_reads::{markdown::Markdown, shell::ImageRef};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window, div,
};
use serde::Deserialize;

use crate::{
    part::{IntoEl, lazy},
    shots::{Shot, Shots},
    terminal::{Terminal, exit_shown::ExitShown},
};

static STYLES: Module = Module::new("thread/Evidence/Evidence.module.css");

/// A piece of evidence: a picture, something printed, or a note; each with its kind and what it shows.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "form", rename_all = "camelCase")]
pub enum EvidencePiece {
    Picture {
        id: SharedString,
        kind: EvidenceKind,
        caption: SharedString,
        shot: ImageRef,
    },
    Output {
        id: SharedString,
        kind: EvidenceKind,
        caption: SharedString,
        /// What ran; none for a response or a log.
        #[serde(default)]
        command: Option<SharedString>,
        #[serde(default)]
        exit: Option<f64>,
        /// Its end, which is where a run says how it went.
        lines: Vec<String>,
        #[serde(default)]
        earlier: Option<Vec<String>>,
        /// Lines from its start that weren't kept.
        #[serde(default)]
        omitted: Option<f64>,
    },
    Note {
        id: SharedString,
        kind: EvidenceKind,
        caption: SharedString,
        #[serde(default)]
        text: Option<SharedString>,
    },
}

/// A task's finished view.
#[derive(IntoElement)]
pub struct Evidence {
    id: ElementId,
    built: Option<SharedString>,
    pieces: Vec<EvidencePiece>,
    unverified: Vec<SharedString>,
    heading_level: HeadingLevel,
}

impl Evidence {
    pub fn new(id: impl Into<ElementId>, pieces: Vec<EvidencePiece>) -> Evidence {
        Evidence {
            id: id.into(),
            built: None,
            pieces,
            unverified: Vec::new(),
            heading_level: HeadingLevel::H3,
        }
    }

    /// What the task built, as its lead last said it, in markdown: its summary, read before the proof.
    pub fn built(mut self, built: impl Into<SharedString>) -> Evidence {
        self.built = Some(built.into());
        self
    }

    /// What the lead changed but couldn't show working, each in a line.
    pub fn unverified(mut self, unverified: Vec<SharedString>) -> Evidence {
        self.unverified = unverified;
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> Evidence {
        self.heading_level = level;
        self
    }
}

impl RenderOnce for Evidence {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// Whether anything shows: what it built, a piece of proof, or a line it couldn't show.
pub fn shows(built: bool, pieces: usize, unverified: usize) -> bool {
    built || pieces > 0 || unverified > 0
}

fn tag_of(level: HeadingLevel) -> &'static str {
    match level {
        HeadingLevel::H1 => "h1",
        HeadingLevel::H2 => "h2",
        HeadingLevel::H3 => "h3",
        HeadingLevel::H4 => "h4",
        HeadingLevel::H5 => "h5",
        HeadingLevel::H6 => "h6",
    }
}

/// `.row`'s `min-height: 28px` on a content box with 5px above and below: the engine's boxes are border boxes. Its
/// `width: 100%` between its `-8px` margins is `auto`, as `tool.rs` says of the same.
const CONTENT_BOX_ROW: &str = "calc(28px + 10px)";

/// A section's label: a heading at the level the consumer's outline gives it, in `.label`'s small capitals, named as
/// it is drawn, as a browser names a heading by its text after `text-transform`.
fn label(id: impl Into<ElementId>, level: HeadingLevel, words: &'static str) -> El {
    el(&STYLES, "label")
        .tag(tag_of(level))
        .on(div()
            .id(id)
            .role(Role::Heading)
            .aria_level(level.rank())
            .aria_label(words.to_uppercase()))
        .observed()
        .text(words)
}

impl IntoEl for Evidence {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.evidence;
        let id = self.id.clone();
        if !shows(
            self.built.is_some(),
            self.pieces.len(),
            self.unverified.len(),
        ) {
            return El::new().style("display", "none");
        }
        let level = self.heading_level;
        let mut section = el(&STYLES, "evidence").tag("section");
        if let Some(built) = self.built {
            section = section
                .child(label((id.clone(), "built"), level, t.built))
                .element(
                    Markdown::new((id.clone(), "built-words"), built).heading_level(level.below()),
                );
        }
        if !self.pieces.is_empty() {
            section = section.child(label((id.clone(), "title"), level, t.title));
            let shots: Vec<Shot> = self
                .pieces
                .iter()
                .filter_map(|piece| match piece {
                    EvidencePiece::Picture {
                        id, caption, shot, ..
                    } => Some(Shot {
                        id: id.clone(),
                        image: ImageRef {
                            label: Some(caption.clone()),
                            ..shot.clone()
                        },
                    }),
                    _ => None,
                })
                .collect();
            if !shots.is_empty() {
                section =
                    section.child(Shots::new((id.clone(), "shots"), shots).into_el(window, cx));
            }
            let mut rows = el(&STYLES, "rows")
                .tag("ul")
                .on(div().id((id.clone(), "rows")).role(Role::List))
                .observed();
            let mut any = false;
            for piece in self.pieces {
                let row = match piece {
                    EvidencePiece::Picture { .. } => continue,
                    EvidencePiece::Output {
                        id: key,
                        kind,
                        caption,
                        command,
                        exit,
                        lines,
                        earlier,
                        omitted,
                    } => {
                        let item: ElementId = (id.clone(), key.clone()).into();
                        let name: SharedString = t.open(&caption).into();
                        let (button_id, kind_words) = ((item.clone(), "row"), kind_words(kind));
                        let (said, code) = (caption.clone(), exit);
                        let mut terminal = Terminal::new((item.clone(), "terminal"), lines);
                        if let Some(command) = command {
                            terminal = terminal.command(command);
                        }
                        if let Some(exit) = exit {
                            terminal = terminal.exit(exit);
                        }
                        if let Some(earlier) = earlier {
                            terminal = terminal.earlier(earlier);
                        }
                        if let Some(omitted) = omitted {
                            terminal = terminal.omitted(omitted);
                        }
                        let printed = el(&STYLES, "printed")
                            .element(ExitShown::provide(exit.is_some(), terminal));
                        let trigger = DisclosureTrigger::new(OpenWith(Box::new(move |opening| {
                            (
                                lazy(move |window, cx| {
                                    let forced =
                                        forced::take(Kind::new("button").attr("aria-label", &name));
                                    let mut pressable = Pressable::new(
                                        ElementId::from(button_id.clone()),
                                        name,
                                        forced,
                                    );
                                    pressable.focus = Some(opening.focus);
                                    pressable.expanded = opening.expanded;
                                    let (root, pointer) = pressable.build(window, cx);
                                    let mut row = el(&STYLES, "row opens")
                                        .tag("button")
                                        .style("width", "auto")
                                        .style("min-height", CONTENT_BOX_ROW)
                                        .id(ElementId::from(button_id))
                                        .pointer(pointer)
                                        .on(root)
                                        .observed()
                                        .child(el(&STYLES, "kind").tag("span").text(kind_words))
                                        .child(el(&STYLES, "caption").tag("span").text(said));
                                    if let Some(code) = code {
                                        row = row.child(
                                            el(
                                                &STYLES,
                                                if code != 0. { "exit bad" } else { "exit" },
                                            )
                                            .tag("span")
                                            .text(words().kit.thread.evidence.exit(code)),
                                        );
                                    }
                                    row.element(Caret::new())
                                })
                                .into_any_element(),
                                true,
                            )
                        })));
                        let disclosure = El::new()
                            .element(trigger)
                            .element(Fold::new().bleed(false).child(printed))
                            .on(div().id((item.clone(), "disclosure")))
                            .finish(move |host| -> AnyElement {
                                Disclosure::new(item).child(host).into_any_element()
                            });
                        (key, disclosure)
                    }
                    EvidencePiece::Note {
                        id: key,
                        kind,
                        caption,
                        text,
                    } => {
                        let mut said = el(&STYLES, "caption").tag("span").text(caption);
                        if let Some(text) = text {
                            said = said.child(el(&STYLES, "said").tag("span").text(text));
                        }
                        (
                            key,
                            el(&STYLES, "row")
                                .style("width", "auto")
                                .style("min-height", CONTENT_BOX_ROW)
                                .child(el(&STYLES, "kind").tag("span").text(kind_words(kind)))
                                .child(said),
                        )
                    }
                };
                any = true;
                rows = rows.child(
                    El::new()
                        .tag("li")
                        .on(div()
                            .id((id.clone(), SharedString::from(format!("row-{}", row.0))))
                            .role(Role::ListItem))
                        .observed()
                        .child(row.1),
                );
            }
            if any {
                section = section.child(rows);
            }
        }
        if !self.unverified.is_empty() {
            section = section.child(label((id.clone(), "unverified"), level, t.unverified));
            let mut list = el(&STYLES, "unverified")
                .tag("ul")
                .on(div().id((id.clone(), "lines")).role(Role::List))
                .observed();
            for (at, line) in self.unverified.into_iter().enumerate() {
                list = list.child(
                    El::new()
                        .tag("li")
                        .on(div()
                            .id((id.clone(), SharedString::from(format!("line-{at}"))))
                            .role(Role::ListItem))
                        .observed()
                        .text(line),
                );
            }
            section = section.child(list);
        }
        section
    }
}

/// What names a kind of evidence, in the margin of its row.
pub fn kind_words(kind: EvidenceKind) -> &'static str {
    let kinds = words().kit.thread.evidence.kinds;
    match kind {
        EvidenceKind::Screenshot => kinds.screenshot,
        EvidenceKind::Recording => kinds.recording,
        EvidenceKind::Command => kinds.command,
        EvidenceKind::TestRun => kinds.test_run,
        EvidenceKind::Response => kinds.response,
        EvidenceKind::Log => kinds.log,
        EvidenceKind::Note => kinds.note,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_shows_with_nothing_to_show() {
        assert!(!shows(false, 0, 0));
        assert!(shows(true, 0, 0));
        assert!(shows(false, 1, 0));
        assert!(shows(false, 0, 1));
    }

    #[test]
    fn a_kind_is_named_in_the_margin() {
        assert_eq!(kind_words(EvidenceKind::TestRun), "Test run");
    }
}

#[cfg(test)]
mod window_tests {
    //! The cases of the web's `Evidence.test.tsx`, all six. The first stops at what the host is asked to open (the set
    //! and the picture, by the captions): the lightbox that shows it ("2 of 2", Escape) is `althar-kit-reads`' and
    //! tested there.

    use std::{cell::RefCell, rc::Rc};

    use althar_kit::foundations::vocabulary::EvidenceKind;
    use althar_kit_reads::shell::{ImageRef, ImageStatus, ThreadShell, ThreadShellProvider};
    use gpui_kit::{IntoElement as _, Role};

    use super::{Evidence, EvidencePiece};
    use crate::flow_test::{app, named, names, open, press, says, texts};

    type Opened = Rc<RefCell<Vec<(String, Vec<String>)>>>;

    fn shot(id: &str, caption: &str, name: &str) -> EvidencePiece {
        EvidencePiece::Picture {
            id: id.to_owned().into(),
            kind: EvidenceKind::Screenshot,
            caption: caption.to_owned().into(),
            shot: ImageRef {
                name: name.to_owned().into(),
                src: Some(format!("{name}.png").into()),
                ..Default::default()
            },
        }
    }

    fn run() -> EvidencePiece {
        EvidencePiece::Output {
            id: "run".into(),
            kind: EvidenceKind::TestRun,
            caption: "The tests".into(),
            command: Some("bun run test".into()),
            exit: Some(1.),
            lines: vec!["1 failed".into()],
            earlier: None,
            omitted: None,
        }
    }

    #[test]
    fn it_opens_its_screenshots_in_the_lightbox_as_one_set_by_their_captions() {
        let opened: Opened = Rc::default();
        let mut app = app();
        let cx = open(&mut app, {
            let opened = opened.clone();
            move |_, _| {
                let opened = opened.clone();
                let shell = ThreadShell {
                    open_image: Some(Rc::new(move |image, set, _, _| {
                        opened.borrow_mut().push((
                            image
                                .label
                                .map(|label| label.to_string())
                                .unwrap_or_default(),
                            set.unwrap_or_default()
                                .iter()
                                .map(|image| {
                                    image
                                        .label
                                        .clone()
                                        .map(|label| label.to_string())
                                        .unwrap_or_default()
                                })
                                .collect(),
                        ));
                    })),
                    ..Default::default()
                };
                ThreadShellProvider::new(
                    shell,
                    Evidence::new(
                        "evidence",
                        vec![
                            shot("before", "Before", "before"),
                            shot("after", "After the fix", "after"),
                            run(),
                        ],
                    ),
                )
                .into_any_element()
            }
        });
        press(Role::Button, "View After the fix full size", cx);
        assert_eq!(
            *opened.borrow(),
            vec![(
                "After the fix".to_owned(),
                vec!["Before".to_owned(), "After the fix".to_owned()]
            )]
        );
    }

    #[test]
    fn it_folds_what_a_run_printed_under_its_row_which_says_how_it_exited() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Evidence::new("evidence", vec![run()]).into_any_element()
        });
        let row = named(Role::Button, "What it printed: The tests", cx).expect("the row");
        assert_eq!(row.node.is_expanded(), Some(false));
        assert!(says("Test run", cx) && says("The tests", cx) && says("exit 1", cx));
        assert!(!says("1 failed", cx));
        press(Role::Button, "What it printed: The tests", cx);
        let row = named(Role::Button, "What it printed: The tests", cx).expect("the row");
        assert_eq!(row.node.is_expanded(), Some(true));
        assert!(says("bun run test", cx));
        assert!(says("1 failed", cx));
        // The row says the exit; the output doesn't say it again.
        let said = texts(cx)
            .iter()
            .filter(|line| line.contains("exit 1"))
            .count();
        assert_eq!(said, 1);
    }

    #[test]
    fn it_lists_what_couldnt_be_shown_alone_where_nothing_was() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Evidence::new("evidence", Vec::new())
                .unverified(vec!["Not tried with a real microphone".into()])
                .into_any_element()
        });
        assert_eq!(names(Role::Heading, cx), vec!["UNVERIFIED".to_owned()]);
        assert_eq!(names(Role::ListItem, cx).len(), 1);
        assert!(says("Not tried with a real microphone", cx));
    }

    #[test]
    fn it_shows_a_note_as_said_a_picture_not_kept_as_still_and_nothing_with_nothing_to_show() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let mut gone = shot("gone", "Gone", "gone");
            if let EvidencePiece::Picture { shot, .. } = &mut gone {
                shot.status = Some(ImageStatus::Failed);
            }
            let shell = ThreadShell {
                open_image: Some(Rc::new(|_, _, _, _| {})),
                ..Default::default()
            };
            ThreadShellProvider::new(
                shell,
                Evidence::new(
                    "evidence",
                    vec![
                        EvidencePiece::Note {
                            id: "note".into(),
                            kind: EvidenceKind::Note,
                            caption: "A typo: nothing to show".into(),
                            text: None,
                        },
                        gone,
                    ],
                ),
            )
            .into_any_element()
        });
        assert!(says("A typo: nothing to show", cx));
        assert!(names(Role::Button, cx).is_empty());

        let mut app = crate::flow_test::app();
        let cx = open(&mut app, |_, _| {
            Evidence::new("evidence", Vec::new()).into_any_element()
        });
        assert!(names(Role::Heading, cx).is_empty());
        assert!(texts(cx).is_empty());
    }

    #[test]
    fn what_the_task_built_leads_the_finished_view_above_the_proof_and_what_is_unverified() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Evidence::new("evidence", vec![run()])
                .built("A retry button.\n\n- Try it offline.")
                .unverified(vec!["Not in Safari".into()])
                .into_any_element()
        });
        assert_eq!(
            names(Role::Heading, cx),
            vec!["WHAT IT BUILT", "EVIDENCE", "UNVERIFIED"]
        );
        assert!(says("Try it offline.", cx));
    }

    #[test]
    fn what_the_task_built_shows_alone_where_nothing_was_shown() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Evidence::new("evidence", Vec::new())
                .built("A prototype at localhost:5173.")
                .into_any_element()
        });
        assert_eq!(names(Role::Heading, cx), vec!["WHAT IT BUILT"]);
    }
}
