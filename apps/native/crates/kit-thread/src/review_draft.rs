//! `thread/ReviewDraft`: a review the task's lead drafted of someone else's pull request, as a card in its thread,
//! framed as an issue draft is: paper, a hairline, a foot of buttons. Nothing reaches the code host until you post it.
//! The verdict is yours: the lead's is only a suggestion, and on a pull request from outside the team Approve is never
//! chosen for you. Each comment is kept or dropped, and Edit rewords the summary and the comments. One an automation's
//! run drafted can also post this one and let that automation's next ones post themselves, the one way to say so. If
//! posting fails the card says why and can post again; perhaps posted, it says to look first. Posted, it folds to a
//! line with the review's link; discarded, to a quiet line.

use std::{cell::Cell, collections::HashMap, rc::Rc, sync::Arc};

use althar_kit::half_written::{half_written, keep_half_written};
use althar_kit::{
    control::focus_handle,
    css::{El, Module, State, el},
    dom::{rhythm::Rhythm, safe_href::safe_href},
    foundations::{
        Brand, BrandMark, Icon, IconName,
        vocabulary::{Outside, ReviewDraftState, ReviewVerdict},
    },
    primitives::{
        Button, ButtonVariant, Field, FieldError, Heading, HeadingLevel, LinkButton, Problem,
        Segmented, SegmentedOption, Switch, VisuallyHidden, after_frame, focus_first,
    },
};
use althar_words::{Part, types::ReviewDraftText, words};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement, KeyDownEvent,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, div,
};
use serde::{Deserialize, Serialize};

static STYLES: Module = Module::new("thread/ReviewDraft/ReviewDraft.module.css");
/// Problem's module, whose root's class the card's `said` goes beside.
static PROBLEM: Module = Module::new("primitives/Problem/Problem.module.css");

/// A comment on a line of the pull request as it now reads.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewDraftComment {
    pub id: SharedString,
    pub path: SharedString,
    pub line: u32,
    /// Markdown, as text.
    pub body: SharedString,
    pub kept: bool,
}

/// One comment's words, as the edit form leaves them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReviewDraftEdited {
    pub id: SharedString,
    pub body: SharedString,
}

/// What the person changed in the edit form: the summary, and each comment's words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReviewDraftEdit {
    pub summary: SharedString,
    pub comments: Vec<ReviewDraftEdited>,
}

/// The review, once posted: its link.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PostedReview {
    pub href: SharedString,
}

/// What a story's JSON gives a review draft.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewDraftProps {
    /// The code host's mark and name: GitHub's, 'GitHub'.
    pub mark: Brand,
    pub source: SharedString,
    /// The pull request's repository, and its number as the host writes it: kestrel/api, #1212.
    pub repository: SharedString,
    pub number: SharedString,
    pub title: SharedString,
    pub author: SharedString,
    /// Why it counts as from outside the team, where it does: then Approve is never chosen for you.
    #[serde(default)]
    pub outside: Option<Outside>,
    /// The agent that drafted it.
    #[serde(default)]
    pub drafter: Option<SharedString>,
    /// Who it posts as on the host.
    #[serde(default)]
    pub r#as: Option<SharedString>,
    /// Markdown, as text.
    pub summary: SharedString,
    #[serde(default)]
    pub comments: Vec<ReviewDraftComment>,
    /// The lead's verdict.
    pub suggested: ReviewVerdict,
    /// The verdict it posts with; `None` while none is chosen.
    #[serde(default)]
    pub verdict: Option<ReviewVerdict>,
    pub state: ReviewDraftState,
    /// Why it wasn't posted, while it stands failed; or why it may have been, while uncertain.
    #[serde(default)]
    pub error: Option<SharedString>,
    /// The review, once posted: its link.
    #[serde(default)]
    pub review: Option<PostedReview>,
    /// A save is under way: the form's save button shows it.
    #[serde(default)]
    pub saving: bool,
    /// The change that was being saved didn't go through: the form stays, on what the person wrote.
    #[serde(default)]
    pub refused: bool,
    /// What is half written in it is kept under this name while it isn't drawn, its own among every card's.
    #[serde(default)]
    pub memory: Option<SharedString>,
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnVerdict = Rc<dyn Fn(ReviewVerdict, &mut Window, &mut App)>;
type OnKeep = Rc<dyn Fn(&SharedString, bool, &mut Window, &mut App)>;
type OnChange = Rc<dyn Fn(&ReviewDraftEdit, &mut Window, &mut App)>;

