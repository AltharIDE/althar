//! What several briefs hold: the thread so far, the project's notes, how a session took over, and what is said of
//! canvases.

use althar_record::rusqlite::Connection;
use althar_rt_place::roles::with_role;
use althar_rt_store::ReadError;
use althar_rt_store::items::transcript::{Part, Saying, transcript};
use althar_rt_store::notes::notes_of;

use super::record::overview::notes_section;
use crate::state::thread::{Asked, TaskRepository, Why};

/// How much of its thread a brief carries, in characters.
pub(super) const PROMPT_BUDGET: usize = 60_000;

/// What a lead's and the coordinator's brief says of canvases: when to draw one, and to look before saying it's done.
pub(super) const CANVAS_BRIEF: &str = "The project keeps canvases: what you draw for the person to look at again, iterate on, compare or pass \
    on, such as a mockup, a set of directions to choose between, a chart of results, a diagram to come back \
    to or a page that explains a flow. Write its files in .althar/canvases/<name>/ in your folder with your \
    own tools and publish them with canvas_publish; it opens beside the conversation as a new version every \
    lead and the coordinator can get. What the person reads once belongs in your reply, and a diagram that \
    only explains it in a mermaid block there. Before you change a canvas, canvas_list, then canvas_get it \
    and canvas_read its comments; resolve those your version answers. An HTML canvas is a page of its own: \
    link its files relatively (style.css, never /style.css). Designs to compare side by side (screens, \
    states, sizes, directions) go on one canvas of boards, its entry canvas.json, each board a page of the \
    canvas at its own size; when the person points at a part of a board and says what to change, change that \
    board and publish again.";

/// How an agent looks at what it draws: Althar's own headless drawing, never a browser or a server of its own.
pub(super) const CANVAS_LOOK: &str = "Look at what you draw with canvas_look before you say it is done: it draws a board at its own size, or a \
    page, SVG or picture of the canvas, from your copy as it stands, published or not, headless, and gives it \
    back as a picture. It doesn’t draw Markdown or Mermaid yet: for those, read the words you wrote. That is \
    the way to look: never start a server of your own (python -m http.server and the like) or open a browser \
    to see a canvas, your own or a Playwright MCP’s, which opens a window on the person’s screen. To see a \
    page served on this computer, a dev server’s say, use the screenshot tool, which Althar draws headless \
    too.";

/// How a session that sees the person's page treats how it is shown.
pub const PAGE_VIEW_BRIEF: &str = "If you temporarily zoom the page or change its viewport to inspect or interact with it, remember the \
    previous settings and restore them as soon as that browser work is done, before replying or finishing a \
    step, even after a failed attempt. Undo temporary zoom styles you applied through page_evaluate too. Keep \
    a view the person explicitly chose or asked you to leave in place.";

/// The thread so far, for a brief, oldest first, within the prompt's budget: what waits in its queue the turn says itself.
pub(super) fn thread_so_far(
    connection: &Connection,
    thread_id: &str,
) -> Result<Vec<String>, ReadError> {
    let part = Part {
        saying: Saying {
            agent: None,
            waiting: false,
        },
        ..Part::default()
    };
    let record = transcript(connection, thread_id, PROMPT_BUDGET, part)?;
    if record.text.is_empty() {
        return Ok(Vec::new());
    }
    let opens = if record.omitted > 0 {
        format!(
            "The thread so far, oldest first (the {} earliest items are left out):",
            record.omitted
        )
    } else {
        "The thread so far, oldest first:".to_owned()
    };
    Ok(vec![opens, record.text])
}

/// The project's notes, for a brief that says nothing where there are none.
pub(super) fn notes(
    connection: &Connection,
    project_id: &str,
) -> Result<Option<String>, ReadError> {
    let notes = notes_of(connection, project_id)?;
    Ok((!notes.is_empty()).then(|| notes_section(&notes)))
}

/// What the task is, as a brief opens with it: `Task: Rename the header`, and its description.
pub(super) fn named(opens: &str, asked: &Asked) -> String {
    let title = &asked.title;
    if asked.description.is_empty() {
        format!("{opens}: {title}")
    } else {
        format!("{opens}: {title}\n\n{}", asked.description)
    }
}

/// Why a quick chat's session was started afresh.
pub(super) fn afresh(why: &Why) -> &'static str {
    match why {
        Why::Handover { lost: true } => "because the session before was lost",
        Why::Handover { lost: false } => "because its folder moved",
        _ => "to carry on the conversation",
    }
}

/// A repository by its name, with what it is to the project.
pub(super) fn role(repository: &TaskRepository) -> String {
    with_role(&repository.name, &repository.role)
}

/// A commit as a brief names it.
pub(super) fn short(commit: &str) -> &str {
    commit.get(..12).unwrap_or(commit)
}

/// A list, a line each.
pub(super) fn listed<T>(all: &[T], line: impl Fn(&T) -> String) -> String {
    all.iter().map(line).collect::<Vec<_>>().join("\n")
}
