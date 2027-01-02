//! `thread/WorkLine`: all the work of a round of a task's thread, in one faint line between what its lead says: how
//! long it took, and what it did, counted. Opened, every step of it in order, on a quiet sheet in the same column;
//! closed, nothing is left under it. While the lead works, the line says what it is on. And `WorkSaid`, `WorkNote`
//! and `WorkShots`, what stands among the steps.
//!
//! The chevron turns a quarter as it opens, over `--fold`, on the web; the engine draws no turn, so here it is the
//! icon's own picture, pointing along or down. `aria-busy` on the line's button isn't a state a
//! screen reader gets from the web's, so it is set only where the line is no button.

use std::rc::Rc;

use crate::part::{Held, IntoEl, has_opened, holding, lazy};
use althar_kit::{
    aria::{Aria, AriaExt as _},
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::Turning,
    observe::{Observe as _, ObservePart as _},
    primitives::{
        Disclosure, DisclosureTrigger, Fold, Model, ModelInfo, OpenWith, Pressable, Spinner,
        SpinnerSize,
    },
};
use althar_kit_reads::{
    lightbox::ImageView,
    markdown::Markdown,
    save_picture::SavePicture,
    shell::{ImageRef, thread_shell},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    SharedString, Styled as _, Window, div,
};

static STYLES: Module = Module::new("thread/WorkLine/WorkLine.module.css");

type OnOpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// All the work of a round, in one faint line.
#[derive(IntoElement)]
pub struct WorkLine {
    id: ElementId,
    took: SharedString,
    live: bool,
    summary: Option<SharedString>,
    who: Option<ModelInfo>,
    children: Option<Vec<Held>>,
    open: Option<bool>,
    default_open: bool,
    on_open_change: Option<OnOpenChange>,
}

impl WorkLine {
    /// How long it worked, or has so far.
    pub fn new(id: impl Into<ElementId>, took: impl Into<SharedString>) -> WorkLine {
        WorkLine {
            id: id.into(),
            took: took.into(),
            live: false,
            summary: None,
            who: None,
            children: None,
            open: None,
            default_open: false,
            on_open_change: None,
        }
    }

    /// It is still at work: the line says so, and what it is on.
    pub fn live(mut self, live: bool) -> WorkLine {
        self.live = live;
        self
    }

    /// What it did, counted; while it works, what it is on, in its own last words.
    pub fn summary(mut self, summary: impl Into<SharedString>) -> WorkLine {
        self.summary = Some(summary.into());
        self
    }

    /// Who worked, for a round that said nothing: the line stands for the whole round.
    pub fn who(mut self, who: ModelInfo) -> WorkLine {
        self.who = Some(who);
        self
    }

    /// Every step of the work, in order, shown when opened. Without them, the line doesn't open.
    pub fn held(mut self, held: impl IntoIterator<Item = Held>) -> WorkLine {
        self.children.get_or_insert_default().extend(held);
        self
    }

    /// It opens, if `opens`, to steps that [`has_opened`] said needn't be made yet.
    pub fn opens(mut self, opens: bool) -> WorkLine {
        if opens {
            self.children.get_or_insert_default();
        }
        self
    }

