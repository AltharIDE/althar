//! A task's change, over the whole window (the renderer's `features/task/outputs/useChanges.ts` and `useLineComments.ts`):
//! whether it's open, the file you're on, and that file's diff, read from the runtime when you get to it; what its reviews
//! found, read each time it opens and as the change moves, each where it is in the change now; and the comments the person
//! made on its lines, those waiting to go and those sent.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use althar_client::reads::Watch;
use althar_client::{Read, ReadKey, Workspace, command_id, refusal_of};
use althar_contract::{
    DiffLine, FileDiff, GetFileDiffPayload, GetLineCommentsPayload, GetTaskFindingsPayload,
    LineComment, LineCommentNow, LineCommentSide, QuotedLineKind, ReviewSeverity, TaskFinding,
    TaskFindings, TaskLineComments, ThreadItem, ThreadSnapshot, calls,
};

use crate::model::{Scope, State};
use crate::shared::composer::comments::{CommentOn, Comments, DiffSpot, GatheredComment};
use crate::shared::items::model::id_of;
use crate::shared::tasks::is_generated;

#[derive(Clone, Debug, Default, PartialEq)]
struct Now {
    open: bool,
    selected: Option<String>,
    finding: Option<String>,
    /// The review opened on, by its report: its run's findings are the ones shown until the view opens another way.
    asked: Option<String>,
    /// The finding to open on, once what was found is read: the one at this place in the reviewer's order, or its worst.
    wanted: Option<Option<usize>>,
    /// The comment opened from the thread or the composer.
    comment: Option<String>,
    /// How many times it was opened, a diff asked for again, and the sent comments.
    opened: u32,
    attempt: u32,
    reread: u32,
}

/// One read, by what it was read for.
struct Held<T> {
    key: ReadKey,
    watch: Watch<T>,
}

#[derive(Default)]
struct Reads {
    findings: Option<Held<TaskFindings>>,
    /// What was last found, shown until what is read again lands.
    found: Option<Rc<TaskFindings>>,
    diff: Option<Held<FileDiff>>,
    comments: Option<Held<TaskLineComments>>,
    sent: Option<Rc<TaskLineComments>>,
    /// The diffs of the files whose waiting comments are placed, by path.
    drafts: BTreeMap<String, Held<FileDiff>>,
}

/// The selected file's diff, as it is read.
#[derive(Clone, Debug)]
pub enum Reading {
    Loading,
    Failed(String),
    Ready(Rc<FileDiff>),
}

/// Clones are the same.
#[derive(Clone)]
pub struct Changes {
    workspace: Rc<Workspace>,
    scope: Scope,
    now: State<Now>,
    reads: Rc<RefCell<Reads>>,
    comments: Comments,
    draft: String,
}

fn weigh(severity: &ReviewSeverity) -> u8 {
    match severity {
        ReviewSeverity::Blocking => 0,
        ReviewSeverity::Major => 1,
        ReviewSeverity::Minor => 2,
        _ => 3,
    }
}

/// Which of a review's findings to open on, the review by its attempt: that one in the reviewer's order, else its worst.
pub fn finding_for<'a>(
    findings: &'a [TaskFinding],
    review: Option<&str>,
    index: Option<usize>,
) -> Option<&'a TaskFinding> {
    let its: Vec<&TaskFinding> = findings
        .iter()
        .filter(|finding| Some(finding.review.as_str()) == review)
        .collect();
    index
        .and_then(|index| its.get(index).copied())
        .or_else(|| its.iter().min_by_key(|one| weigh(&one.severity)).copied())
}

/// Whether the lines a comment quotes are no longer where it says: none where the diff was cut before them.
pub fn line_is_earlier(comment: &LineComment, diff: &FileDiff) -> Option<bool> {
    let old = comment.side == LineCommentSide::Old;
    let mut numbers: BTreeMap<i64, &str> = BTreeMap::new();
    for line in &diff.lines {
        let at = match line {
            DiffLine::Context(line) if old => Some((line.old, &line.text)),
            DiffLine::Context(line) => Some((line.new, &line.text)),
            DiffLine::Removed(line) if old => Some((line.old, &line.text)),
            DiffLine::Added(line) if !old => Some((line.new, &line.text)),
            _ => None,
        };
        if let Some((number, text)) = at {
            numbers.insert(number.get() as i64, text);
        }
    }
    let unsaid = if diff.truncated { None } else { Some(true) };
    let other = if old {
        QuotedLineKind::Added
    } else {
        QuotedLineKind::Removed
    };
    let mine = comment.code.iter().filter(|line| line.kind != other);
    for (number, line) in (comment.start..).zip(mine) {
        let Some(seen) = numbers.get(&number) else {
            return unsaid;
        };
        // As much of a line as a comment quotes, as JavaScript counts it.
        let units: Vec<u16> = seen.encode_utf16().take(LINE_TEXT).collect();
        if String::from_utf16_lossy(&units) != line.text {
            return Some(true);
        }
    }
    if numbers.contains_key(&comment.end) {
        Some(false)
    } else {
        unsaid
    }
}

