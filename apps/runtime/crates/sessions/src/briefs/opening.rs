//! What a session starts with, however it came to (`openingBrief`, packages/runtime/src/sessions/briefs/briefs.ts): started,
//! switched to, or fresh after a loss or a move. A chat's that waits or is carried on is left for its first turn to write,
//! so a long thread is read once, and not at all while it waits.

use althar_record::rusqlite::{Connection, params};
use althar_rt_store::ReadError;
use althar_rt_store::items::said_items::UNREAD;
use althar_rt_store::reads::first;

use super::compact::COMPACT;
use super::{AsideState, SessionBriefs, aside_state};
use crate::retries::went_back;
use crate::state::thread::{Brief, TaskThread, ThreadContext, Why};

/// Why a chat's light brief is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatWhy {
    /// As any session's.
    Of(Why),
    /// A start on a thread that has a conversation already ([`carried_on`]).
    Resume,
}

impl ChatWhy {
    /// Whether the one before it is gone with what it knew, so its own thread is told again.
    pub(super) fn goes_on(&self) -> bool {
        !matches!(self, Self::Of(Why::Start | Why::Compaction))
    }
}

/// Which of the chats briefed lightly a task is.
pub(super) enum LightChat {
    /// An artifact's own, about its artifact, never a task's work, nor an aside of the coordinator's.
    Artifact(Option<String>),
    /// One with no project, on the person's own computer: it is only ever a chat, with no project to brief it on.
    Computer,
    /// An aside the person started, still one: a quick word, not a task's work.
    Aside(AsideState),
}

/// Which light chat a task is, if one.
pub(super) fn light_chat(
    connection: &Connection,
    task_id: &str,
) -> Result<Option<LightChat>, ReadError> {
    let task: Option<(bool, Option<String>, String)> = first(
        connection,
        "SELECT k.artifact_chat, k.artifact_canvas_id, p.kind FROM tasks k JOIN projects p ON p.id = k.project_id WHERE k.id = ?1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let (artifact, canvas_id, project_kind) = task.unwrap_or_default();
    if artifact {
        return Ok(Some(LightChat::Artifact(canvas_id)));
    }
    if project_kind == "computer" {
        return Ok(Some(LightChat::Computer));
    }
    let aside = aside_state(connection, task_id)?;
    Ok(aside.aside.then_some(LightChat::Aside(aside)))
}

/// Why a chat's brief is written, where a session starts on it: resumed where its thread has a conversation already, whatever
/// ended the session before (Althar restarting, a stop, a crash, let go when idle), as the new one knows none of it. Only
/// what the thread's replay would say counts: not what the person undid or took back, nor what waits for the turn to say.
/// One brought in from another tool starts as such, its brief replaying it from the first.
pub(super) fn carried_on(
    connection: &Connection,
    thread: &TaskThread,
    why: &Why,
) -> Result<ChatWhy, ReadError> {
    if *why != Why::Start {
        return Ok(ChatWhy::Of(why.clone()));
    }
    let said = format!(
        "SELECT 1 FROM thread_items i WHERE i.thread_id = ?1 AND i.kind IN ('user_message', 'agent_message', 'tool_call', 'question')
          AND i.undone_at IS NULL
          AND NOT EXISTS (SELECT 1 FROM user_inputs u WHERE u.id = i.user_input_id AND u.state IN {UNREAD})
          AND NOT EXISTS (SELECT 1 FROM brought_in b WHERE b.task_id = ?2 AND b.kind = 'conversation')
        LIMIT 1"
    );
    let said: Option<i64> = first(
        connection,
        &said,
        [&thread.thread_id, &thread.task_id],
        |row| row.get(0),
    )?;
    Ok(said.map_or(ChatWhy::Of(Why::Start), |_| ChatWhy::Resume))
}

/// Whether a chat's own request, the one it was opened with, is still to be done, which its brief asks for with nothing said:
/// no turn has had it yet, or every one that did failed, whatever it said before it did. One that ended any other way, done
/// or stopped by the person, leaves nothing of it, nor does what they undid. One opened with none asks for nothing, whatever
/// became of what was said.
fn asks_itself(connection: &Connection, thread: &TaskThread) -> Result<bool, ReadError> {
    if (thread.asked.request.as_deref())
        .is_none_or(|request| althar_kit::js::trim(request).is_empty())
    {
        return Ok(false);
    }
    let asks = "SELECT count(*) = 0 OR (coalesce(sum(own AND state = 'failed'), 0) > 0 AND coalesce(sum(own AND state != 'failed'), 0) = 0)
      FROM (SELECT state, undone_at IS NULL AND prompt IS NOT ?2 AS own FROM turn_deliveries WHERE thread_id = ?1)";
    let asks = first(connection, asks, [&thread.thread_id, COMPACT], |row| {
        row.get(0)
    })?;
    Ok(asks.unwrap_or(true))
}

/// What a session starts with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opening {
    /// Empty where its first turn writes it (`carries_on`).
    pub text: String,
    /// Why it was started, for its words, where its first turn writes them.
    pub carries_on: Option<Why>,
    /// It waits for what is asked next, and starts nothing on its own.
    pub waits_for_words: bool,
}

