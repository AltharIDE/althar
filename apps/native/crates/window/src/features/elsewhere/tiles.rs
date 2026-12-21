//! What other tools left for a project, as the kit's tiles show it (the renderer's `features/elsewhere/tiles.tsx`):
//! a tile for each tool, in the order people move from them, with its worktrees, its setup and, for an agent, its
//! conversations. What came in already isn't offered again.
//!
//! Not ported: the JSX the facts and places are drawn in. A fact says what kind it is (`Fact`) and a place its parts
//! (`Place`), for the view to draw with the kit's icons and `code` runs.

use std::collections::BTreeSet;

use althar_contract::{
    ConversationAgent, Elsewhere, ElsewhereConversation, ElsewhereSetup, ElsewhereWorktree,
    OtherTool,
};
use althar_words::words;
use jiff::Timestamp;

use crate::shared::words::{ago, short_folder};

/// The tools in the order the tiles go: those that make worktrees, then the agents, then the person's own.
const ORDER: [OtherTool; 8] = [
    OtherTool::Conductor,
    OtherTool::Orca,
    OtherTool::TThreeCode,
    OtherTool::Paradev,
    OtherTool::Cursor,
    OtherTool::ClaudeCode,
    OtherTool::Codex,
    OtherTool::Hand,
];

/// A tool's name, as the tiles say it.
pub fn name_of(tool: &OtherTool) -> &'static str {
    let names = words().app.connections.elsewhere.names;
    match tool {
        OtherTool::Conductor => names.conductor,
        OtherTool::Orca => names.orca,
        OtherTool::TThreeCode => names.t_three_code,
        OtherTool::Paradev => names.paradev,
        OtherTool::Cursor => names.cursor,
        OtherTool::Codex => names.codex,
        OtherTool::ClaudeCode => names.claude_code,
        OtherTool::Hand => names.hand,
    }
}

/// One thing said of a worktree, or of a tile's most pressing.
#[derive(Clone, Debug, PartialEq)]
pub enum Fact {
    /// Its pull request: the pull request's icon and `#number`.
    PullRequest(u64),
    /// Work not committed.
    Text(String),
    /// Work not pushed: the up arrow's icon and these words.
    Unpushed(String),
}

/// Where an item is: its branch and folder, a setup's file, or a line of words.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// A worktree's branch (or "detached") and its folder, the whole path for the hover.
    Worktree {
        branch: String,
        folder: String,
        path: String,
    },
    Code(String),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub key: String,
    pub title: String,
    /// The agent's brand, for a conversation.
    pub brand: Option<OtherTool>,
    pub at: Option<String>,
    pub place: Place,
    pub facts: Vec<Fact>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub title: &'static str,
    pub items: Vec<Item>,
}

/// A tool's tile. `brand` is none for a tool with no brand of its own, which the kit draws with the branch icon.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub id: OtherTool,
    pub name: &'static str,
    pub brand: Option<OtherTool>,
    pub size: String,
    pub fact: Option<Fact>,
    pub groups: Vec<Group>,
}

fn number(value: &althar_contract::wire::Float) -> f64 {
    value.0
}

fn worktree_facts(one: &ElsewhereWorktree) -> Vec<Fact> {
    let text = words().app.connections.elsewhere;
    let mut facts = Vec::new();
    if let Some(request) = &one.pull_request {
        facts.push(Fact::PullRequest(number(&request.number) as u64));
    }
    if number(&one.uncommitted) > 0.0 {
        facts.push(Fact::Text(text.uncommitted(number(&one.uncommitted))));
    }
    if let Some(unpushed) = &one.unpushed
        && number(unpushed) > 0.0
    {
        facts.push(Fact::Unpushed(text.unpushed(number(unpushed))));
    }
    if one.archived {
        facts.push(Fact::Text(text.archived.to_owned()));
    }
    facts
}

fn worktree_item(one: &ElsewhereWorktree, now: Timestamp) -> Item {
    Item {
        key: one.key.clone(),
        title: one.name.clone(),
        brand: None,
        at: one.last_at.as_deref().map(|at| ago(at, now)),
        place: Place::Worktree {
            branch: one
                .branch
                .clone()
                .unwrap_or_else(|| words().app.connections.elsewhere.detached.to_owned()),
            folder: short_folder(&one.path),
            path: one.path.clone(),
        },
        facts: worktree_facts(one),
    }
}

fn setup_item(one: &ElsewhereSetup, many: bool) -> Item {
    let last = one
        .commands
        .last()
        .and_then(|command| command.split('\n').next_back())
        .unwrap_or_default();
    Item {
        key: one.key.clone(),
        title: words()
            .app
            .connections
            .elsewhere
            .setup_of(name_of(&one.tool)),
        brand: None,
        at: None,
        place: Place::Code(if many {
            format!("{}/{}", one.repository, one.file)
        } else {
            one.file.clone()
        }),
        facts: vec![Fact::Text(last.to_owned())],
    }
}

fn conversation_item(
    one: &ElsewhereConversation,
    worktrees: &[ElsewhereWorktree],
    now: Timestamp,
) -> Item {
    let text = words().app.connections.elsewhere;
    let ran = one
        .worktree
        .as_ref()
        .and_then(|key| worktrees.iter().find(|worktree| &worktree.key == key));
    let at = one.last_at.as_ref().or(one.started_at.as_ref());
    let mut where_ = Vec::new();
    if let Some(prompts) = &one.prompts {
        where_.push(text.prompts(number(prompts)));
    }
    if let Some(ran) = ran {
        where_.push(text.ran_in(&ran.name));
    }
    Item {
        key: one.key.clone(),
        title: one.title.clone(),
        brand: Some(if one.agent == ConversationAgent::Codex {
            OtherTool::Codex
        } else {
            OtherTool::ClaudeCode
        }),
        at: at.map(|at| ago(at, now)),
        place: Place::Text(where_.join(" · ")),
        facts: Vec::new(),
    }
}

