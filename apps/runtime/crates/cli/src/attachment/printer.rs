//! What an attached session prints of its thread (apps/cli/src/attachment/attachmentPrinter.ts): each item's text as it
//! grows, never twice, whoever is at work, and what waits on the person.

use std::collections::{HashSet, VecDeque};

use althar_contract::{
    HeardAttentionRequest, HeardEventStreaming, HeardEventStreamingKind, ThreadItem, ThreadSnapshot,
};
use althar_kit::js;

use crate::terminal::terminal_text;

/// How many items are kept to tell what of each was printed.
const KEPT: usize = 500;
/// How much of an item is printed, in UTF-16 units.
const MOST: usize = 65_536;

#[derive(Default)]
pub struct Printer {
    /// What was printed of each item, by its id, the one longest unchanged first.
    seen: VecDeque<(String, String)>,
    version: Option<Option<i64>>,
    session: Option<String>,
    attention: HashSet<String>,
    active: Option<String>,
}

impl Printer {
    fn text(&mut self, id: &str, value: &str, prefix: &str) -> String {
        let cut;
        let value = if js::length(value) > MOST {
            let shown = js::slice_to(value, MOST);
            cut = format!("{shown}\n[Item truncated; view its full contents in the desktop.]");
            &cut
        } else {
            value
        };
        let at = self.seen.iter().position(|(seen, _)| seen == id);
        if at.is_some_and(|at| self.seen[at].1.starts_with(value)) {
            return String::new();
        }
        let before = at
            .and_then(|at| self.seen.remove(at))
            .map(|(_, before)| before);
        self.seen.push_back((id.to_owned(), value.to_owned()));
        if self.seen.len() > KEPT {
            self.seen.pop_front();
        }
        let was_active = self.active.as_deref() == Some(id);
        self.active = Some(id.to_owned());
        match before {
            None => format!("\n{prefix}{}", terminal_text(value)),
            Some(before) => match value.strip_prefix(before.as_str()) {
                Some(more) if was_active => terminal_text(more),
                Some(more) => format!("\n[continued] {}", terminal_text(more)),
                None => format!("\n[revised] {}", terminal_text(value)),
            },
        }
    }

    pub fn streaming(&mut self, event: &HeardEventStreaming) -> String {
        let is_thought = event.kind == HeardEventStreamingKind::AgentThought;
        self.text(
            &event.item_id,
            &event.text,
            if is_thought { "· " } else { "" },
        )
    }

    pub fn snapshot(&mut self, snapshot: &ThreadSnapshot) -> String {
        let mut out = String::new();
        if self
            .version
            .is_some_and(|version| version != snapshot.conversation_version)
        {
            self.seen.clear();
            out += "\n[Conversation changed; refreshed]\n";
        }
        self.version = Some(snapshot.conversation_version);
        let state = match &snapshot.session {
            None => "No agent is running.".to_owned(),
            Some(session) => format!("{}: {}", session.agent_name, session.state.as_str()),
        };
        if self.session.as_ref() != Some(&state) {
            self.active = None;
            out += &format!("\n● {}\n", terminal_text(&state));
            self.session = Some(state);
        }
        for item in &snapshot.items {
            out += &match item {
                ThreadItem::AgentTextItem(item) => {
                    let is_thought = item.kind.as_str() == "agent_thought";
                    self.text(
                        &item.id,
                        &item.content.text,
                        if is_thought { "· " } else { "" },
                    )
                }
                ThreadItem::UserMessageItem(item) => {
                    self.text(&item.id, &item.content.text, "You: ")
                }
                ThreadItem::ToolCallItem(item) => {
                    let said = format!("{}: {}", item.content.status.as_str(), item.content.title);
                    self.text(&item.id, &said, "→ ")
                }
                ThreadItem::NoticeItem(item) => {
                    let more = item.content.description.as_ref();
                    let more = more.map(|more| format!("\n{more}")).unwrap_or_default();
                    self.text(&item.id, &format!("{}{more}", item.content.title), "! ")
                }
                _ => String::new(),
            };
        }
        // A kind this release doesn't know is the window's alone to show.
        let asked: Vec<_> = (snapshot.attention.iter())
            .filter_map(|request| match request {
                HeardAttentionRequest::AttentionRequest(request) => Some(request),
                HeardAttentionRequest::Unknown(_) => None,
            })
            .collect();
        for request in &asked {
            if !self.attention.contains(&request.id) {
                out += &format!(
                    "\n? {}\n{}\nAnswer it in the Althar window: this terminal can’t.\n",
                    terminal_text(&request.title),
                    terminal_text(&request.reason)
                );
            }
        }
        self.attention = asked.iter().map(|request| request.id.clone()).collect();
        out
    }
}