/// The lead's draft of a review, until it is posted or thrown away, and the line it folds to after.
#[derive(IntoElement)]
pub struct ReviewDraft {
    id: ElementId,
    props: ReviewDraftProps,
    summary_view: Option<AnyElement>,
    body_views: HashMap<SharedString, AnyElement>,
    on_verdict: Option<OnVerdict>,
    on_keep: Option<OnKeep>,
    on_change: Option<OnChange>,
    on_post: Option<Then>,
    on_post_from_now: Option<Then>,
    on_discard: Option<Then>,
    on_reach: Option<Then>,
    heading_level: HeadingLevel,
    text: ReviewDraftText,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl ReviewDraft {
    pub fn new(id: impl Into<ElementId>, props: ReviewDraftProps) -> ReviewDraft {
        ReviewDraft {
            id: id.into(),
            props,
            summary_view: None,
            body_views: HashMap::new(),
            on_verdict: None,
            on_keep: None,
            on_change: None,
            on_post: None,
            on_post_from_now: None,
            on_discard: None,
            on_reach: None,
            heading_level: HeadingLevel::H3,
            text: words().kit.thread.review_draft,
            style: StyleRefinement::default(),
        }
    }

    /// The summary drawn, where the consumer draws Markdown; the plain text otherwise.
    pub fn summary_view(mut self, view: impl IntoElement) -> ReviewDraft {
        self.summary_view = Some(view.into_any_element());
        self
    }

    /// The body of the comment `id` drawn, where the consumer draws Markdown; the plain text otherwise.
    pub fn body_view(mut self, id: impl Into<SharedString>, view: impl IntoElement) -> ReviewDraft {
        self.body_views.insert(id.into(), view.into_any_element());
        self
    }

    /// Choose the verdict it posts with. Without it, the verdict is said, not chosen.
    pub fn on_verdict(
        mut self,
        on: impl Fn(ReviewVerdict, &mut Window, &mut App) + 'static,
    ) -> ReviewDraft {
        self.on_verdict = Some(Rc::new(on));
        self
    }

    /// Keep a comment, or drop it.
    pub fn on_keep(
        mut self,
        on: impl Fn(&SharedString, bool, &mut Window, &mut App) + 'static,
    ) -> ReviewDraft {
        self.on_keep = Some(Rc::new(on));
        self
    }

    /// Save what the person changed in the edit form.
    pub fn on_change(
        mut self,
        on: impl Fn(&ReviewDraftEdit, &mut Window, &mut App) + 'static,
    ) -> ReviewDraft {
        self.on_change = Some(Rc::new(on));
        self
    }

    /// Post it, or post it again after it failed or may have.
    pub fn on_post(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ReviewDraft {
        self.on_post = Some(Rc::new(on));
        self
    }

    /// An automation drafted it: post it, and let the automation's next reviews post themselves. Only before it is
    /// first posted.
    pub fn on_post_from_now(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ReviewDraft {
        self.on_post_from_now = Some(Rc::new(on));
        self
    }

    pub fn on_discard(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ReviewDraft {
        self.on_discard = Some(Rc::new(on));
        self
    }

    /// Shows what the lead could reach, for a card from outside.
    pub fn on_reach(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ReviewDraft {
        self.on_reach = Some(Rc::new(on));
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> ReviewDraft {
        self.heading_level = level;
        self
    }
}

impl Styled for ReviewDraft {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

fn named(id: &ElementId, what: impl Into<SharedString>) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), what.into())
}

/// Where a comment is: its path and line.
fn where_of(comment: &ReviewDraftComment) -> String {
    format!("{}:{}", comment.path, comment.line)
}

fn verdict_word(t: &ReviewDraftText, verdict: ReviewVerdict) -> &'static str {
    match verdict {
        ReviewVerdict::Comment => t.verdicts.comment,
        ReviewVerdict::Approve => t.verdicts.approve,
        ReviewVerdict::Changes => t.verdicts.changes,
    }
}

/// The verdicts, in the order they are offered.
const VERDICTS: [ReviewVerdict; 3] = [
    ReviewVerdict::Comment,
    ReviewVerdict::Approve,
    ReviewVerdict::Changes,
];

/// Whether it stands as its line: posted or discarded.
fn folds(state: ReviewDraftState) -> bool {
    match state {
        ReviewDraftState::Posted | ReviewDraftState::Discarded => true,
        ReviewDraftState::Pending
        | ReviewDraftState::Posting
        | ReviewDraftState::Failed
        | ReviewDraftState::Uncertain => false,
    }
}

/// What the edit form finds empty as it is saved.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Missing {
    Summary,
    Comment(SharedString),
}

/// The draft as the edit form holds it.
#[derive(Clone, Default)]
struct Form {
    summary: SharedString,
    /// Each comment's words, by its id, in the comments' order.
    bodies: Vec<(SharedString, SharedString)>,
    missing: Option<Missing>,
    /// Focus asked into the summary, and into each comment's field.
    summary_focus: Rc<Cell<bool>>,
    body_focus: Vec<Rc<Cell<bool>>>,
}

impl Form {
    /// The form as Edit opens it, with focus asked into the summary.
    fn of(summary: &SharedString, comments: &[ReviewDraftComment]) -> Form {
        Form {
            summary: summary.clone(),
            bodies: comments
                .iter()
                .map(|comment| (comment.id.clone(), comment.body.clone()))
                .collect(),
            missing: None,
            summary_focus: Rc::new(Cell::new(true)),
            body_focus: comments.iter().map(|_| Rc::default()).collect(),
        }
    }

    /// The form on the draft's comments as they are now, which its lead may have changed under it: what is written stays
    /// with its own comment, one that went goes, and one that came starts from its words.
    fn follow(&mut self, comments: &[ReviewDraftComment]) {
        let same = self.bodies.len() == comments.len()
            && (self.bodies.iter().zip(comments)).all(|((id, _), comment)| *id == comment.id);
        if same {
            return;
        }
        let (bodies, focus) = (comments.iter())
            .map(|comment| {
                let was = self.bodies.iter().position(|(id, _)| *id == comment.id);
                let body = was.map_or(&comment.body, |at| &self.bodies[at].1).clone();
                let focus = was.map_or_else(Rc::default, |at| self.body_focus[at].clone());
                ((comment.id.clone(), body), focus)
            })
            .unzip();
        (self.bodies, self.body_focus) = (bodies, focus);
    }

    /// What saving it gives, or what is empty, with focus asked there.
    fn saved(&mut self) -> Option<ReviewDraftEdit> {
        if self.summary.trim().is_empty() {
            self.missing = Some(Missing::Summary);
            self.summary_focus.set(true);
            return None;
        }
        if let Some(at) = self
            .bodies
            .iter()
            .position(|(_, body)| body.trim().is_empty())
        {
            self.missing = Some(Missing::Comment(self.bodies[at].0.clone()));
            self.body_focus[at].set(true);
            return None;
        }
        Some(ReviewDraftEdit {
            summary: self.summary.trim().to_owned().into(),
            comments: self
                .bodies
                .iter()
                .map(|(id, body)| ReviewDraftEdited {
                    id: id.clone(),
                    body: body.trim().to_owned().into(),
                })
                .collect(),
        })
    }
}

/// What the card keeps across frames.
#[derive(Default)]
struct Kept {
    editing: bool,
    /// A save was sent: the form stays while it is under way, and closes once it isn't.
    sent: bool,
    /// It was posted with no verdict chosen.
    missing: bool,
    /// Whether the form was open as it was last drawn, and whether it stood as its card.
    was_open: bool,
    was_card: bool,
    /// How many times Edit opened the form: each has fields of its own.
    round: usize,
    form: Form,
    memory: Option<SharedString>,
}

/// The form's words, half written: its summary, and each comment's by its id.
type Half = (SharedString, Vec<(SharedString, SharedString)>);

impl Kept {
    /// As it was left, where its form was open: it takes no focus from where the person is.
    fn left(memory: Option<&SharedString>, comments: &[ReviewDraftComment]) -> Kept {
        let kept = Kept {
            memory: memory.cloned(),
            ..Kept::default()
        };
        let Some((summary, bodies)) = half_written::<Half>(memory) else {
            return kept;
        };
        let mut form = Form::of(&summary, comments);
        form.summary_focus.set(false);
        for (id, body) in &mut form.bodies {
            if let Some((_, was)) = bodies.iter().find(|(of, _)| of == id) {
                body.clone_from(was);
            }
        }
        Kept {
            editing: true,
            form,
            ..kept
        }
    }

    fn keep(&self) {
        let now = || (self.form.summary.clone(), self.form.bodies.clone());
        keep_half_written::<Half>(self.memory.as_ref(), self.editing.then(now));
    }
}

impl RenderOnce for ReviewDraft {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let kept = window.use_keyed_state(named(&id, "kept"), cx, |_, _| {
            Kept::left(self.props.memory.as_ref(), &self.props.comments)
        });
        let card = !folds(self.props.state);
        // when it folds under the button you pressed, focus goes to the line it folds to
        let line = focus_handle(&named(&id, "line"), window, cx);
        let folded =
            kept.update(cx, |kept, _| std::mem::replace(&mut kept.was_card, card)) && !card;
        if folded {
            let line = line.clone();
            after_frame(window, cx, move |window, cx| line.focus(window, cx));
        }
        match self.props.state {
            ReviewDraftState::Posted => self.posted(line, window),
            ReviewDraftState::Discarded => self.discarded(line, window),
            ReviewDraftState::Pending
            | ReviewDraftState::Posting
            | ReviewDraftState::Failed
            | ReviewDraftState::Uncertain => self.card(kept, window, cx),
        }
    }
}

impl ReviewDraft {
    /// The line it folds to, which takes focus without being a stop of its own (`tabIndex={-1}`).
    fn line(&self, focus: gpui_kit::FocusHandle, window: &Window) -> El {
        let focused = focus.is_focused(window);
        el(&STYLES, "line")
            .tag("article")
            .attr("data-rhythm", Rhythm::Fold.name())
            .state(State::Focus, focused)
            .state(
                State::FocusVisible,
                focused && althar_kit::control::focus_shows(window),
            )
            // an element of its own, not the card's: the card goes as it comes
            .on(div()
                .id(named(&self.id, "line"))
                .role(Role::Article)
                .track_focus(&focus))
            .observed()
            .refine(&self.style)
    }

