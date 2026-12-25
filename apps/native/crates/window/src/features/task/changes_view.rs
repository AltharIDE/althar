//! What a task changed, over its window (`TaskView.tsx`'s `ChangeView`): its files, the selected one's diff, what the
//! reviews found and the person's comments, as [`Changes`] reads them.

use std::rc::Rc;

use althar_contract::{
    ChangedFileStatus as WireStatus, DiffLine as WireLine, FileSide, LineComment, LineCommentSide,
    QuotedLine, QuotedLineKind, ReviewSeverity, TaskFinding, TaskFindingState, TaskPhase,
    ThreadSnapshot,
};
use althar_kit_outputs::{
    ChangeView, ChangeViewMarkdown, ChangeViewProps, ChangedFileStatus, CommentSide, CommentState,
    FileView, Lights, QuotedKind, ViewedComment, ViewedFile, ViewedFinding,
};
use althar_kit_reads::diff::DiffLine;
use althar_kit_reads::finding_note::{FindingWeight, NotedFinding, NotedFindingState};
use althar_kit_reads::markdown::{DrawImage, FileImage};
use gpui_kit::{AnyElement, App, SharedString, Window};
use jiff::Timestamp;

use super::changes::{Changes, Reading, ran_last};
use super::model::TaskModel;
use crate::shared::code::kept_lines::lines_of;
use crate::shared::composer::comments::CommentOn;
use crate::shared::composer::kit::commented_lines;
use crate::shared::files::address::FileAsked;
use crate::shared::files::own_app::{OwnApp, viewed_in};
use crate::shared::files::viewing::{Versions, file_viewer, shows};
use crate::shared::tasks::is_generated;
use crate::shared::words::ago;

/// A line as the runtime gives it, as the kit draws it.
fn line_of(line: &WireLine) -> DiffLine {
    match line {
        WireLine::Hunk(line) => DiffLine::Hunk {
            text: line.text.clone(),
        },
        WireLine::Context(line) => DiffLine::Context {
            old: line.old.get() as u32,
            new: line.new.get() as u32,
            text: line.text.clone(),
        },
        WireLine::Added(line) => DiffLine::Added {
            new: line.new.get() as u32,
            text: line.text.clone(),
            changed: line.changed.clone().unwrap_or_default(),
        },
        WireLine::Removed(line) => DiffLine::Removed {
            old: line.old.get() as u32,
            text: line.text.clone(),
            changed: line.changed.clone().unwrap_or_default(),
        },
    }
}

fn weight_of(severity: ReviewSeverity) -> FindingWeight {
    match severity {
        ReviewSeverity::Blocking => FindingWeight::Blocking,
        ReviewSeverity::Major => FindingWeight::Major,
        ReviewSeverity::Minor => FindingWeight::Minor,
        _ => FindingWeight::Nit,
    }
}

/// A finding as the runtime gives it, as the Changes view shows it.
fn finding_of(finding: TaskFinding) -> ViewedFinding {
    let (path, line) = finding.at.map_or((None, None), |at| {
        (Some(at.path.into()), at.line.map(|line| line.get() as u32))
    });
    ViewedFinding {
        noted: NotedFinding {
            id: finding.id.into(),
            weight: weight_of(finding.severity),
            title: finding.title,
            claim: finding.claim,
            state: match finding.state {
                TaskFindingState::Fixed => NotedFindingState::Fixed,
                TaskFindingState::SetAside => NotedFindingState::SetAside,
                _ => NotedFindingState::Open,
            },
            reason: finding.reason,
            commit: finding.commit,
        },
        path,
        line,
    }
}

