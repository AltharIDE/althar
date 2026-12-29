//! The conversation as a brief carries it: its last part word for word, and before that, in short, everything the person
//! said and the start of each reply, with the tasks, issues and questions that came of it. Althar writes the short part
//! from its records, with no agent, so no handover waits for one: it is each line cut, the person's longer than the rest,
//! the newest kept where all of it doesn't fit.

use althar_domain::ThreadItemKind;
use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::items::transcript::{Saying, last_within, pieces_of, transcript_lines};

use super::cut;

/// How many of the conversation's last messages a handover's brief carries word for word, and in how many characters at
/// most.
const RECENT_MESSAGES: usize = 12;
const RECENT_BUDGET: usize = 16_000;

/// How much of the conversation before the last messages a brief carries in short, and how much of each line.
const EARLIER_BUDGET: usize = 20_000;
const EARLIER_PERSON: usize = 500;
const EARLIER_REST: usize = 200;

/// What the short account of the earlier conversation says: what was said and asked, and what came of it. Not tool calls.
const EARLIER_KINDS: [ThreadItemKind; 8] = [
    ThreadItemKind::UserMessage,
    ThreadItemKind::AgentMessage,
    ThreadItemKind::Question,
    ThreadItemKind::Task,
    ThreadItemKind::IssueDraft,
    ThreadItemKind::IssueChanges,
    ThreadItemKind::ReviewDraft,
    ThreadItemKind::TaskAsk,
];

/// What a brief carries of the conversation word for word: its last part, within a budget, at most so many lines, of these
/// kinds.
#[derive(Clone, Copy, Debug)]
pub struct Recent {
    pub budget: usize,
    pub last: Option<usize>,
    pub kinds: Option<&'static [ThreadItemKind]>,
}

/// What a session recovering a lost session carries of the conversation word for word: its last few messages.
pub const HANDED_OVER: Recent = Recent {
    budget: RECENT_BUDGET,
    last: Some(RECENT_MESSAGES),
    kinds: Some(&[
        ThreadItemKind::UserMessage,
        ThreadItemKind::AgentMessage,
        ThreadItemKind::Question,
    ]),
};

/// The conversation's sections.
pub fn conversation(
    connection: &Connection,
    thread_id: &str,
    recent: Recent,
) -> Result<Vec<String>, ReadError> {
    // What waits for the fresh session is its first turn's message, said there.
    let saying = Saying {
        agent: Some("you"),
        waiting: false,
    };
    let lines = transcript_lines(connection, thread_id, saying)?;
    let shown: Vec<(usize, String)> = (lines.iter().enumerate())
        .filter(|(_, line)| recent.kinds.is_none_or(|kinds| kinds.contains(&line.kind)))
        .flat_map(|(at, line)| {
            let pieces = pieces_of(&line.text, recent.budget);
            pieces.into_iter().map(move |piece| (at, piece))
        })
        .collect();
    let omitted = last_within(
        shown.iter().map(|(_, text)| text.as_str()),
        recent.budget,
        recent.last,
    );
    let kept = shown.get(omitted..).unwrap_or_default();
    // In short, whole lines from before the first kept: a line kept in part is there word for word.
    let before = kept.first().map_or(lines.len(), |(at, _)| *at);
    let short: Vec<String> = (lines.iter().take(before))
        .filter(|line| EARLIER_KINDS.contains(&line.kind))
        .map(|line| {
            let most = if line.kind == ThreadItemKind::UserMessage {
                EARLIER_PERSON
            } else {
                EARLIER_REST
            };
            cut(&line.text, most).replace('\n', " ")
        })
        .collect();
    let left = last_within(short.iter().map(String::as_str), EARLIER_BUDGET, None);
    let earlier = short.get(left..).unwrap_or_default();
    let mut sections = Vec::new();
    if !earlier.is_empty() {
        let left = if left > 0 {
            format!(" (the {left} lines before these are left out)")
        } else {
            String::new()
        };
        sections.push(format!("Earlier in the conversation, in short, oldest first: what the person said, the start of each \
            reply, and what came of it{left}. read_thread has each of them whole:\n{}", earlier.join("\n")));
    }
    if kept.is_empty() {
        sections.push("The conversation has no messages yet.".to_owned());
    } else {
        let left = if omitted > 0 {
            let where_ = if earlier.is_empty() {
                "left out"
            } else {
                "in short above"
            };
            format!(" (the {omitted} before them are {where_})")
        } else {
            String::new()
        };
        let kept: Vec<&str> = kept.iter().map(|(_, text)| text.as_str()).collect();
        sections.push(format!(
            "The last messages of the conversation, oldest first{left}:\n{}",
            kept.join("\n")
        ));
    }
    Ok(sections)
}