    fn posted(self, focus: gpui_kit::FocusHandle, window: &Window) -> El {
        let t = &self.text;
        let props = &self.props;
        let kept = props.comments.iter().filter(|comment| comment.kept).count();
        let verdict = verdict_word(t, props.verdict.unwrap_or(props.suggested));
        let mut said = el(&STYLES, "said").tag("span");
        for part in t.posted(&props.number, (), kept as f64) {
            said = match part {
                Part::Words(words) => said.text(words.into_owned()),
                Part::Item(()) => {
                    said.child(el(&STYLES, "verdictWord").tag("strong").text(verdict))
                }
            };
        }
        let mut line = self
            .line(focus, window)
            .child(
                el(&STYLES, "ok")
                    .tag("svg")
                    .styling(Icon::new(IconName::Check).size(13.)),
            )
            .child(said);
        let href = safe_href(props.review.as_ref().map(|review| review.href.as_ref()));
        if let Some(href) = href {
            let open = t.open(&props.source);
            line = line.child(
                el(&STYLES, "open")
                    .tag("a")
                    .attr("href", href.clone())
                    .attr("target", "_blank")
                    .on(div()
                        .id(named(&self.id, "open"))
                        .role(Role::Link)
                        .tab_index(0)
                        .aria_label(format!("{open} {}", t.new_tab))
                        .on_click(move |_, _, cx| althar_kit::links::open(&href, cx)))
                    .observed()
                    .text(open)
                    .element(VisuallyHidden::new(format!(" {}", t.new_tab))),
            );
        }
        line
    }

    fn discarded(self, focus: gpui_kit::FocusHandle, window: &Window) -> El {
        self.line(focus, window)
            .child(
                el(&STYLES, "lineMark")
                    .tag("svg")
                    .styling(BrandMark::new(self.props.mark).size(12.)),
            )
            .child(el(&STYLES, "said").tag("span").text(self.text.discarded))
            .child(
                el(&STYLES, "lineTitle struck")
                    .tag("span")
                    .text(self.props.title.clone()),
            )
    }

