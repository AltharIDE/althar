//! What a canvas beside a conversation shows (`CanvasHost.tsx`, `boards.ts`, `seen.ts`), without how it is drawn. A
//! version the person reads stays while a newer one is published, unless it follows the latest (opened by the agent at
//! work beside it). A comment waits in the conversation's draft, with the version and the part it is on, until the
//! person sends their message; the sent ones on a board's parts are numbered pins on them.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use althar_client::reads::Watch;
use althar_client::{Read, ReadKey, Workspace};
use serde_json::{Map, Value};

use althar_contract::{
    CanvasAnchor, CanvasAnchorElement, CanvasAnchorPassage, CanvasAnchorWhole, CanvasDetail,
    CanvasKind, CanvasSummary, CanvasText, CanvasVersionFacts, GetCanvasPayload,
    ReadCanvasTextPayload, calls,
};

use super::artifacts::see_canvas;
use super::save::SaveModel;
use crate::model::{Scope, State};
use crate::shared::composer::comments::{CanvasSpot, CommentOn, GatheredComment, canvas_place};
use crate::shared::composer::picked::Picked;
use crate::shared::files::shown::{ArtifactKind, artifact_kind};

/// A canvas open beside a conversation: which, at which version (none for the latest), and whether it follows the
/// latest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenCanvas {
    pub canvas_id: String,
    pub version: Option<u32>,
    pub follow: bool,
}

/// A canvas, its versions and the comments on it (`['canvas', id]`).
pub fn canvas(canvas_id: &str) -> Read<CanvasDetail> {
    Read::call::<calls::GetCanvas>(
        ReadKey::new("canvas").and(canvas_id),
        GetCanvasPayload {
            canvas_id: canvas_id.to_owned(),
            ..Default::default()
        },
    )
}

/// How long a version's words are kept once nothing shows them.
const WORDS_KEPT: u64 = 5 * 60_000;

/// A version's words, which never change (`['canvasText', id, version]`).
pub fn canvas_text(canvas_id: &str, version: u32) -> Read<CanvasText> {
    Read::call::<calls::ReadCanvasText>(
        ReadKey::new("canvasText")
            .and(canvas_id)
            .and(&version.to_string()),
        ReadCanvasTextPayload {
            canvas_id: canvas_id.to_owned(),
            version: f64::from(version).into(),
            ..Default::default()
        },
    )
    .kept_for(Some(WORDS_KEPT))
}

/// A version's number, as the window counts them.
pub fn number_of(version: &CanvasVersionFacts) -> u32 {
    version.number.get() as u32
}

/// The version shown: the latest where it follows or names none, else the one it names, where the canvas has it.
pub fn shown_version<'a>(
    detail: &'a CanvasDetail,
    open: &OpenCanvas,
) -> Option<&'a CanvasVersionFacts> {
    let latest = detail.versions.last();
    match open.version {
        Some(asked) if !open.follow => (detail.versions.iter())
            .find(|one| number_of(one) == asked)
            .or(latest),
        _ => latest,
    }
}

/// A comment sent on a canvas, as its panel lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct SentComment {
    pub id: String,
    pub version: u32,
    pub body: String,
    /// Where it points, in words.
    pub place: String,
    pub answered: bool,
    pub answer: Option<String>,
    pub anchor: CanvasAnchor,
}

/// The comments sent on a canvas, open first, as its panel lists them.
pub fn comments_shown(detail: &CanvasDetail) -> Vec<SentComment> {
    let mut all: Vec<SentComment> = (detail.comments.iter())
        .map(|comment| SentComment {
            id: comment.id.clone(),
            version: comment.version.get() as u32,
            body: comment.body.clone(),
            place: canvas_place(&comment.anchor),
            answered: comment.resolved.is_some(),
            answer: (comment.resolved.as_ref()).and_then(|resolved| resolved.note.clone()),
            anchor: comment.anchor.clone(),
        })
        .collect();
    all.sort_by_key(|one| one.answered);
    all
}

/// A part of a board, as a comment is on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardPart {
    pub page: String,
    pub board: String,
    pub selector: String,
}

/// The words selected in a document, and the heading they are under: what a comment on them is on.
#[derive(Clone, Debug, PartialEq)]
pub struct Passage {
    pub text: String,
    pub heading: Option<String>,
}