    pub fn open(mut self, open: bool) -> WorkLine {
        self.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> WorkLine {
        self.default_open = open;
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> WorkLine {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for WorkLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// What the line says of itself, as the words say it.
pub fn said(took: &str, live: bool, by: bool) -> String {
    let t = words().kit.thread.work_line;
    match (by, live) {
        (false, true) => t.working(took),
        (false, false) => t.worked(took),
        (true, true) => t.working_by(took),
        (true, false) => t.worked_by(took),
    }
}

impl IntoEl for WorkLine {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let id = self.id.clone();
        let default_open = self.default_open;
        let kept = window.use_keyed_state((id.clone(), "work-line"), cx, move |_, _| default_open);
        let opened = self.open.unwrap_or(*kept.read(cx));
        let live = self.live;
        let said: SharedString = said(&self.took, live, self.who.is_some()).into();
        let summary = self.summary.filter(|summary| !summary.is_empty());
        let opens = self.children.is_some();
        // As the web's button is named by what it holds: who worked, then `.summary::before`'s dot among it.
        let said_by = match &self.who {
            Some(who) => format!("{} {said}", who.name),
            None => said.to_string(),
        };
        let name: SharedString = match &summary {
            Some(summary) => format!("{said_by} ·{summary}").into(),
            None => said_by.into(),
        };
        let who = self.who;
        let line = {
            let id = id.clone();
            move |row: El| {
                let mut row = row;
                if let Some(who) = who {
                    row = row.child(
                        el(&STYLES, "who")
                            .style("display", "inline-flex")
                            .styling(Model::new((id.clone(), "who"), who)),
                    );
                }
                let mut mark = el(&STYLES, "mark").tag("span");
                if live {
                    mark = mark
                        .element(Spinner::new((id.clone(), "spinner")).size(SpinnerSize::Small));
                } else if opens {
                    mark = mark.child(
                        el(&STYLES, "chevron")
                            .tag("svg")
                            .styling(Turning::on((id.clone(), "turn"), 11.).turned(opened)),
                    );
                }
                row = row
                    .child(mark)
                    .child(el(&STYLES, "took").tag("span").text(said));
                if let Some(summary) = summary {
                    // While it works, each new step it names comes in by a fade, not a flip.
                    // Keyed by what it says, as the web's (`key={summary}`): while it works a new one fades in,
                    // named as the web's capture names what fades in.
                    let said = el(&STYLES, "summary").tag("span");
                    let said = match live {
                        true => said
                            .class(&STYLES, "relabelled")
                            .id(SharedString::from(format!("summary-{summary}")))
                            .on(div().id("summary"))
                            .finish(|summary| summary.part("summary").into_any_element()),
                        false => said,
                    };
                    row = row.child(said.text(summary));
                }
                row
            }
        };
        let work = el(&STYLES, "work").attr("data-state", if opened { "open" } else { "closed" });
        let Some(children) = self.children else {
            return work.child(line(el(&STYLES, "row")).on(div().id((id, "row"))).finish(
                move |row| {
                    row.aria(Aria {
                        busy: live,
                        ..Aria::default()
                    })
                    .into_any_element()
                },
            ));
        };
        let row_id: ElementId = (id.clone(), "row").into();
        let body = holding(el(&STYLES, "body"), children);
        let (controlled, on) = (self.open, self.on_open_change);
        let yet = has_opened(&id, window, cx);
        work.element(DisclosureTrigger::new(OpenWith(Box::new(move |opening| {
            (
                lazy(move |window, cx| {
                    let forced = forced::take(Kind::new("button"));
                    let mut pressable = Pressable::new(row_id.clone(), name, forced);
                    pressable.focus = Some(opening.focus);
                    pressable.expanded = opening.expanded;
                    let (root, pointer) = pressable.build(window, cx);
                    // `aria-busy` is the element's attribute, as a play reads it; a screen reader gets no such
                    // state of the web's button.
                    let row = line(el(&STYLES, "row").tag("button"));
                    let row = match live {
                        true => row.attr("aria-busy", "true"),
                        false => row,
                    };
                    row.id(row_id)
                        .pointer(pointer)
                        .on(root)
                        // A button is as wide as what it holds, where a block would fill its line.
                        .finish(|row| div().flex().child(row.observe()).into_any_element())
                })
                .into_any_element(),
                true,
            )
        }))))
        .element(Fold::new().bleed(false).child(body))
        .on(div().id((id.clone(), "work")))
        .finish(move |host| {
            Disclosure::new(id)
                .open(opened)
                .on_open_change(move |next, window, cx| {
                    if controlled.is_none() {
                        kept.update(cx, |kept, _| *kept = next);
                    }
                    yet.update(cx, |yet, _| *yet |= next);
                    if let Some(on) = &on {
                        on(next, window, cx);
                    }
                })
                .child(host)
                .into_any_element()
        })
    }
}

/// What the lead said on the way, inside its work: smaller and quieter than what it says to the person.
#[derive(IntoElement)]
pub struct WorkSaid {
    id: ElementId,
    source: SharedString,
}

impl WorkSaid {
    pub fn new(id: impl Into<ElementId>, source: impl Into<SharedString>) -> WorkSaid {
        WorkSaid {
            id: id.into(),
            source: source.into(),
        }
    }
}

impl RenderOnce for WorkSaid {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for WorkSaid {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        el(&STYLES, "said").element(Markdown::new((self.id, "said"), self.source))
    }
}

/// A line inside the work that isn't a step: a thought, or what Althar did along the way.
#[derive(IntoElement)]
pub struct WorkNote {
    words: SharedString,
}

impl WorkNote {
    pub fn new(words: impl Into<SharedString>) -> WorkNote {
        WorkNote {
            words: words.into(),
        }
    }
}

impl RenderOnce for WorkNote {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for WorkNote {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        el(&STYLES, "note").tag("p").text(self.words)
    }
}

/// A picture the lead looked at, with what names it.
pub use crate::shots::Shot as WorkShot;

/// Pictures the lead looked at as it worked, small under the step that read them; each opens full size, with the
/// others a key away.
#[derive(IntoElement)]
pub struct WorkShots {
    id: ElementId,
    shots: Vec<WorkShot>,
}

impl WorkShots {
    pub fn new(id: impl Into<ElementId>, shots: Vec<WorkShot>) -> WorkShots {
        WorkShots {
            id: id.into(),
            shots,
        }
    }
}

impl RenderOnce for WorkShots {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for WorkShots {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.work_shots;
        let shell = thread_shell();
        let images: Vec<ImageRef> = self.shots.iter().map(|shot| shot.image.clone()).collect();
        let mut shots = el(&STYLES, "shots");
        for shot in self.shots {
            let of: ElementId = (self.id.clone(), shot.id.clone()).into();
            let picture = |shot_el: El| {
                shot_el.child(
                    ImageView::new(shot.image.clone())
                        .of(of.clone())
                        .thumb(true)
                        .el(),
                )
            };
            let held = el(&STYLES, "held").tag("span");
            let opens = shell.open_image.clone().filter(|_| {
                shot.image.status != Some(althar_kit_reads::shell::ImageStatus::Failed)
            });
            let save = SavePicture::new(
                (
                    self.id.clone(),
                    SharedString::from(format!("save-{}", shot.id)),
                ),
                shot.image.clone(),
            )
            .into_el(window, cx);
            let held = match opens {
                Some(open) => {
                    let id: ElementId = (self.id.clone(), shot.id.clone()).into();
                    let label: SharedString = t.view(&shot.image.name).into();
                    let forced = forced::take(Kind::new("button").attr("aria-label", &label));
                    let mut pressable = Pressable::new(id.clone(), label, forced);
                    let (image, images) = (shot.image.clone(), images.clone());
                    pressable.on_click = Some(Rc::new(move |_, window, cx| {
                        open(image.clone(), Some(images.clone()), window, cx)
                    }));
                    let (root, pointer) = pressable.build(window, cx);
                    held.child(picture(
                        el(&STYLES, "shot")
                            .tag("button")
                            .id(id)
                            .pointer(pointer)
                            .on(root)
                            .observed(),
                    ))
                }
                None => held.child(picture(el(&STYLES, "shot").tag("span"))),
            };
            shots = shots.child(match save {
                Some(save) => held.child(save),
                None => held,
            });
        }
        if images.is_empty() {
            shots = shots.style("display", "none");
        }
        shots
    }
}

#[cfg(test)]
mod window_tests {
    use althar_kit::foundations::vocabulary::ToolKind;
    use gpui_kit::{IntoElement as _, Role};

    use super::{WorkLine, WorkNote, WorkSaid};
    use crate::{
        flow_test::{app, names, open, opus, press, says},
        part::{Held, IntoEl as _},
        tool::Tool,
    };

    #[test]
    fn it_is_one_line_that_opens_to_every_step_what_it_said_on_the_way_among_them() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            WorkLine::new("work", "4m")
                .summary("edited 1 file")
                .held([
                    Held::part(
                        Tool::new("edit", ToolKind::Edit, "Edited", "src/a.ts"),
                        window,
                        cx,
                    ),
                    Held::part(WorkSaid::new("said", "On the way: **this**."), window, cx),
                    Held::part(WorkNote::new("A branch of its own now."), window, cx),
                ])
                .into_el(window, cx)
                .into_any_element()
        });
        let rows = names(Role::Button, cx);
        let row = rows
            .iter()
            .find(|name| name.starts_with("Worked 4m") && name.ends_with("edited 1 file"))
            .unwrap_or_else(|| panic!("the work's row, among {rows:?}"))
            .clone();
        assert!(!says("A branch of its own now.", cx));
        press(Role::Button, &row, cx);
        assert!(says("this", cx));
        assert!(says("A branch of its own now.", cx));
    }