/// The comments on its lines: those waiting to go, by their number in the composer, then those sent.
fn comments_of(changes: &Changes, now: Timestamp) -> Vec<ViewedComment> {
    let waiting = changes.waiting().into_iter().filter_map(|(n, one)| {
        let CommentOn::Diff(spot) = one.on else {
            return None;
        };
        let line = spot.line;
        Some(ViewedComment {
            id: one.id.into(),
            lines: commented_lines(line.side, line.start, line.end, line.under, &line.code),
            path: line.path.into(),
            note: one.note.into(),
            state: CommentState::Draft,
            n: Some(n as u32),
            line: (!one.earlier).then_some(line.end as u32),
            sent_at: None,
        })
    });
    let sent = changes.sent().into_iter().map(|one| ViewedComment {
        // The line it goes under: the last of its lines, where its first is now.
        line: one
            .at
            .as_ref()
            .map(|at| (at.line.get() as i64 + one.end - one.start) as u32),
        lines: commented_lines(one.side, one.start, one.end, one.under, &one.code),
        id: one.id.into(),
        path: one.path.into(),
        note: one.note.into(),
        state: if one.addressed {
            CommentState::Addressed
        } else {
            CommentState::Sent
        },
        n: None,
        sent_at: Some(ago(&one.sent_at, now).into()),
    });
    waiting.chain(sent).collect()
}

/// A comment written on lines picked, as it goes to the lead.
fn written(comment: althar_kit_outputs::NewComment) -> LineComment {
    let lines = comment.lines;
    LineComment {
        code: lines
            .code
            .into_iter()
            .map(|line| QuotedLine {
                kind: match line.kind {
                    QuotedKind::Added => QuotedLineKind::Added,
                    QuotedKind::Removed => QuotedLineKind::Removed,
                    QuotedKind::Context => QuotedLineKind::Context,
                },
                text: line.text.to_string(),
                extra: Default::default(),
            })
            .collect(),
        start: i64::from(lines.start),
        end: i64::from(lines.end),
        under: lines.under.map(i64::from),
        side: match lines.side {
            CommentSide::Old => LineCommentSide::Old,
            CommentSide::New => LineCommentSide::New,
        },
        note: comment.note.to_string(),
        path: comment.path.to_string(),
        extra: Default::default(),
    }
}

/// The files it lists: those the change has, those a finding names that it left alone, and those a refused undo is about.
fn files_of(head: &ThreadSnapshot, untouched: &[String], refused: &[String]) -> Vec<ViewedFile> {
    let mut files: Vec<ViewedFile> = head
        .task
        .files
        .iter()
        .map(|file| ViewedFile {
            path: file.path.clone().into(),
            from: file.from.clone().map(Into::into),
            status: match file.status {
                WireStatus::Added => ChangedFileStatus::Added,
                WireStatus::Deleted => ChangedFileStatus::Deleted,
                WireStatus::Renamed => ChangedFileStatus::Renamed,
                _ => ChangedFileStatus::Modified,
            },
            add: file.add.get() as u32,
            del: file.del.get() as u32,
            binary: file.binary,
            uncommitted: file.uncommitted,
            generated: is_generated(&file.path),
            untouched: false,
        })
        .collect();
    let named = untouched
        .iter()
        .map(|path| (path, true))
        .chain(refused.iter().map(|path| (path, false)));
    for (path, untouched) in named {
        if !files.iter().any(|file| file.path == *path) {
            files.push(ViewedFile {
                path: path.clone().into(),
                from: None,
                status: ChangedFileStatus::Modified,
                add: 0,
                del: 0,
                binary: false,
                uncommitted: false,
                generated: false,
                untouched,
            });
        }
    }
    files
}

/// The line of the selected file an editor opens at: the finding you're on, else its first change.
pub fn editor_line(changes: &Changes, path: &str) -> Option<i64> {
    let finding = changes.finding();
    let on = changes
        .findings()
        .into_iter()
        .filter(|one| Some(&one.id) == finding.as_ref())
        .filter_map(|one| one.at)
        .find(|at| at.path == path)
        .and_then(|at| at.line)
        .map(|line| line.get() as i64);
    on.or_else(|| match changes.reading() {
        Reading::Ready(diff) => diff.lines.iter().find_map(|line| match line {
            WireLine::Added(line) => Some(line.new.get() as i64),
            WireLine::Removed(line) => Some(line.old.get() as i64),
            _ => None,
        }),
        _ => None,
    })
}

/// Opens a file a markdown page links to that isn't in the change, in the person's editor.
pub type OpenPath = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// Where its files open outside Althar.
#[derive(Default)]
pub struct OpensIn {
    /// The button for the person's editor, and what opens a file in it.
    pub actions: Option<AnyElement>,
    pub open: Option<OpenPath>,
    /// The app each kind of file has, where they are on this computer.
    pub own_app: Option<Rc<OwnApp>>,
}