/// A comment's place on a board, where it is on one.
pub fn on_board(anchor: &CanvasAnchor) -> Option<BoardPart> {
    let CanvasAnchor::Element(element) = anchor else {
        return None;
    };
    Some(BoardPart {
        page: element.page.clone()?,
        board: element.board.clone()?,
        selector: element.selector.clone(),
    })
}

/// A pin on a board's part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    pub n: u32,
    pub part: BoardPart,
    pub answered: bool,
    /// Still in the person's message, not sent.
    pub draft: bool,
}

/// The pins a canvas of boards shows, and each comment's number among them: each comment sent on a part of a board, as
/// its list has them, and then those waiting in the person's message.
pub fn pins_of(
    sent: &[SentComment],
    drafts: &[GatheredComment],
    canvas_id: &str,
) -> (Vec<Pin>, BTreeMap<String, u32>) {
    let mut pins: Vec<Pin> = Vec::new();
    let mut numbers = BTreeMap::new();
    let sent = (sent.iter())
        .filter_map(|one| Some((&one.id, on_board(&one.anchor)?, one.answered, false)));
    let drafts = drafts.iter().filter_map(|one| match &one.on {
        CommentOn::Canvas(spot) if spot.canvas_id == canvas_id => {
            Some((&one.id, on_board(&spot.anchor)?, false, true))
        }
        _ => None,
    });
    for (id, part, answered, draft) in sent.chain(drafts) {
        let n = pins.len() as u32 + 1;
        numbers.insert(id.clone(), n);
        pins.push(Pin {
            n,
            part,
            answered,
            draft,
        });
    }
    (pins, numbers)
}

/// What of how a canvas of boards shows is kept: its view, its page, its board and its tool, never its zoom.
const KEPT: [&str; 4] = ["view", "page", "board", "tool"];

thread_local! {
    /// How each canvas of boards last showed, by its id (`boards.ts`'s `kept`).
    static SHOWN: RefCell<HashMap<String, Map<String, Value>>> = RefCell::default();
}

/// Keeps how a canvas of boards shows, as its ground says it.
pub fn keep_shown(canvas_id: &str, state: &Value) {
    let parts = (KEPT.iter())
        .filter_map(|part| Some(((*part).to_owned(), state.get(part)?.clone())))
        .collect();
    SHOWN.with_borrow_mut(|shown| shown.insert(canvas_id.to_owned(), parts));
}

/// How a canvas of boards last showed, for its ground to show it the same; nothing where it never showed.
pub fn shown_before(canvas_id: &str) -> Map<String, Value> {
    SHOWN.with_borrow(|shown| shown.get(canvas_id).cloned().unwrap_or_default())
}

/// What a key asks of a canvas of boards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardsKey {
    Point,
    Hand,
    Use,
    /// Every board in sight.
    Fit,
    /// At its own size.
    Actual,
    In,
    Out,
}

impl BoardsKey {
    /// What `key` asks with `shift` held, as its ground takes it too; nothing for any other.
    pub fn of(key: &str, shift: bool) -> Option<BoardsKey> {
        Some(match (key.to_ascii_lowercase().as_str(), shift) {
            ("v", _) => BoardsKey::Point,
            ("h", _) => BoardsKey::Hand,
            ("u", _) => BoardsKey::Use,
            ("!", _) | ("1", true) => BoardsKey::Fit,
            (")", _) | ("0", true) => BoardsKey::Actual,
            ("=" | "+", _) => BoardsKey::In,
            ("-" | "_", _) => BoardsKey::Out,
            _ => return None,
        })
    }
}

/// How what is on a version is drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum Drawn {
    /// A document, in Althar's own Markdown; a diagram alone is one block of it.
    Markdown(String),
    /// A drawing, as a picture, so no script in it runs.
    Svg(String),
    Picture,
    /// A file, in the viewer every file opens in.
    File,
    /// A page of its own, or boards on Althar's ground: the entry's words, which its boards are read from.
    Page,
    Boards(String),
}