    #[test]
    fn it_doesnt_open_with_nothing_in_it() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            WorkLine::new("work", "2s")
                .live(true)
                .into_el(window, cx)
                .into_any_element()
        });
        assert!(names(Role::Button, cx).is_empty());
        assert!(says("Working · 2s", cx));
    }

    #[test]
    fn it_names_who_worked_for_a_round_that_said_nothing() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            WorkLine::new("work", "43s")
                .who(opus())
                .summary("")
                .held([Held::part(WorkNote::new("x"), window, cx)])
                .into_el(window, cx)
                .into_any_element()
        });
        let rows = names(Role::Button, cx);
        assert!(
            rows.iter()
                .any(|name| name.contains("Claude Opus 5") && name.contains("worked 43s")),
            "{rows:?}"
        );

        let mut app = self::app();
        let cx = open(&mut app, |window, cx| {
            WorkLine::new("work", "43s")
                .who(opus())
                .live(true)
                .held([Held::part(WorkNote::new("x"), window, cx)])
                .into_el(window, cx)
                .into_any_element()
        });
        assert!(says("working · 43s", cx));
    }

    // The `WorkShots` cases of the web's `Round.test.tsx` (lines 133–162). The first stops at what the host is asked to
    // open: the lightbox that shows it ("2 of 2") is `althar-kit-reads`'.

    fn picture(id: &str, name: &str) -> crate::shots::Shot {
        crate::shots::Shot {
            id: id.to_owned().into(),
            image: althar_kit_reads::shell::ImageRef {
                name: name.to_owned().into(),
                src: Some(name.to_owned().into()),
                ..Default::default()
            },
        }
    }

    #[test]
    fn it_shows_what_the_lead_looked_at_small_each_opening_full_size_with_the_others() {
        use std::{cell::RefCell, rc::Rc};

        use althar_kit_reads::shell::{ThreadShell, ThreadShellProvider};

        type Opened = Rc<RefCell<Vec<(String, Vec<String>)>>>;

        use super::WorkShots;

        let opened: Opened = Rc::default();
        let mut app = app();
        let cx = open(&mut app, {
            let opened = opened.clone();
            move |_, _| {
                let opened = opened.clone();
                let shell = ThreadShell {
                    open_image: Some(Rc::new(move |image, set, _, _| {
                        opened.borrow_mut().push((
                            image.name.to_string(),
                            set.unwrap_or_default()
                                .iter()
                                .map(|image| image.name.to_string())
                                .collect(),
                        ));
                    })),
                    ..Default::default()
                };
                ThreadShellProvider::new(
                    shell,
                    WorkShots::new(
                        "shots",
                        vec![picture("b", "before.png"), picture("a", "after.png")],
                    ),
                )
                .into_any_element()
            }
        });
        press(Role::Button, "View after.png full size", cx);
        assert_eq!(
            *opened.borrow(),
            vec![(
                "after.png".to_owned(),
                vec!["before.png".to_owned(), "after.png".to_owned()]
            )]
        );
    }

    /// The web's `SavePicture.test.tsx`, over a picture the lead looked at: saving at once from the press, Downloaded
    /// once kept, and back to Download after; why where it wasn't kept, a press trying again; and no Download without
    /// a save, or on a picture that is lost.
    #[test]
    fn a_picture_is_saved_from_its_download_which_says_how_it_goes() {
        use std::{cell::Cell, rc::Rc, time::Duration};

        use althar_kit_reads::{
            save_picture::SAID,
            shell::{ImageStatus, PictureSaved, ThreadShell, ThreadShellProvider},
        };
        use althar_words::words;

        use super::WorkShots;
        use crate::flow_test::{after, click, frame, named};

        // A press and the frame after it, with no time gone by: the save is still under way.
        fn tap(name: &str, cx: &mut gpui_kit::VisualTestContext) {
            let at = named(Role::Button, name, cx).expect(name).bounds.center();
            click(at, cx);
            frame(cx);
        }

        let t = words().kit.thread.save_picture;
        let fails = Rc::new(Cell::new(false));
        let shell = {
            let fails = fails.clone();
            move || ThreadShell {
                save_picture: Some(Rc::new({
                    let fails = fails.clone();
                    move |_, _, cx| {
                        let fails = fails.get();
                        cx.spawn(async move |cx| {
                            cx.background_executor()
                                .timer(Duration::from_millis(100))
                                .await;
                            match fails {
                                true => PictureSaved::Failed {
                                    why: "The disk is full.".into(),
                                },
                                false => PictureSaved::Saved,
                            }
                        })
                    }
                })),
                ..Default::default()
            }
        };
        let mut app = app();
        let cx = open(&mut app, {
            let shell = shell.clone();
            move |_, _| {
                ThreadShellProvider::new(
                    shell(),
                    WorkShots::new("shots", vec![picture("a", "after.png")]),
                )
                .into_any_element()
            }
        });
        tap(t.label, cx);
        assert!(named(Role::Button, t.busy, cx).is_some());
        after(Duration::from_millis(150), cx);
        assert!(named(Role::Button, t.saved, cx).is_some());
        after(SAID, cx);
        assert!(named(Role::Button, t.label, cx).is_some());

        fails.set(true);
        tap(t.label, cx);
        after(Duration::from_millis(150), cx);
        let failed = t.failed("The disk is full.");
        assert!(named(Role::Button, &failed, cx).is_some());
        // A press tries again.
        fails.set(false);
        tap(&failed, cx);
        assert!(named(Role::Button, t.busy, cx).is_some());

        // Not on one that is lost, nor without a save.
        let mut app = self::app();
        let cx = open(&mut app, move |_, _| {
            let mut gone = picture("g", "gone.png");
            gone.image.status = Some(ImageStatus::Failed);
            ThreadShellProvider::new(shell(), WorkShots::new("shots", vec![gone]))
                .into_any_element()
        });
        assert!(named(Role::Button, t.label, cx).is_none());
        let mut app = self::app();
        let cx = open(&mut app, |_, _| {
            WorkShots::new("shots", vec![picture("a", "after.png")]).into_any_element()
        });
        assert!(named(Role::Button, t.label, cx).is_none());
    }

    #[test]
    fn it_doesnt_open_them_without_a_lightbox_or_one_not_kept_and_draws_nothing_with_none() {
        use std::rc::Rc;

        use althar_kit_reads::shell::{ImageStatus, ThreadShell, ThreadShellProvider};

        use super::WorkShots;
        use crate::flow_test::texts;

        let mut app = app();
        let cx = open(&mut app, |_, _| {
            WorkShots::new("shots", vec![picture("a", "after.png")]).into_any_element()
        });
        assert!(names(Role::Button, cx).is_empty());

        let mut app = self::app();
        let cx = open(&mut app, |_, _| {
            let mut gone = picture("g", "gone.png");
            gone.image.status = Some(ImageStatus::Failed);
            let shell = ThreadShell {
                open_image: Some(Rc::new(|_, _, _, _| {})),
                ..Default::default()
            };
            ThreadShellProvider::new(shell, WorkShots::new("shots", vec![gone])).into_any_element()
        });
        assert!(names(Role::Button, cx).is_empty());

        let mut app = self::app();
        let cx = open(&mut app, |_, _| {
            WorkShots::new("shots", Vec::new()).into_any_element()
        });
        assert!(texts(cx).is_empty());
    }
}