/// How much of a line a comment quotes (the contract's `LINE_COMMENTS.lineText`).
const LINE_TEXT: usize = 2000;

/// What the change and its reviews are made of, so what was read of them is read again as they move.
fn moved_of(head: &ThreadSnapshot) -> String {
    let mut hash = DefaultHasher::new();
    for file in &head.task.files {
        (
            &file.path,
            file.add.get() as i64,
            file.del.get() as i64,
            file.uncommitted,
        )
            .hash(&mut hash);
    }
    for report in &head.reports {
        id_of(report).hash(&mut hash);
    }
    format!("{:x}", hash.finish())
}

impl Changes {
    pub fn new(
        workspace: Rc<Workspace>,
        comments: Comments,
        draft: &str,
        scope: &Scope,
    ) -> Changes {
        Changes {
            workspace,
            scope: scope.clone(),
            now: State::new(Now::default(), scope),
            reads: Rc::default(),
            comments,
            draft: draft.to_owned(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.now.read(|now| now.open)
    }

    /// Opens it, on a file or on the first.
    pub fn show(&self, path: Option<&str>) {
        self.now.update(|now| {
            if let Some(path) = path {
                now.selected = Some(path.to_owned());
            }
            now.asked = None;
            now.opened += u32::from(!now.open);
            now.open = true;
        });
    }

    /// Opens it on a review's findings, by its report: its worst first, or with `index`, that one.
    pub fn show_findings(&self, review: &str, index: Option<usize>) {
        // Read afresh, so it opens on where the finding is now.
        self.reads.borrow_mut().found = None;
        self.now.update(|now| {
            now.asked = Some(review.to_owned());
            now.wanted = Some(index);
            now.opened += 1;
            now.open = true;
        });
    }

    /// Opens it on one of the person's comments.
    pub fn show_comment(&self, id: &str, path: Option<&str>) {
        self.now.update(|now| now.comment = Some(id.to_owned()));
        self.show(path);
    }

    /// Opens it on one waiting in the composer: on its file, where the change still has it.
    pub fn show_waiting(&self, head: &ThreadSnapshot, id: &str, path: &str) {
        let there = head.task.files.iter().any(|file| file.path == path);
        self.show_comment(id, there.then_some(path));
    }

    pub fn close(&self) {
        self.now.update(|now| {
            now.open = false;
            now.comment = None;
        });
        // What it read is read again as it opens.
        let mut reads = self.reads.borrow_mut();
        reads.findings = None;
        reads.diff = None;
        reads.comments = None;
    }

    pub fn select(&self, path: &str) {
        self.now.update(|now| now.selected = Some(path.to_owned()));
    }

    pub fn go_to_finding(&self, id: &str) {
        self.now.update(|now| now.finding = Some(id.to_owned()));
    }

    pub fn retry(&self) {
        self.now.update(|now| now.attempt += 1);
    }

    /// Reads the comments sent again: once a message with some is accepted.
    pub fn reread(&self) {
        self.now.update(|now| now.reread += 1);
    }

    pub fn finding(&self) -> Option<String> {
        self.now.read(|now| now.finding.clone())
    }

    pub fn comment(&self) -> Option<String> {
        self.now.read(|now| now.comment.clone())
    }

    /// The file you're on: the one picked, else the first someone wrote, not a lockfile.
    pub fn selected(&self, head: &ThreadSnapshot) -> Option<String> {
        self.now.read(|now| now.selected.clone()).or_else(|| {
            let files = &head.task.files;
            files
                .iter()
                .find(|file| !is_generated(&file.path))
                .or(files.first())
                .map(|file| file.path.clone())
        })
    }

    pub fn findings(&self) -> Vec<TaskFinding> {
        let reads = self.reads.borrow();
        reads
            .found
            .as_ref()
            .map(|found| found.findings.clone())
            .unwrap_or_default()
    }

    /// The files its findings name that the change left alone.
    pub fn untouched(&self) -> Vec<String> {
        let mut paths: Vec<String> = Vec::new();
        for at in self.findings().into_iter().filter_map(|one| one.at) {
            if at.untouched && !paths.contains(&at.path) {
                paths.push(at.path);
            }
        }
        paths
    }

    pub fn sent(&self) -> Vec<LineCommentNow> {
        let reads = self.reads.borrow();
        reads
            .sent
            .as_ref()
            .map(|sent| sent.comments.clone())
            .unwrap_or_default()
    }

    /// A read of `key`, kept while it is the same.
    fn hold<T: 'static>(&self, held: &mut Option<Held<T>>, read: Read<T>) {
        if held.as_ref().is_some_and(|held| held.key == read.key) {
            return;
        }
        // Its own view alone draws what is read for it: nothing else in the window is drawn again as that comes.
        let told = self.scope.clone().apart();
        let read = read.stale_after(Some(0));
        *held = Some(Held {
            key: read.key.clone(),
            watch: self
                .workspace
                .reads()
                .watch(&read, true, move || told.changed()),
        });
    }

    fn diff_of(
        &self,
        name: &'static str,
        task_id: &str,
        path: &str,
        whole: bool,
        of: &str,
    ) -> Read<FileDiff> {
        Read::call::<calls::GetFileDiff>(
            ReadKey::new(name)
                .and(task_id)
                .and(path)
                .and(if whole { "whole" } else { "" })
                .and(of),
            GetFileDiffPayload {
                path: path.to_owned(),
                task_id: task_id.to_owned(),
                untouched: whole.then_some(true),
                extra: Default::default(),
            },
        )
    }

    /// Reads what it shows, as the task stands now: called as its screen draws.
    pub fn look(&self, head: &ThreadSnapshot) {
        self.place_drafts(head);
        let now = self.now.read(Now::clone);
        if !now.open {
            return;
        }
        let (task, moved) = (head.task.id.as_str(), moved_of(head));
        let mut reads = self.reads.borrow_mut();
        let reads = &mut *reads;
        let findings = Read::call::<calls::GetTaskFindings>(
            ReadKey::new("task-findings")
                .and(task)
                .and(&moved)
                .and(now.asked.as_deref().unwrap_or_default())
                .and(&now.opened.to_string()),
            GetTaskFindingsPayload {
                review: now.asked.clone(),
                task_id: task.to_owned(),
                extra: Default::default(),
            },
        );
        self.hold(&mut reads.findings, findings);
        let comments = Read::call::<calls::GetLineComments>(
            ReadKey::new("line-comments")
                .and(task)
                .and(&moved)
                .and(&format!("{}:{}", now.opened, now.reread)),
            GetLineCommentsPayload {
                task_id: task.to_owned(),
                extra: Default::default(),
            },
        );
        self.hold(&mut reads.comments, comments);
        if let Some(held) = &reads.comments
            && let Some(sent) = held.watch.data()
        {
            reads.sent = Some(sent);
        }
        let Some(held) = &reads.findings else { return };
        let mut selected = now.selected.clone();
        if let Some(found) = held.watch.data() {
            // Opened on a review: once what it found is read, its finding, in its file.
            if let Some(index) = now.wanted {
                let target = finding_for(&found.findings, found.review.as_deref(), index);
                let to = target.and_then(|one| Some(one.at.as_ref()?.path.clone()));
                selected = to.clone().or(selected);
                let finding = target.map(|one| one.id.clone());
                self.now.update(|now| {
                    now.wanted = None;
                    now.finding = finding.or(now.finding.take());
                    now.selected = to.or(now.selected.take());
                });
            }
            reads.found = Some(found);
        } else if held.watch.failed().is_some() {
            // Without them, the change shows as it would without a review.
            reads.found = None;
            if now.wanted.is_some() {
                self.now.update(|now| now.wanted = None);
            }
        } else if now.wanted.is_some() {
            // While it waits for the review's findings, the file it would open on isn't read the wrong way.
            return;
        }
        let first = || {
            let files = &head.task.files;
            files
                .iter()
                .find(|file| !is_generated(&file.path))
                .or(files.first())
                .map(|file| file.path.clone())
        };
        let Some(path) = selected.or_else(first) else {
            return;
        };
        // A file the change left alone that a finding names is read whole, every line unchanged.
        let whole = reads.found.as_ref().is_some_and(|found| {
            found
                .findings
                .iter()
                .filter_map(|one| one.at.as_ref())
                .any(|at| at.untouched && at.path == path)
        });
        let of = format!("{}:{moved}", now.attempt);
        self.hold(
            &mut reads.diff,
            self.diff_of("task-diff", task, &path, whole, &of),
        );
    }

    /// The selected file's diff: shown only once what was found is read for the same moment, so no note sits on lines it
    /// wasn't placed in.
    pub fn reading(&self) -> Reading {
        let reads = self.reads.borrow();
        let placed = reads
            .findings
            .as_ref()
            .is_some_and(|held| held.watch.data().is_some() || held.watch.failed().is_some());
        match reads.diff.as_ref().filter(|_| placed) {
            None => Reading::Loading,
            Some(held) => match (held.watch.data(), held.watch.failed()) {
                (Some(diff), _) => Reading::Ready(diff),
                (None, Some(failed)) => Reading::Failed(failed.words()),
                (None, None) => Reading::Loading,
            },
        }
    }

    /// The comments gathered on its lines that wait to go, each with its number among all that wait in the composer.
    pub fn waiting(&self) -> Vec<(usize, GatheredComment)> {
        self.comments
            .comments_of(&self.draft)
            .into_iter()
            .enumerate()
            .filter(|(_, one)| one.is_diff())
            .map(|(at, one)| (at + 1, one))
            .collect()
    }

    /// How many comments wait in the composer, on its lines or elsewhere.
    pub fn gathered(&self) -> usize {
        self.comments.comments_of(&self.draft).len()
    }

    /// Whether each waiting comment is still where it was made, as the change moves on.
    fn place_drafts(&self, head: &ThreadSnapshot) {
        let waiting = self.waiting();
        let mut reads = self.reads.borrow_mut();
        let mut paths: Vec<String> = Vec::new();
        for (_, one) in &waiting {
            if let CommentOn::Diff(spot) = &one.on
                && !paths.contains(&spot.line.path)
            {
                paths.push(spot.line.path.clone());
            }
        }
        reads.drafts.retain(|path, _| paths.contains(path));
        if paths.is_empty() {
            return;
        }
        let moved = moved_of(head);
        for path in &paths {
            let read = self.diff_of("draft-diff", &head.task.id, path, false, &moved);
            let mut held = reads.drafts.remove(path);
            self.hold(&mut held, read);
            reads.drafts.extend(held.map(|held| (path.clone(), held)));
        }
        let mut earlier: BTreeMap<String, bool> = BTreeMap::new();
        for (_, one) in &waiting {
            let CommentOn::Diff(spot) = &one.on else {
                continue;
            };
            let Some(held) = reads.drafts.get(&spot.line.path) else {
                continue;
            };
            let gone = held.watch.failed().is_some_and(|failed| {
                refusal_of(failed.error()).is_some_and(|refusal| refusal.is("NotFound", &[]))
            });
            let state = match held.watch.data() {
                Some(diff) => line_is_earlier(&spot.line, &diff),
                None => gone.then_some(true),
            };
            earlier.extend(state.map(|state| (one.id.clone(), state)));
        }
        drop(reads);
        if !earlier.is_empty() {
            self.comments.mark_earlier(&self.draft, &earlier);
        }
    }

    /// Gathers a comment on its lines, to go with the next message.
    pub fn add(&self, line: LineComment) {
        let note = line.note.clone();
        let id = command_id();
        self.comments.gather(
            &self.draft,
            GatheredComment::new(&id, &note, CommentOn::Diff(DiffSpot { line })),
        );
    }

    pub fn edit(&self, id: &str, note: &str) {
        self.comments.rewrite(&self.draft, id, note, None);
    }

    pub fn remove(&self, id: &str) {
        self.comments.drop_comment(&self.draft, id);
    }
}

/// The last command that ended, which may have rewritten a file it changed without naming it.
pub fn ran_last(items: &[ThreadItem]) -> String {
    items
        .iter()
        .rev()
        .find(
            |item| matches!(item, ThreadItem::ToolCallItem(call) if call.content.output.is_some()),
        )
        .map(|item| id_of(item).to_owned())
        .unwrap_or_default()
}