/// What is on a version, by its kind; `text` is its entry's words, where they are read.
fn drawn_of(version: &CanvasVersionFacts, text: Option<&str>) -> Option<Drawn> {
    let text = |make: fn(String) -> Drawn| text.map(|text| make(text.to_owned()));
    match artifact_kind(version.kind, Some(&version.entry)) {
        ArtifactKind::File => Some(Drawn::File),
        ArtifactKind::Canvas(kind) => match kind {
            CanvasKind::Markdown => text(Drawn::Markdown),
            CanvasKind::Mermaid => text(|text| Drawn::Markdown(format!("```mermaid\n{text}\n```"))),
            CanvasKind::Svg => text(Drawn::Svg),
            CanvasKind::Boards => text(Drawn::Boards),
            CanvasKind::Html => Some(Drawn::Page),
            _ => Some(Drawn::Picture),
        },
    }
}

/// Whether a version's words are read: a page and a picture are drawn from the store itself.
fn draws_text(kind: CanvasKind) -> bool {
    matches!(
        kind,
        CanvasKind::Markdown | CanvasKind::Mermaid | CanvasKind::Svg | CanvasKind::Boards
    )
}

/// The words of the version shown, being read.
struct Words {
    version: u32,
    watch: Watch<CanvasText>,
}

/// A canvas beside a conversation, read as it shows.
pub struct CanvasModel {
    workspace: Rc<Workspace>,
    open: OpenCanvas,
    detail: Watch<CanvasDetail>,
    words: Option<Words>,
    changes: State<u64>,
    /// The version it was last said to have seen.
    saw: Cell<u32>,
}

impl CanvasModel {
    pub fn new(workspace: Rc<Workspace>, open: OpenCanvas, scope: &Scope) -> CanvasModel {
        let changes = State::new(0, scope);
        let told = changes.clone();
        let detail = (workspace.reads()).watch(&canvas(&open.canvas_id), true, move || {
            told.update(|count| *count += 1);
        });
        let mut model = CanvasModel {
            workspace,
            open,
            detail,
            words: None,
            changes,
            saw: Cell::new(0),
        };
        model.refresh();
        model
    }

    pub fn workspace(&self) -> &Rc<Workspace> {
        &self.workspace
    }

    /// Reads the words of the version that shows now; called as it is drawn, whatever moved.
    pub fn refresh(&mut self) {
        let wanted = self.detail.data().and_then(|detail| {
            let version = shown_version(&detail, &self.open)?;
            draws_text(version.kind).then(|| number_of(version))
        });
        if self.words.as_ref().map(|words| words.version) == wanted {
            return;
        }
        self.words = wanted.map(|version| {
            let told = self.changes.clone();
            Words {
                version,
                watch: self.workspace.reads().watch(
                    &canvas_text(&self.open.canvas_id, version),
                    true,
                    move || told.update(|count| *count += 1),
                ),
            }
        });
    }

    pub fn open(&self) -> &OpenCanvas {
        &self.open
    }

    /// Shows a version, and stays on it.
    pub fn show(&mut self, version: u32) {
        self.open.version = Some(version);
        self.open.follow = false;
        self.refresh();
        self.changes.update(|count| *count += 1);
    }

    /// Shows the latest, and each that comes after it.
    pub fn follow(&mut self) {
        self.open.version = None;
        self.open.follow = true;
        self.refresh();
        self.changes.update(|count| *count += 1);
    }

    /// Steps to the version before or after the one shown, where there is one.
    pub fn step(&mut self, by: i32) {
        let Some(at) = self.version().map(|version| number_of(&version)) else {
            return;
        };
        let to = i64::from(at) + i64::from(by);
        if to >= 1 && to <= i64::from(self.latest()) {
            self.show(to as u32);
        }
    }

    pub fn detail(&self) -> Option<Rc<CanvasDetail>> {
        self.detail.data()
    }

    pub fn summary(&self) -> Option<CanvasSummary> {
        self.detail().map(|detail| detail.summary.clone())
    }

    /// The version shown.
    pub fn version(&self) -> Option<CanvasVersionFacts> {
        shown_version(&*self.detail()?, &self.open).cloned()
    }

    /// The latest version's number; 0 while there is none.
    pub fn latest(&self) -> u32 {
        self.detail()
            .and_then(|detail| detail.versions.last().map(number_of))
            .unwrap_or(0)
    }

    /// The newest version, where the one shown stays behind it.
    pub fn newer(&self) -> Option<u32> {
        let shown = number_of(&self.version()?);
        let latest = self.latest();
        (!self.open.follow && shown < latest).then_some(latest)
    }

    pub fn comments(&self) -> Vec<SentComment> {
        self.detail()
            .map(|detail| comments_shown(&detail))
            .unwrap_or_default()
    }