/// What the task changed, over its window, while it is open.
pub fn changes(
    head: &ThreadSnapshot,
    model: &Rc<TaskModel>,
    refused: &[String],
    now: Timestamp,
    opens_in: OpensIn,
    image: Option<DrawImage<FileImage>>,
) -> Option<ChangeView> {
    let OpensIn {
        actions,
        open,
        own_app,
    } = opens_in;
    let changes = model.changes();
    changes.look(head);
    if !changes.is_open() {
        return None;
    }
    let files = files_of(head, &changes.untouched(), refused);
    let sending = model
        .conversation()
        .busy()
        .contains(super::model::presses::COMMENTS);
    let props = ChangeViewProps {
        branch: head.task.branch.clone().unwrap_or_default().into(),
        base: head.task.base_ref.as_deref().map(|base| {
            base.strip_prefix("origin/")
                .unwrap_or(base)
                .to_owned()
                .into()
        }),
        files,
        selected: changes.selected(head).map(Into::into),
        view: Some(match changes.reading() {
            Reading::Loading => FileView::Loading,
            Reading::Failed(message) => FileView::Failed {
                message: Some(message.into()),
            },
            Reading::Ready(diff) => FileView::Ready {
                lines: lines_of(&diff, |diff| diff.lines.iter().map(line_of).collect()),
                truncated: diff.truncated,
                whole: diff.whole == Some(true),
            },
        }),
        findings: changes.findings().into_iter().map(finding_of).collect(),
        finding: changes.finding().map(Into::into),
        comments: comments_of(changes, now),
        comment: changes.comment().map(Into::into),
        next_comment_number: Some(changes.gathered() as u32 + 1),
        sending_comments: sending,
        memory: Some(format!("changes:{}", head.task.id).into()),
        // Under the window's bar everywhere, as the renderer has it.
        lights: Lights::Space,
    };
    let does = || changes.clone();
    let (selects, closes, retries, goes) = (does(), does(), does(), does());
    let (edits, removes, sends) = (does(), does(), model.clone());
    let mut view = ChangeView::new(
        "task-changes",
        props,
        move |path, _, _| selects.select(path),
        move |_, _| closes.close(),
    )
    .on_retry(move |_, _| retries.retry())
    .on_finding(move |id, _, _| goes.go_to_finding(id))
    .on_edit_comment(move |id, note, _, _| edits.edit(id, note))
    .on_remove_comment(move |id, _, _| removes.remove(id))
    .on_send_comments(move |_, _| sends.send_comments())
    .markdown(ChangeViewMarkdown { open, image });
    if head.task.phase != Some(TaskPhase::Settled) {
        let adds = does();
        view = view.on_comment(move |comment, _, _| adds.add(written(comment)));
    }
    // A picture, a PDF, a workbook: as it was before the task, and as it is now.
    let (workspace, thread) = (model.workspace().clone(), head.thread_id.clone());
    let version = ran_last(&model.items());
    view = view.viewer(move |file, window, cx| {
        if !shows(&file.path, cx) {
            return None;
        }
        let asked = |path: &str| FileAsked {
            thread_id: thread.clone(),
            path: path.to_owned(),
            ..FileAsked::default()
        };
        // One it deleted is there no more for its app to open.
        let in_app = viewed_in(own_app.as_ref(), &file.path)
            .filter(|_| file.status != ChangedFileStatus::Deleted);
        let versions = Versions {
            file: (file.status != ChangedFileStatus::Deleted).then(|| FileAsked {
                version: Some(format!("{}:{}:{version}", file.add, file.del)),
                ..asked(&file.path)
            }),
            before: (file.status != ChangedFileStatus::Added && !file.untouched).then(|| {
                FileAsked {
                    side: Some(FileSide::Before),
                    ..asked(file.from.as_ref().unwrap_or(&file.path))
                }
            }),
            unopened: in_app.as_ref().is_some_and(|app| app.unopened),
        };
        let id = SharedString::from(format!("changed-file:{}", file.path));
        let opens = in_app.map(|app| app.opens);
        Some(file_viewer(id, &workspace, versions, opens, window, cx))
    });
    if let Some(actions) = actions {
        view = view.actions(actions);
    }
    Some(view)
}