/// The tools with a brand of their own: the rest are drawn with the branch icon.
fn branded(tool: &OtherTool) -> bool {
    *tool != OtherTool::Hand
}

/// The tiles for what was found, what came in already left out.
pub fn tiles_of(found: &Elsewhere, now: Timestamp) -> Vec<Tile> {
    let text = words().app.connections.elsewhere;
    let worktrees: Vec<&ElsewhereWorktree> = found
        .worktrees
        .iter()
        .filter(|one| one.task_id.is_none())
        .collect();
    let setups: Vec<&ElsewhereSetup> = found.setups.iter().filter(|one| !one.current).collect();
    let conversations: Vec<&ElsewhereConversation> = found
        .conversations
        .iter()
        .filter(|one| one.task_id.is_none())
        .collect();
    let repositories = found
        .worktrees
        .iter()
        .map(|one| &one.repository_id)
        .chain(found.setups.iter().map(|one| &one.repository_id))
        .collect::<BTreeSet<_>>()
        .len();
    let mut tiles = Vec::new();
    for tool in ORDER {
        let mut made: Vec<&ElsewhereWorktree> = worktrees
            .iter()
            .copied()
            .filter(|one| one.tool == tool)
            .collect();
        made.sort_by(|a, b| {
            b.last_at
                .as_deref()
                .unwrap_or_default()
                .cmp(a.last_at.as_deref().unwrap_or_default())
        });
        let kept: Vec<&ElsewhereSetup> = setups
            .iter()
            .copied()
            .filter(|one| one.tool == tool)
            .collect();
        let mut said: Vec<&ElsewhereConversation> =
            if matches!(tool, OtherTool::ClaudeCode | OtherTool::Codex) {
                conversations
                    .iter()
                    .copied()
                    .filter(|one| {
                        (one.agent == ConversationAgent::Codex) == (tool == OtherTool::Codex)
                    })
                    .collect()
            } else {
                Vec::new()
            };
        if made.len() + kept.len() + said.len() == 0 {
            continue;
        }
        let mut size = Vec::new();
        if !made.is_empty() {
            size.push(text.worktree_count(made.len() as f64));
        }
        if !said.is_empty() {
            size.push(text.conversation_count(said.len() as f64));
        }
        // Its most pressing fact: a worktree's work not committed or not pushed, its pull request, else when it was
        // last used.
        let pressing = made
            .iter()
            .find_map(|one| worktree_facts(one).into_iter().next());
        let latest = made
            .iter()
            .filter_map(|one| one.last_at.as_deref())
            .chain(
                said.iter()
                    .filter_map(|one| one.last_at.as_deref().or(one.started_at.as_deref())),
            )
            .max();
        said.sort_by(|a, b| {
            let when = |one: &ElsewhereConversation| {
                one.last_at
                    .clone()
                    .or_else(|| one.started_at.clone())
                    .unwrap_or_default()
            };
            when(b).cmp(&when(a))
        });
        tiles.push(Tile {
            id: tool,
            name: name_of(&tool),
            brand: branded(&tool).then_some(tool),
            size: if size.is_empty() {
                text.setup_of(name_of(&tool))
            } else {
                size.join(" · ")
            },
            fact: pressing.or_else(|| latest.map(|at| Fact::Text(text.last(&ago(at, now))))),
            groups: vec![
                Group {
                    title: text.worktrees,
                    items: made.iter().map(|one| worktree_item(one, now)).collect(),
                },
                Group {
                    title: text.setup,
                    items: kept
                        .iter()
                        .map(|one| setup_item(one, repositories > 1))
                        .collect(),
                },
                Group {
                    title: text.conversations,
                    items: said
                        .iter()
                        .map(|one| conversation_item(one, &found.worktrees, now))
                        .collect(),
                },
            ],
        });
    }
    tiles
}

/// Picks, as the tiles change them: a repository takes one setup, so picking one leaves another tool's for the same
/// repository. What isn't offered any more is let go.
pub fn picked(
    found: &Elsewhere,
    now: &BTreeSet<String>,
    keys: &[&str],
    on: bool,
) -> BTreeSet<String> {
    let mut next = now.clone();
    for key in keys {
        if !on {
            next.remove(*key);
            continue;
        }
        next.insert((*key).to_owned());
        if let Some(setup) = found.setups.iter().find(|one| one.key == *key) {
            for other in &found.setups {
                if other.key != *key && other.repository_id == setup.repository_id {
                    next.remove(&other.key);
                }
            }
        }
    }
    next
}

/// What the picks are, by kind, as `BringIn` takes them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picks {
    pub worktrees: Vec<String>,
    pub setups: Vec<String>,
    pub conversations: Vec<String>,
}

impl Picks {
    pub fn count(&self) -> usize {
        self.worktrees.len() + self.setups.len() + self.conversations.len()
    }
}

pub fn picks_of(found: &Elsewhere, keys: &BTreeSet<String>) -> Picks {
    Picks {
        worktrees: found
            .worktrees
            .iter()
            .filter(|one| keys.contains(&one.key))
            .map(|one| one.key.clone())
            .collect(),
        setups: found
            .setups
            .iter()
            .filter(|one| keys.contains(&one.key))
            .map(|one| one.key.clone())
            .collect(),
        conversations: found
            .conversations
            .iter()
            .filter(|one| keys.contains(&one.key))
            .map(|one| one.key.clone())
            .collect(),
    }
}