    /// The draft before it is posted: the verdict, the summary, each comment kept or dropped, and the buttons.
    fn card(self, kept: Entity<Kept>, window: &mut Window, cx: &mut App) -> El {
        let ReviewDraft {
            id,
            props,
            summary_view,
            mut body_views,
            on_verdict,
            on_keep,
            on_change,
            on_post,
            on_post_from_now,
            on_discard,
            on_reach,
            heading_level,
            text: t,
            style,
        } = self;
        let posting = props.state == ReviewDraftState::Posting;
        let failed = props.state == ReviewDraftState::Failed;
        let unsure = props.state == ReviewDraftState::Uncertain;
        let (saving, refused) = (props.saving, props.refused);
        let verdict = props.verdict;
        // The Edit button, which the form stands in for and gives focus back to (`useRefocus`).
        let edit = focus_handle(&named(&id, "edit"), window, cx);
        let (open, missing, closed) = kept.update(cx, |kept, _| {
            // saved: the form stays while the save is under way, and closes once it isn't, unless it didn't go through
            if kept.sent && !saving {
                kept.sent = false;
                kept.editing = refused;
            }
            // a verdict chosen answers what was missing
            if kept.missing && verdict.is_some() {
                kept.missing = false;
            }
            if kept.editing {
                kept.form.follow(&props.comments);
            }
            kept.keep();
            let open = kept.editing && !posting;
            let closed = std::mem::replace(&mut kept.was_open, open) && !open;
            (open, kept.missing, closed)
        });
        if closed {
            let edit = edit.clone();
            after_frame(window, cx, move |window, cx| edit.focus(window, cx));
        }
        let kept_count = props.comments.iter().filter(|comment| comment.kept).count();
        let source = props.source.as_ref();

        let kicker = t.kicker(source, &props.repository, &props.number);
        let name = if open {
            kicker.clone()
        } else {
            format!("{kicker} {}", props.title)
        };
        let mut head = el(&STYLES, "head").child(
            el(&STYLES, "kicker")
                .tag("span")
                .child(
                    el(&STYLES, "mark")
                        .tag("svg")
                        .styling(BrandMark::new(props.mark).size(11.)),
                )
                .text(kicker),
        );
        if !open {
            head = head.child(
                el(&STYLES, "title")
                    .tag(["h1", "h2", "h3", "h4", "h5", "h6"][heading_level.rank() - 1])
                    .styling(Heading::new(
                        named(&id, "title"),
                        heading_level,
                        props.title.clone(),
                    )),
            );
        }
        head = head.child(el(&STYLES, "meta").tag("p").text(t.meta(
            &props.author,
            props.outside.map(|outside| match outside {
                Outside::Fork => t.outside.fork,
                Outside::Author => t.outside.author,
            }),
            props.drafter.as_deref(),
        )));
        let mut card = el(&STYLES, "card")
            .tag("article")
            .attr("data-rhythm", Rhythm::Card.name())
            .id(id.clone())
            .on(div().id(id.clone()).role(Role::Article).aria_label(name))
            .observed()
            .refine(&style)
            .child(head);

        if let (true, Some(on_change)) = (open, &on_change) {
            return card.child(edit_form(&id, &props, &kept, on_change.clone(), &t, cx));
        }

        // posting needs a verdict: with none chosen, it says so beside the choice, and focus goes there
        let choice = focus_handle(&named(&id, "choice"), window, cx);
        let chosen = |post: Then| -> Then {
            let (kept, choice) = (kept.clone(), choice.clone());
            Rc::new(move |window: &mut Window, cx: &mut App| {
                if verdict.is_none() {
                    kept.update(cx, |kept, cx| {
                        kept.missing = true;
                        cx.notify();
                    });
                    focus_first(&choice, window, cx);
                    return;
                }
                post(window, cx);
            })
        };

        // The verdict's line holds the choice: its first stop is where focus goes when a verdict is missing.
        let mut said = el(&STYLES, "verdict")
            .on(div().id(named(&id, "choice")).track_focus(&choice))
            .child(el(&STYLES, "label").tag("span").text(t.verdict));
        said = match on_verdict {
            Some(on_verdict) => {
                let options = VERDICTS
                    .iter()
                    .map(|verdict| SegmentedOption {
                        disabled: posting,
                        ..SegmentedOption::new(verdict.as_str(), verdict_word(&t, *verdict))
                    })
                    .collect();
                let segmented = Segmented::new(
                    named(&id, "verdict"),
                    options,
                    verdict.map(|verdict| verdict.as_str().into()),
                )
                .label(t.verdict)
                .on_change(move |value, window, cx| {
                    if let Some(verdict) =
                        VERDICTS.iter().find(|one| one.as_str() == value.as_ref())
                    {
                        on_verdict(*verdict, window, cx);
                    }
                });
                said.child(el(&STYLES, "choice").element(segmented))
            }
            None => said.child(el(&STYLES, "chosen").tag("span").text(match verdict {
                Some(verdict) => verdict_word(&t, verdict),
                None => t.no_verdict,
            })),
        };
        said = said.child(
            el(&STYLES, "suggest")
                .tag("span")
                .text(t.suggests(props.drafter.as_deref(), verdict_word(&t, props.suggested))),
        );
        let mut section = el(&STYLES, "section").child(said);
        if missing {
            section = section.element(FieldError::new(named(&id, "missing"), t.verdict_missing));
        }
        section = section.child(match summary_view {
            Some(view) => el(&STYLES, "summary").element(view),
            None => el(&STYLES, "summary")
                .child(el(&STYLES, "plain").tag("p").text(props.summary.clone())),
        });
        card = card.child(section);

        if !props.comments.is_empty() {
            let mut comments = el(&STYLES, "comments")
                .tag("ol")
                .on(div()
                    .id(named(&id, "comments"))
                    .role(Role::List)
                    .aria_label(t.comments))
                .observed();
            for comment in &props.comments {
                let at = where_of(comment);
                let mut keep = el(&STYLES, "keep").tag("span").child(
                    el(&STYLES, "keepWord")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .text(if comment.kept { t.kept } else { t.dropped }),
                );
                if let Some(on_keep) = &on_keep {
                    let (on_keep, comment_id) = (on_keep.clone(), comment.id.clone());
                    keep = keep.element(
                        Switch::new(named(&id, format!("keep-{}", comment.id)), comment.kept)
                            .label(t.keep(&at))
                            .disabled(posting)
                            .on_change(move |next, window, cx| {
                                on_keep(&comment_id, next, window, cx)
                            }),
                    );
                }
                let body = match body_views.remove(&comment.id) {
                    Some(view) => el(&STYLES, "body").element(view),
                    None => el(&STYLES, "body")
                        .child(el(&STYLES, "plain").tag("p").text(comment.body.clone())),
                };
                comments = comments.child(
                    el(
                        &STYLES,
                        if comment.kept {
                            "comment"
                        } else {
                            "comment dropped"
                        },
                    )
                    .tag("li")
                    .on(div()
                        .id(named(&id, format!("comment-{}", comment.id)))
                        .role(Role::ListItem))
                    .observed()
                    .child(
                        el(&STYLES, "where")
                            .child(el(&STYLES, "path").tag("code").text(at))
                            .child(keep),
                    )
                    .child(body),
                );
            }
            card = card.child(comments);
        }

        // what came of posting, said as it comes (`aria-live="polite"`)
        let mut came = El::new().live(named(&id, "came"));
        let with_error = |said: String| match &props.error {
            Some(error) => format!("{said} {error}"),
            None => said,
        };
        if failed {
            // `<Problem className={s.said}>`: the problem's root, with its own class and the card's, as the web's
            // has both. `Problem` takes no class of a consumer's, and a class alone would take its row from it.
            came = came.child(el(&PROBLEM, "problem").class(&STYLES, "said").styling(
                Problem::new(
                    named(&id, "failed"),
                    SharedString::from(with_error(t.failed(source))),
                ),
            ));
        }
        if unsure {
            came = came.child(
                el(&STYLES, "said unsure")
                    .tag("p")
                    .text(with_error(t.uncertain(source))),
            );
        }
        card = card.child(came);

        let mut foot =
            el(&STYLES, "foot").child(el(&STYLES, "note").tag("span").text(if posting {
                t.posting(source)
            } else {
                t.note(
                    source,
                    props.r#as.as_deref(),
                    kept_count as f64,
                    props.comments.len() as f64,
                )
            }));
        if let (Some(on_discard), false) = (on_discard, posting) {
            foot = foot.element(
                Button::new(named(&id, "discard"), t.discard)
                    .variant(ButtonVariant::Quiet)
                    .on_click(move |_, window, cx| on_discard(window, cx)),
            );
        }
        if on_change.is_some() && !posting {
            let (kept, summary, comments) =
                (kept.clone(), props.summary.clone(), props.comments.clone());
            foot = foot.element(
                Button::new(named(&id, "edit"), t.edit)
                    .track_focus(&edit)
                    .on_click(move |_, _, cx| {
                        kept.update(cx, |kept, cx| {
                            kept.editing = true;
                            kept.round += 1;
                            kept.form = Form::of(&summary, &comments);
                            cx.notify();
                        });
                    }),
            );
        }
        let describe = |button: Button| match missing {
            true => button.description(t.verdict_missing),
            false => button,
        };
        if let (Some(on), ReviewDraftState::Pending) = (on_post_from_now, props.state) {
            let on = chosen(on);
            foot = foot.element(describe(
                Button::new(named(&id, "post-from-now"), t.post_from_now)
                    .on_click(move |_, window, cx| on(window, cx)),
            ));
        }
        if let Some(on) = on_post {
            let on = chosen(on);
            foot = foot.element(describe(
                Button::new(
                    named(&id, "post"),
                    if failed || unsure {
                        t.post_again
                    } else {
                        t.post
                    },
                )
                .variant(ButtonVariant::Signal)
                .busy(posting)
                .on_click(move |_, window, cx| on(window, cx)),
            ));
        }
        card = card.child(foot);

        if props.outside.is_some() {
            let mut outside = el(&STYLES, "outside")
                .tag("p")
                .child(
                    el(&STYLES, "lock")
                        .tag("svg")
                        .styling(Icon::new(IconName::Lock).size(11.)),
                )
                .child(El::new().tag("span").text(t.steered(&props.author)));
            if let Some(on_reach) = on_reach {
                outside = outside.element(
                    LinkButton::new(named(&id, "reach"), t.reach)
                        .on_click(move |_, window, cx| on_reach(window, cx)),
                );
            }
            card = card.child(outside);
        }
        card
    }
}

/// The draft as a form: its summary, and each comment's words. Escape puts it away, from anywhere in it.
fn edit_form(
    id: &ElementId,
    props: &ReviewDraftProps,
    kept: &Entity<Kept>,
    on_change: OnChange,
    t: &ReviewDraftText,
    cx: &mut App,
) -> El {
    let (form, round) = {
        let kept = kept.read(cx);
        (kept.form.clone(), kept.round)
    };
    let cancel: Then = {
        let kept = kept.clone();
        Rc::new(move |_: &mut Window, cx: &mut App| {
            kept.update(cx, |kept, cx| {
                kept.editing = false;
                cx.notify();
            });
        })
    };
    let save = {
        let kept = kept.clone();
        move |window: &mut Window, cx: &mut App| {
            let saved = kept.update(cx, |kept, cx| {
                cx.notify();
                kept.form.saved()
            });
            if let Some(edit) = saved {
                on_change(&edit, window, cx);
                kept.update(cx, |kept, _| kept.sent = true);
            }
        }
    };
    // A field of this opening of the form: what it holds starts from the draft each time Edit opens it.
    let field = |what: String| named(id, format!("{what}-{round}"));

    let summary_missing = form.missing == Some(Missing::Summary);
    let mut summary = Field::area(field("summary".to_owned()))
        .rows(4)
        .default_value(form.summary.to_string())
        .aria_label(t.summary_label)
        .invalid(summary_missing)
        .focus_when(form.summary_focus.clone())
        .on_change({
            let kept = kept.clone();
            move |value, _, cx| {
                kept.update(cx, |kept, cx| {
                    kept.form.summary = value.clone();
                    kept.keep();
                    if kept.form.missing == Some(Missing::Summary) && !value.trim().is_empty() {
                        kept.form.missing = None;
                        cx.notify();
                    }
                });
            }
        });
    if summary_missing {
        summary = summary.description(t.summary_missing);
    }
    let mut row = el(&STYLES, "row")
        .child(el(&STYLES, "fieldLabel").tag("label").text(t.summary_label))
        .element(summary);
    if summary_missing {
        row = row.element(FieldError::new(
            named(id, "summary-error"),
            t.summary_missing,
        ));
    }
    let mut fields = el(&STYLES, "fields").child(row);

    for (at, comment) in props.comments.iter().enumerate() {
        let Some((_, body)) = form.bodies.get(at) else {
            continue;
        };
        let label = t.comment_label(&where_of(comment));
        let missing = form.missing == Some(Missing::Comment(comment.id.clone()));
        let mut area = Field::area(field(format!("comment-{}", comment.id)))
            .rows(3)
            .default_value(body.to_string())
            .aria_label(label.clone())
            .invalid(missing)
            .focus_when(form.body_focus[at].clone())
            .on_change({
                let (kept, comment_id) = (kept.clone(), comment.id.clone());
                move |value, _, cx| {
                    kept.update(cx, |kept, cx| {
                        if let Some(body) = kept.form.bodies.get_mut(at) {
                            body.1 = value.clone();
                        }
                        kept.keep();
                        if kept.form.missing == Some(Missing::Comment(comment_id.clone()))
                            && !value.trim().is_empty()
                        {
                            kept.form.missing = None;
                            cx.notify();
                        }
                    });
                }
            });
        if missing {
            area = area.description(t.comment_missing);
        }
        let mut row = el(&STYLES, "row")
            .child(el(&STYLES, "fieldLabel").tag("label").text(label))
            .element(area);
        if missing {
            row = row.element(FieldError::new(
                named(id, format!("comment-error-{}", comment.id)),
                t.comment_missing,
            ));
        }
        fields = fields.child(row);
    }

    let foot = el(&STYLES, "foot")
        .child(el(&STYLES, "note").tag("span"))
        .element({
            let cancel = cancel.clone();
            Button::new(named(id, "cancel"), t.cancel)
                .variant(ButtonVariant::Quiet)
                .on_click(move |_, window, cx| cancel(window, cx))
        })
        .element(
            Button::new(named(id, "save"), t.save)
                .busy(props.saving)
                .on_click(move |_, window, cx| save(window, cx)),
        );

    el(&STYLES, "form")
        .tag("form")
        .on(div()
            .id(named(id, "form"))
            .role(Role::Form)
            .aria_label(t.editing)
            // its Escape, not a panel's round it
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key != "escape" {
                    return;
                }
                cx.stop_propagation();
                cancel(window, cx);
            }))
        .observed()
        .child(fields)
        .child(foot)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::{ParentElement as _, VisualTestContext, px};

    use super::*;
    use crate::harness::{all, app, find, frame, key, nodes, open, press, says, type_words};

    /// The fixture's draft (`REVIEW_DRAFT`), waiting.
    fn pending() -> ReviewDraftProps {
        serde_json::from_str(
            r##"{
                "mark": "github", "source": "GitHub", "repository": "kestrel/api", "number": "#1212",
                "title": "Honour Retry-After on refund webhooks", "author": "ninemate", "drafter": "Claude Code",
                "as": "ada", "suggested": "changes", "verdict": "changes", "state": "pending",
                "summary": "The fix is right. Before it merges it needs a test for the cap.",
                "comments": [
                    { "id": "c1", "path": "src/webhooks/refunds.test.ts", "line": 88, "body": "Nothing covers the cap.", "kept": true },
                    { "id": "c2", "path": "src/webhooks/retry.ts", "line": 41, "body": "A deadline would read better.", "kept": true },
                    { "id": "c3", "path": "src/webhooks/retry.ts", "line": 57, "body": "Nit: seconds here.", "kept": true }
                ]
            }"##,
        )
        .unwrap()
    }

    /// The callbacks a test gives it.
    #[derive(Clone, Copy, Default)]
    struct With {
        verdict: bool,
        keep: bool,
        change: bool,
        post: bool,
        discard: bool,
    }

    /// What its callbacks were called with.
    #[derive(Default)]
    struct Calls {
        post: usize,
        keep: usize,
        change: Vec<ReviewDraftEdit>,
    }

    type Shown = Rc<RefCell<(ReviewDraftProps, With)>>;
    type Log = Rc<RefCell<Calls>>;

    fn show(props: ReviewDraftProps, with: With) -> (Shown, Log) {
        (Rc::new(RefCell::new((props, with))), Log::default())
    }

    fn draw(shown: &Shown, log: &Log) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
        let (shown, log) = (shown.clone(), log.clone());
        move |_, _| {
            let (props, with) = shown.borrow().clone();
            let mut draft = ReviewDraft::new("draft", props);
            if with.verdict {
                draft = draft.on_verdict(|_, _, _| {});
            }
            if with.keep {
                let log = log.clone();
                draft = draft.on_keep(move |_, _, _, _| log.borrow_mut().keep += 1);
            }
            if with.change {
                let log = log.clone();
                draft =
                    draft.on_change(move |edit, _, _| log.borrow_mut().change.push(edit.clone()));
            }
            if with.post {
                let log = log.clone();
                draft = draft.on_post(move |_, _| log.borrow_mut().post += 1);
            }
            if with.discard {
                draft = draft.on_discard(|_, _| {});
            }
            div().w(px(680.)).child(draft).into_any_element()
        }
    }

    /// Draws it again with what `change` makes of its props, as a rerender does.
    fn rerender(
        shown: &Shown,
        cx: &mut VisualTestContext,
        change: impl FnOnce(&mut ReviewDraftProps, &mut With),
    ) {
        {
            let (props, with) = &mut *shown.borrow_mut();
            change(props, with);
        }
        cx.update(|window, _| window.refresh());
        frame(cx);
        frame(cx);
    }

    fn buttons(cx: &mut VisualTestContext) -> Vec<String> {
        nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == Role::Button)
            .filter_map(|node| node.node.label().map(str::to_owned))
            .collect()
    }

    fn alerts(cx: &mut VisualTestContext) -> usize {
        nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == Role::Alert)
            .count()
    }

    #[test]
    fn offers_only_the_controls_it_has_callbacks_for() {
        let t = words().kit.thread.review_draft;
        let (shown, log) = show(pending(), With::default());
        let mut app = app();
        let cx = open(&mut app, draw(&shown, &log));
        assert!(buttons(cx).is_empty());
        assert!(find(Role::RadioButton, t.verdicts.changes, cx).is_none());
        assert!(says(t.verdicts.changes, cx));
        rerender(&shown, cx, |_, with| with.post = true);
        assert_eq!(buttons(cx), [t.post]);
        rerender(&shown, cx, |_, with| {
            with.change = true;
            with.discard = true;
        });
        assert_eq!(buttons(cx), [t.discard, t.edit, t.post]);
    }

    #[test]
    fn says_who_suggests_what_where_it_doesnt_know_who_drafted_it_and_nothing_of_whom_it_posts_as()
    {
        let (shown, log) = show(
            ReviewDraftProps {
                drafter: None,
                r#as: None,
                ..pending()
            },
            With::default(),
        );
        let mut app = app();
        let cx = open(&mut app, draw(&shown, &log));
        assert!(says("The lead suggests Request changes", cx));
        assert!(says("ninemate", cx));
        assert!(says("Posts 3 of 3 comments", cx));
    }

    #[test]
    fn asks_for_a_verdict_before_posting_with_none_and_stops_asking_once_one_is_chosen() {
        let t = words().kit.thread.review_draft;
        let (shown, log) = show(
            ReviewDraftProps {
                verdict: None,
                outside: Some(Outside::Fork),
                ..pending()
            },
            With {
                post: true,
                verdict: true,
                ..With::default()
            },
        );
        let mut app = app();
        let cx = open(&mut app, draw(&shown, &log));
        press(Role::Button, t.post, cx);
        assert_eq!(log.borrow().post, 0);
        assert_eq!(alerts(cx), 1);
        assert!(says(t.verdict_missing, cx));
        // focus goes to the choice
        assert!(cx.update(|window, cx| window.focused(cx).is_some()));
        rerender(&shown, cx, |props, _| {
            props.verdict = Some(ReviewVerdict::Comment)
        });
        assert_eq!(alerts(cx), 0);
        press(Role::Button, t.post, cx);
        assert_eq!(log.borrow().post, 1);
    }

    #[test]
    fn posts_again_after_it_failed_or_may_have_and_says_it_failed_even_without_a_reason() {
        let t = words().kit.thread.review_draft;
        let (shown, log) = show(
            ReviewDraftProps {
                state: ReviewDraftState::Failed,
                ..pending()
            },
            With {
                post: true,
                ..With::default()
            },
        );
        let mut app = app();
        let cx = open(&mut app, draw(&shown, &log));
        assert!(says("Couldn’t post it on GitHub.", cx));
        press(Role::Button, t.post_again, cx);
        rerender(&shown, cx, |props, _| {
            props.state = ReviewDraftState::Uncertain
        });
        assert!(says("This may be on GitHub already.", cx));
        press(Role::Button, t.post_again, cx);
        assert_eq!(log.borrow().post, 2);
    }

    #[test]
    fn ignores_presses_on_post_while_it_is_posting_and_lets_nothing_change() {
        let t = words().kit.thread.review_draft;
        let (shown, log) = show(
            ReviewDraftProps {
                state: ReviewDraftState::Posting,
                ..pending()
            },
            With {
                post: true,
                keep: true,
                change: true,
                discard: true,
                ..With::default()
            },
        );
        let mut app = app();
        let cx = open(&mut app, draw(&shown, &log));
        assert_eq!(buttons(cx), [t.post]);
        press(Role::Button, t.post, cx);
        press(Role::Switch, &t.keep("src/webhooks/refunds.test.ts:88"), cx);
        assert_eq!(log.borrow().post, 0);
        assert_eq!(log.borrow().keep, 0);
    }

    #[test]
    fn edits_each_comments_words_as_well_as_the_summary() {
        let t = words().kit.thread.review_draft;
        let given = pending();
        let (shown, log) = show(
            given.clone(),
            With {
                change: true,
                ..With::default()
            },
        );
        let mut app = app();
        let cx = open(&mut app, draw(&shown, &log));
        press(Role::Button, t.edit, cx);
        assert!(find(Role::Form, t.editing, cx).is_some());
        // the title gives way to the form, and focus is in the summary
        assert!(all(Role::Heading, &given.title, cx).is_empty());
        press(
            Role::MultilineTextInput,
            &t.comment_label("src/webhooks/retry.ts:41"),
            cx,
        );
        type_words("  ok  ", cx);
        press(Role::Button, t.save, cx);
        let calls = log.borrow();
        assert_eq!(calls.change.len(), 1);
        let edit = &calls.change[0];
        assert_eq!(edit.summary, given.summary);
        assert_eq!(edit.comments.len(), 3);
        assert_eq!(edit.comments[0].body, given.comments[0].body);
        assert!(edit.comments[1].body.contains("ok"));
        assert_eq!(edit.comments[1].body, edit.comments[1].body.trim());
        assert_eq!(edit.comments[2].body, given.comments[2].body);
        drop(calls);
        // saved, with no save under way: the form closes
        frame(cx);
        assert!(find(Role::Form, t.editing, cx).is_none());
        assert!(find(Role::Button, t.edit, cx).is_some());
    }

    /// The lead drafts it again while the person has the form open: a comment goes, and what they write stays with the one
    /// they write it on.
    #[test]
    fn keeps_each_comments_words_its_own_as_the_draft_changes_under_the_form() {
        let t = words().kit.thread.review_draft;
        let with = With {
            change: true,
            ..With::default()
        };
        let given = pending();
        let (shown, log) = show(given.clone(), with);
        let mut app = app();
        let cx = open(&mut app, draw(&shown, &log));
        press(Role::Button, t.edit, cx);
        let last = t.comment_label("src/webhooks/retry.ts:57");
        press(Role::MultilineTextInput, &last, cx);
        type_words(" One.", cx);
        rerender(&shown, cx, |props, _| {
            let mut added = props.comments[0].clone();
            added.id = "c4".into();
            added.body = "A new one.".into();
            props.comments.remove(0);
            props.comments.push(added);
        });
        press(Role::MultilineTextInput, &last, cx);
        type_words(" Two.", cx);
        press(Role::Button, t.save, cx);
        let log = log.borrow();
        let edit = &log.change[0].comments;
        let ids: Vec<&str> = edit.iter().map(|one| one.id.as_ref()).collect();
        assert_eq!(ids, ["c2", "c3", "c4"]);
        assert_eq!(edit[0].body, given.comments[1].body);
        assert!(edit[1].body.contains("One.") && edit[1].body.contains("Two."));
        assert_eq!(edit[2].body, "A new one.");
    }

    #[test]
    fn escape_and_cancel_put_the_form_away_without_saving() {
        let t = words().kit.thread.review_draft;
        let (shown, log) = show(
            pending(),
            With {
                change: true,
                ..With::default()
            },
        );
        let mut app = app();
        let cx = open(&mut app, draw(&shown, &log));
        press(Role::Button, t.edit, cx);
        press(Role::MultilineTextInput, t.summary_label, cx);
        key("escape", cx);
        assert!(find(Role::Form, t.editing, cx).is_none());
        press(Role::Button, t.edit, cx);
        press(Role::Button, t.cancel, cx);
        assert!(find(Role::Form, t.editing, cx).is_none());
        assert!(log.borrow().change.is_empty());
    }

    #[test]
    fn stays_open_on_what_was_written_where_the_save_didnt_go_through() {
        let t = words().kit.thread.review_draft;
        let (shown, log) = show(
            ReviewDraftProps {
                refused: true,
                ..pending()
            },
            With {
                change: true,
                ..With::default()
            },
        );
        let mut app = app();
        let cx = open(&mut app, draw(&shown, &log));
        press(Role::Button, t.edit, cx);
        press(Role::MultilineTextInput, t.summary_label, cx);
        cx.simulate_input("Soon.");
        press(Role::Button, t.save, cx);
        frame(cx);
        assert!(find(Role::Form, t.editing, cx).is_some());
        // Saved again as it stands: nothing of it went.
        rerender(&shown, cx, |props, _| props.refused = false);
        press(Role::Button, t.save, cx);
        frame(cx);
        assert!(find(Role::Form, t.editing, cx).is_none());
        let log = log.borrow();
        assert_eq!(log.change.len(), 2);
        assert_eq!(log.change[0], log.change[1]);
    }

    #[test]
    fn folds_once_posted_with_the_leads_verdict_where_none_was_chosen_and_once_discarded() {
        let t = words().kit.thread.review_draft;
        let mut given = pending();
        given.comments.truncate(1);
        let (shown, log) = show(
            ReviewDraftProps {
                state: ReviewDraftState::Posted,
                verdict: None,
                suggested: ReviewVerdict::Comment,
                ..given
            },
            With::default(),
        );
        let mut app = app();
        let cx = open(&mut app, draw(&shown, &log));
        assert!(says(t.verdicts.comment, cx));
        assert!(says("1 comment", cx));
        assert!(!says("1 comments", cx));
        assert!(nodes(cx).iter().all(|node| node.node.role() != Role::Link));
        rerender(&shown, cx, |props, _| {
            props.state = ReviewDraftState::Discarded
        });
        assert!(says(t.discarded, cx));
    }

    #[test]
    fn links_to_the_review_once_posted_where_its_address_opens() {
        let t = words().kit.thread.review_draft;
        let link = format!("{} {}", t.open("GitHub"), t.new_tab);
        let (shown, log) = show(
            ReviewDraftProps {
                state: ReviewDraftState::Posted,
                review: Some(PostedReview {
                    href: "https://github.com/kestrel/api/pull/1212#pullrequestreview-2981".into(),
                }),
                ..pending()
            },
            With::default(),
        );
        let mut app = app();
        let cx = open(&mut app, draw(&shown, &log));
        assert!(find(Role::Link, &link, cx).is_some());
        rerender(&shown, cx, |props, _| {
            props.review = Some(PostedReview {
                href: "github://review/2981".into(),
            })
        });
        assert!(find(Role::Link, &link, cx).is_none());
    }

    #[test]
    fn takes_focus_on_its_line_as_it_folds() {
        let (shown, log) = show(pending(), With::default());
        let mut app = app();
        let cx = open(&mut app, draw(&shown, &log));
        assert!(cx.update(|window, cx| window.focused(cx).is_none()));
        rerender(&shown, cx, |props, _| {
            props.state = ReviewDraftState::Posted
        });
        assert!(cx.update(|window, cx| window.focused(cx).is_some()));
    }

    #[test]
    fn the_form_says_what_is_empty_and_trims_what_it_saves() {
        let given = pending();
        let mut form = Form::of(&given.summary, &given.comments);
        form.summary_focus.set(false);
        form.summary = "  ".into();
        assert_eq!(form.saved(), None);
        assert_eq!(form.missing, Some(Missing::Summary));
        assert!(form.summary_focus.get());
        form.summary = "  Right fix.  ".into();
        form.bodies[2].1 = "".into();
        assert_eq!(form.saved(), None);
        assert_eq!(form.missing, Some(Missing::Comment("c3".into())));
        assert!(form.body_focus[2].get());
        form.bodies[2].1 = " Seconds. ".into();
        let edit = form.saved().unwrap();
        assert_eq!(edit.summary, "Right fix.");
        assert_eq!(edit.comments[2].body, "Seconds.");
    }

    #[test]
    fn reads_story_props() {
        let props = pending();
        assert_eq!(props.r#as.as_deref(), Some("ada"));
        assert_eq!(props.verdict, Some(ReviewVerdict::Changes));
        assert_eq!(props.outside, None);
        assert!(!props.saving);
        assert_eq!(where_of(&props.comments[1]), "src/webhooks/retry.ts:41");
    }
}