    /// What is on the version shown, once it is there to be drawn.
    pub fn drawn(&self) -> Option<Drawn> {
        let version = self.version()?;
        let text = (self.words.as_ref())
            .filter(|words| words.version == number_of(&version))
            .and_then(|words| words.watch.data());
        drawn_of(&version, text.as_ref().map(|text| text.text.as_str()))
    }

    /// Why it can't be read.
    pub fn failed(&self) -> Option<String> {
        if self.detail.data().is_none() {
            return self.detail.failed().map(|failed| failed.words());
        }
        let words = self.words.as_ref()?;
        (words.watch.data().is_none())
            .then(|| words.watch.failed().map(|failed| failed.words()))
            .flatten()
    }

    pub fn loading(&self) -> bool {
        self.failed().is_none()
            && (self.detail().is_none() || (self.version().is_some() && self.drawn().is_none()))
    }

    /// The version shown is there to be looked at: seen up to it, at once in every place the window shows the canvas,
    /// and the runtime catches up behind; a refusal reads it again. Never where the runtime doesn't say what was seen.
    pub fn see(&self) {
        let (Some(summary), Some(version)) = (self.summary(), self.version()) else {
            return;
        };
        let number = number_of(&version);
        if self.saw.replace(number) == number {
            return;
        }
        see_canvas(&self.workspace, self.changes.scope(), &summary, number);
    }

    /// The spot of a comment on the version shown: on all of it, or on a part.
    pub fn spot(&self, anchor: Option<CanvasAnchor>) -> Option<CanvasSpot> {
        let (summary, version) = (self.summary()?, self.version()?);
        Some(CanvasSpot {
            canvas_id: summary.id,
            name: summary.name,
            title: version.title.clone(),
            version: version.number.get(),
            anchor: anchor.unwrap_or(CanvasAnchor::Whole(CanvasAnchorWhole::default())),
            picked: None,
        })
    }

    /// A comment on a part of a board, on the version it was pointed at on, whatever shows by the time it is written.
    pub fn part_comment(
        &self,
        part: &BoardPart,
        picked: &Picked,
        on: &(u32, String),
    ) -> Option<CommentOn> {
        let summary = self.summary()?;
        Some(CommentOn::Canvas(CanvasSpot {
            canvas_id: summary.id,
            name: summary.name,
            title: on.1.clone(),
            version: f64::from(on.0),
            anchor: CanvasAnchor::Element(CanvasAnchorElement {
                selector: picked.selector.clone(),
                label: picked.label.clone(),
                text: picked.text.clone(),
                page: Some(part.page.clone()),
                board: Some(part.board.clone()),
                ..Default::default()
            }),
            picked: Some(picked.clone()),
        }))
    }

    /// The title a version has.
    /// The words of the version shown, once they are read.
    pub fn text(&self) -> Option<String> {
        let words = self.words.as_ref()?;
        words.watch.data().map(|read| read.text.clone())
    }

    /// Its saving to a repository, open from the first where it was opened to be saved.
    pub fn saving(&self, summary: &CanvasSummary, open: bool) -> SaveModel {
        SaveModel::new(self.workspace.clone(), summary, open, self.changes.scope())
    }

    pub fn title_of(&self, number: u32) -> Option<String> {
        let detail = self.detail()?;
        (detail.versions.iter())
            .find(|version| number_of(version) == number)
            .map(|version| version.title.clone())
    }

    /// A comment on words of the document shown, for the conversation's draft.
    pub fn passage_comment(&self, note: &str, passage: &Passage) -> Option<GatheredComment> {
        let anchor = CanvasAnchor::Passage(CanvasAnchorPassage {
            heading: passage.heading.clone(),
            text: passage.text.clone(),
            ..Default::default()
        });
        self.commented(note, Some(anchor))
    }

    fn commented(&self, note: &str, anchor: Option<CanvasAnchor>) -> Option<GatheredComment> {
        Some(GatheredComment::new(
            &format!("canvas-{}", althar_client::command_id()),
            note,
            CommentOn::Canvas(self.spot(anchor)?),
        ))
    }

    /// A comment on all of the version shown, for the conversation's draft.
    pub fn whole_comment(&self, note: &str) -> Option<GatheredComment> {
        self.commented(note, None)
    }
}
