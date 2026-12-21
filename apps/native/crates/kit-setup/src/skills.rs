//! `setup/Skills`: adding a skill from GitHub: a repository looked in for its skill folders (`SkillInstall`), then the
//! one chosen read before it is added (`SkillReview`). A card shows where it is from, the commit it is pinned to, its
//! licence, what Althar noticed in it, every file and what changes from the version added before, and only Install
//! puts it in. Nothing in a skill is run by Althar; an agent may run its scripts, under the task's rules.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    primitives::{
        Button, ButtonSize, ButtonVariant, Field, Form, Heading, HeadingLevel, Problem, Provide,
    },
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/Skills/Skills.module.css");

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Given = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

/// The skill folders found in the repository asked for, once it has been looked in.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillsFound {
    pub repo: SharedString,
    pub sha: SharedString,
    pub paths: Vec<SharedString>,
}

/// A repository to look in for skills, then the folder to review.
#[derive(IntoElement)]
pub struct SkillInstall {
    id: ElementId,
    found: Option<SkillsFound>,
    busy: bool,
    error: Option<SharedString>,
    on_find: Option<Given>,
    on_review: Option<Given>,
    style: StyleRefinement,
}

impl SkillInstall {
    pub fn new(id: impl Into<ElementId>) -> SkillInstall {
        SkillInstall {
            id: id.into(),
            found: None,
            busy: false,
            error: None,
            on_find: None,
            on_review: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn found(mut self, found: Option<SkillsFound>) -> SkillInstall {
        self.found = found;
        self
    }

    pub fn busy(mut self, busy: bool) -> SkillInstall {
        self.busy = busy;
        self
    }

    /// Why it couldn't be looked in or fetched, in the person's words.
    pub fn error(mut self, error: Option<SharedString>) -> SkillInstall {
        self.error = error;
        self
    }

    pub fn on_find(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> SkillInstall {
        self.on_find = Some(Rc::new(on));
        self
    }

    pub fn on_review(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> SkillInstall {
        self.on_review = Some(Rc::new(on));
        self
    }
}

impl Styled for SkillInstall {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SkillInstall {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.skill_install;
        let id = self.id;
        let source =
            window.use_keyed_state((id.clone(), "source"), cx, |_, _| SharedString::default());
        let typed = source.read(cx).clone();
        let empty = typed.trim().is_empty();
        let submit: Then = {
            let (source, on_find) = (source.clone(), self.on_find.clone());
            Rc::new(move |window, cx| {
                let source = source.read(cx).trim().to_owned();
                if !source.is_empty()
                    && let Some(on_find) = &on_find
                {
                    on_find(source.into(), window, cx);
                }
            })
        };
        let field = Field::new((id.clone(), "source"))
            .aria_label(t.label)
            .placeholder(t.placeholder)
            .on_change({
                let source = source.clone();
                move |value, _, cx| {
                    source.update(cx, |source, cx| {
                        *source = value.clone();
                        cx.notify();
                    })
                }
            });
        let find = Button::new(
            (id.clone(), "find"),
            if self.busy { t.finding } else { t.find },
        )
        .submit(true)
        .disabled(self.busy || empty);
        let ask = Provide::new(
            Rc::new(Form::new(submit)),
            el(&STYLES, "ask")
                .tag("form")
                .child(El::new().styling(field))
                .element(find),
        );
        let busy = self.busy;
        let on_review = self.on_review.clone();
        el(&STYLES, "install")
            .id(id.clone())
            .refine(&self.style)
            .element(ask)
            .when_some(self.error.clone(), |install, error| {
                install.element(Problem::new((id.clone(), "error"), error.to_string()))
            })
            .when_some(self.found, |install, found| {
                let sha: String = found.sha.chars().take(8).collect();
                let mut paths = el(&STYLES, "paths")
                    .tag("ul")
                    .on(div().id((id.clone(), "paths")).role(Role::List))
                    .observed();
                for path in found.paths.iter() {
                    let shown: SharedString = if path.is_empty() {
                        "/".into()
                    } else {
                        path.clone()
                    };
                    let review = {
                        let (path, on_review) = (path.clone(), on_review.clone());
                        let mut button = Button::new(
                            (id.clone(), SharedString::from(format!("review-{path}"))),
                            t.review,
                        )
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Quiet)
                        .disabled(busy);
                        if let Some(on_review) = on_review {
                            button = button
                                .on_click(move |_, window, cx| on_review(path.clone(), window, cx));
                        }
                        button
                    };
                    paths = paths.child(
                        El::new()
                            .tag("li")
                            .on(div()
                                .id((id.clone(), SharedString::from(format!("path-{path}"))))
                                .role(Role::ListItem))
                            .observed()
                            .child(El::new().tag("code").text(shown))
                            .element(review),
                    );
                }
                install.child(
                    el(&STYLES, "found")
                        .child(
                            el(&STYLES, "label")
                                .tag("span")
                                .text(format!("{} · {} @ ", t.choose, found.repo))
                                .child(El::new().tag("code").text(sha)),
                        )
                        .when(found.paths.is_empty(), |found| {
                            found.child(el(&STYLES, "quiet").tag("p").text(t.none))
                        })
                        .child(paths),
                )
            })
    }
}

/// One file of a skill.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SkillFile {
    pub path: SharedString,
    pub bytes: f64,
    pub executable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FindingLevel {
    Reject,
    Flag,
}

/// What Althar noticed in a skill.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SkillFinding {
    pub level: FindingLevel,
    pub message: SharedString,
    pub path: Option<SharedString>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    Added,
    Removed,
    Changed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineKind {
    Same,
    Added,
    Removed,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DiffLine {
    pub kind: LineKind,
    pub text: SharedString,
}

/// What changes in one file from the version added before.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SkillChange {
    pub path: SharedString,
    pub change: ChangeKind,
    pub lines: Vec<DiffLine>,
}

/// One version of a skill from GitHub, as it would be installed.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillReviewModel {
    pub id: SharedString,
    pub repo: SharedString,
    #[serde(rename = "ref")]
    pub reference: SharedString,
    pub sha: SharedString,
    pub subpath: SharedString,
    pub license: Option<SharedString>,
    pub description: Option<SharedString>,
    pub instructions: SharedString,
    pub files: Vec<SkillFile>,
    pub findings: Vec<SkillFinding>,
    pub installable: bool,
    /// Where the version installed under the same name is from, where it isn't this repository.
    pub replaces: Option<SharedString>,
    /// An update of the one installed, rather than a first install.
    pub update: bool,
    pub changes: Vec<SkillChange>,
}

type Install = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// One version of a skill from GitHub, as it would be installed: read it, then install it or not.
#[derive(IntoElement)]
pub struct SkillReview {
    id: ElementId,
    card: SkillReviewModel,
    busy: bool,
    on_install: Option<Install>,
    on_cancel: Option<Then>,
    style: StyleRefinement,
}

impl SkillReview {
    pub fn new(id: impl Into<ElementId>, card: SkillReviewModel) -> SkillReview {
        SkillReview {
            id: id.into(),
            card,
            busy: false,
            on_install: None,
            on_cancel: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn busy(mut self, busy: bool) -> SkillReview {
        self.busy = busy;
        self
    }

    pub fn on_install(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> SkillReview {
        self.on_install = Some(Rc::new(on));
        self
    }

    pub fn on_cancel(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SkillReview {
        self.on_cancel = Some(Rc::new(on));
        self
    }
}

impl Styled for SkillReview {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// `<ul>` of findings, under its title, in a tone.
fn findings(
    id: &ElementId,
    title: &'static str,
    findings: Vec<&SkillFinding>,
    tone: &'static str,
) -> El {
    let mut list = El::new()
        .tag("ul")
        .on(div().id((id.clone(), tone)).role(Role::List))
        .observed();
    for (at, finding) in findings.into_iter().enumerate() {
        list = list.child(
            El::new()
                .tag("li")
                .on(div()
                    .id((id.clone(), SharedString::from(format!("{tone}-{at}"))))
                    .role(Role::ListItem))
                .observed()
                .text(finding.message.clone())
                .when_some(finding.path.clone(), |item, path| {
                    item.text(" ").child(El::new().tag("code").text(path))
                }),
        );
    }
    el(&STYLES, "part findings")
        .class(&STYLES, tone)
        .child(el(&STYLES, "label").tag("span").text(title))
        .child(list)
}

impl RenderOnce for SkillReview {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.skill_review;
        let id = self.id;
        let card = self.card;
        let refused: Vec<&SkillFinding> = card
            .findings
            .iter()
            .filter(|finding| finding.level == FindingLevel::Reject)
            .collect();
        let flagged: Vec<&SkillFinding> = card
            .findings
            .iter()
            .filter(|finding| finding.level == FindingLevel::Flag)
            .collect();
        // Every file is shown before it is installed: a first install's SKILL.md as the instructions, the rest in
        // full; an update or a replacement as what changes from the version installed.
        let comparing = card.update || card.replaces.is_some();
        let shown: Vec<&SkillChange> = card
            .changes
            .iter()
            .filter(|change| comparing || change.path != "SKILL.md")
            .collect();
        let sha: String = card.sha.chars().take(12).collect();

        let head = el(&STYLES, "head")
            .tag("header")
            .child(el(&STYLES, "title").tag("h3").styling(Heading::new(
                (id.clone(), "title"),
                HeadingLevel::H3,
                card.id.clone(),
            )))
            .when_some(card.description.clone(), |head, description| {
                // A bare `<p>`'s margin, which `.description` doesn't take away.
                head.child(
                    el(&STYLES, "description")
                        .tag("p")
                        .style("margin", "1em 0")
                        .text(description),
                )
            })
            .child(
                el(&STYLES, "facts")
                    .tag("dl")
                    .child(El::new().tag("dt").text(t.from))
                    .child(
                        El::new()
                            .tag("dd")
                            .text(format!("{}/{} @ ", card.repo, card.subpath))
                            .child(El::new().tag("code").text(sha))
                            .text(format!(" ({})", card.reference)),
                    )
                    .child(El::new().tag("dt").text(t.license))
                    .child(
                        El::new()
                            .tag("dd")
                            .text(card.license.clone().unwrap_or_else(|| t.no_license.into())),
                    ),
            );

        let mut files = el(&STYLES, "files")
            .tag("ul")
            .on(div().id((id.clone(), "files")).role(Role::List))
            .observed();
        for (at, file) in card.files.iter().enumerate() {
            let mut size = t.size(file.bytes);
            if file.executable {
                size = format!("{size} · {}", t.script);
            }
            files = files.child(
                El::new()
                    .tag("li")
                    .on(div()
                        .id((id.clone(), SharedString::from(format!("file-{at}"))))
                        .role(Role::ListItem))
                    .observed()
                    .child(El::new().tag("code").text(file.path.clone()))
                    .child(el(&STYLES, "quiet").tag("span").text(size)),
            );
        }

        let mut card_el = el(&STYLES, "card")
            .tag("section")
            .on(div()
                .id(id.clone())
                .role(Role::Region)
                .aria_label(card.id.clone()))
            .observed()
            .refine(&self.style)
            .child(head)
            .when(!refused.is_empty(), |card| {
                card.child(findings(&id, t.refused, refused.clone(), "refused"))
            })
            .when(!flagged.is_empty(), |card| {
                card.child(findings(&id, t.noted, flagged.clone(), "noted"))
            })
            .child(
                el(&STYLES, "part")
                    .child(el(&STYLES, "label").tag("span").text(t.files))
                    .child(files),
            );
        if !card.update {
            card_el = card_el.child(
                el(&STYLES, "part")
                    .child(el(&STYLES, "label").tag("span").text(t.instructions))
                    .child(
                        el(&STYLES, "instructions")
                            .tag("pre")
                            .text(card.instructions.clone()),
                    ),
            );
        }
        if !shown.is_empty() {
            let mut part =
                el(&STYLES, "part").child(el(&STYLES, "label").tag("span").text(if comparing {
                    t.changes
                } else {
                    t.rest
                }));
            for change in shown {
                let said = match change.change {
                    ChangeKind::Added => t.change.added,
                    ChangeKind::Changed => t.change.changed,
                    ChangeKind::Removed => t.change.removed,
                };
                let mut one = el(&STYLES, "change").child(
                    el(&STYLES, "changePath")
                        .tag("span")
                        .child(El::new().tag("code").text(change.path.clone()))
                        .text(" ")
                        .child(el(&STYLES, "quiet").tag("span").text(said)),
                );
                if change.lines.is_empty() {
                    if change.change != ChangeKind::Removed {
                        one = one.child(el(&STYLES, "quiet").tag("span").text(t.unshown));
                    }
                } else {
                    let mut diff = el(&STYLES, "diff").tag("pre");
                    for line in &change.lines {
                        let (class, mark) = match line.kind {
                            LineKind::Added => ("line plus", "+ "),
                            LineKind::Removed => ("line minus", "− "),
                            LineKind::Same => ("line", "  "),
                        };
                        diff = diff.child(
                            el(&STYLES, class)
                                .tag("span")
                                .text(format!("{mark}{}\n", line.text)),
                        );
                    }
                    one = one.child(diff);
                }
                part = part.child(one);
            }
            card_el = card_el.child(part);
        }

        let cancel = {
            let on_cancel = self.on_cancel.clone();
            let mut button = Button::new((id.clone(), "cancel"), t.cancel)
                .variant(ButtonVariant::Quiet)
                .disabled(self.busy);
            if let Some(on_cancel) = on_cancel {
                button = button.on_click(move |_, window, cx| on_cancel(window, cx));
            }
            button
        };
        let replaces = card.replaces.is_some();
        let install = card.installable.then(|| {
            let label = match (&card.replaces, card.update) {
                (Some(from), _) => t.replace(from),
                (None, true) => t.update.to_owned(),
                (None, false) => t.install.to_owned(),
            };
            let mut button = Button::new((id.clone(), "install"), label)
                .variant(ButtonVariant::Signal)
                .disabled(self.busy);
            if let Some(on_install) = self.on_install.clone() {
                button = button.on_click(move |_, window, cx| on_install(replaces, window, cx));
            }
            button
        });
        card_el.child(
            el(&STYLES, "actions")
                .tag("footer")
                .element(cancel)
                .when_some(install, |actions, install| actions.element(install)),
        )
    }
}