impl From<String> for Opening {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

impl From<Opening> for Brief {
    fn from(opening: Opening) -> Self {
        Self {
            text: opening.text,
            carries_on: opening.carries_on,
            waits_for_words: opening.waits_for_words,
            ..Self::default()
        }
    }
}

/// What a chat starts with, where its first turn writes it; none where its brief is written now, as any other session's.
fn chat_opens(
    connection: &Connection,
    thread: &TaskThread,
    why: Why,
    goes_on: bool,
) -> Result<Option<Opening>, ReadError> {
    let Some(chat) = light_chat(connection, &thread.task_id)? else {
        return Ok(None);
    };
    let replays = carried_on(connection, thread, &Why::Start)? == ChatWhy::Resume;
    let owed = goes_on || asks_itself(connection, thread)?;
    // One brought in from another tool is its own first session's to read, and starts as it always has.
    let brought = || match chat {
        LightChat::Aside(aside) => Ok(aside.brought),
        _ => aside_state(connection, &thread.task_id).map(|aside| aside.brought),
    };
    if !replays && (owed || brought()?) {
        return Ok(None);
    }
    // With nothing to take over, one switched to carries the chat on as one started does.
    let starts = !owed && (matches!(why, Why::Takeover { .. }) || !replays);
    Ok(Some(Opening {
        text: String::new(),
        carries_on: Some(if starts { Why::Start } else { why }),
        waits_for_words: !owed,
    }))
}

/// A session being replaced, as it stood.
#[derive(Clone, Debug, Default)]
pub struct Replaced {
    pub session_id: String,
    /// It was about to begin what it was asked: its brief was still to go out, and waited for nobody's words.
    pub begins: bool,
    /// The turn the replacing itself cut short (`turn_at`); a compaction cut says nothing of the one before.
    pub cut: Option<String>,
}

/// Whether a session being replaced leaves undone what it was asked: it was about to begin it, its last turn failed, or the
/// replacing itself cut that very turn short. One done, stopped by the person before, or given no turn yet leaves nothing;
/// nor does what went back to the queue, which asks for itself, or was taken back from there; nor a goal's own round, which
/// its goal asks for again, once resumed where it is blocked. Gone by the time it is replaced, only a last turn that failed
/// is left, whichever session's it was.
fn is_left_undone(
    connection: &Connection,
    thread_id: &str,
    replaced: Option<&Replaced>,
) -> Result<bool, ReadError> {
    if replaced.is_some_and(|replaced| replaced.begins) {
        return Ok(true);
    }
    let last = format!(
        "SELECT d.id, d.state, d.provider_session_id, {} OR d.goal_round = 1
        FROM turn_deliveries d
        WHERE d.thread_id = ?1 AND d.undone_at IS NULL AND d.prompt IS NOT ?2
        ORDER BY d.requested_at DESC, d.rowid DESC LIMIT 1",
        went_back()
    );
    let last: Option<(String, String, String, bool)> =
        first(connection, &last, [thread_id, COMPACT], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?;
    let Some((id, state, session_id, false)) = last else {
        return Ok(false);
    };
    if replaced.is_some_and(|replaced| replaced.session_id != session_id) {
        return Ok(false);
    }
    let cut = replaced.and_then(|replaced| replaced.cut.as_ref());
    Ok(state == "failed" || (cut == Some(&id) && state != "completed"))
}

/// The turn a session is at, if any, a compaction too.
pub fn turn_at(connection: &Connection, session_id: &str) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT id FROM turn_deliveries WHERE provider_session_id = ?1 AND state IN ('pending', 'delivered')
        ORDER BY requested_at DESC, rowid DESC LIMIT 1",
        params![session_id],
        |row| row.get(0),
    )
}

impl SessionBriefs {
    /// What a session starts with. A chat's waits for what is asked next, whichever way it started, with a conversation to
    /// replay or none, unless work it was asked for is left undone (`goes_on`: Try again, or [`Self::left_undone`]) or it is
    /// yet to do what it was opened for: anything else its thread says was asked, and mostly done, before. Decided here alone,
    /// for every start.
    pub async fn opening_brief(
        &self,
        thread: &ThreadContext,
        why: &Why,
        goes_on: bool,
    ) -> Result<Opening, ReadError> {
        if let ThreadContext::Task(task) = thread
            && task.helper.is_none()
            && task.review.is_none()
        {
            let (task, starting) = (task.clone(), why.clone());
            let opens =
                self.read(move |connection| chat_opens(connection, &task, starting, goes_on));
            if let Some(opening) = opens.await? {
                return Ok(opening);
            }
        }
        self.brief_for(thread, why).await.map(Opening::from)
    }

    /// Whether a session being replaced, if one still ran, leaves undone what it was asked ([`is_left_undone`]).
    pub async fn left_undone(
        &self,
        thread_id: &str,
        replaced: Option<Replaced>,
    ) -> Result<bool, ReadError> {
        let thread_id = thread_id.to_owned();
        let left =
            self.read(move |connection| is_left_undone(connection, &thread_id, replaced.as_ref()));
        left.await
    }
}
