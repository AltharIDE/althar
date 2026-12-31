//! What each tool does, by its key: its area gives it here, and the server is made of the whole. A tool with no handler is
//! one still owed (apps/runtime/owedTools.json): it is listed as the TypeScript lists it, and a call of it is refused as not
//! done here yet. One that is neither handled nor owed keeps the server from being made at all, so none is ever listed with
//! nothing said of it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use althar_rules::json::Json;
use futures_util::future::BoxFuture;
use serde::Deserialize;

use crate::access::Access;
use crate::catalog::{Catalog, Tool};
use crate::failure::Failure;

const OWED: &str = include_str!("../../../owedTools.json");

/// A call of a tool, its input read.
#[derive(Clone, Debug)]
pub struct Call {
    /// What it was given, as its reading has it: none for a tool that takes none.
    pub input: Option<Json>,
    /// Who calls it, in which turn.
    pub access: Access,
}

/// What a tool answers.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// Words.
    Text(String),
    /// A picture, and the words that go with it.
    Picture {
        /// The words.
        text: String,
        /// The picture's bytes, in base64.
        data: String,
        /// What kind of picture it is.
        mime_type: String,
    },
}

type Doing<T> = Arc<dyn Fn(Call) -> BoxFuture<'static, Result<T, Failure>> + Send + Sync>;

pub(crate) enum Handler<A> {
    /// Does it, and answers.
    Does(Doing<Answer>),
    /// Says what it would do on the person's word, which the host authorizes and does.
    AskedFor(Doing<A>),
}

/// The handlers of the tools, by key, as the areas give them. `A` is what an asked-for tool answers: what it would do.
pub struct Handlers<A> {
    by_key: BTreeMap<String, Handler<A>>,
}

impl<A> Default for Handlers<A> {
    fn default() -> Self {
        Self {
            by_key: BTreeMap::new(),
        }
    }
}

impl<A> Handlers<A> {
    /// With what the tool of `key` does.
    pub fn with<F, Fut>(mut self, key: &str, does: F) -> Self
    where
        F: Fn(Call) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Answer, Failure>> + Send + 'static,
    {
        let does = Handler::Does(Arc::new(move |call| Box::pin(does(call))));
        self.by_key.insert(key.to_owned(), does);
        self
    }

    /// With what the tool of `key`, one the person asks for, would do.
    pub fn with_asked_for<F, Fut>(mut self, key: &str, reads: F) -> Self
    where
        F: Fn(Call) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<A, Failure>> + Send + 'static,
    {
        let reads = Handler::AskedFor(Arc::new(move |call| Box::pin(reads(call))));
        self.by_key.insert(key.to_owned(), reads);
        self
    }

    /// With what another area's tools do.
    pub fn and(mut self, others: Self) -> Self {
        self.by_key.extend(others.by_key);
        self
    }

    /// Does what the tool of `key` does, as a session let in with it: none where it isn't one that answers.
    pub async fn done(&self, key: &str, call: Call) -> Option<Result<Answer, Failure>> {
        match self.by_key.get(key)? {
            Handler::Does(does) => Some(does(call).await),
            Handler::AskedFor(_) => None,
        }
    }

    /// What the tool of `key` would do on the person's word, as a session let in with it: none where it isn't one they ask for.
    pub async fn asked(&self, key: &str, call: Call) -> Option<Result<A, Failure>> {
        match self.by_key.get(key)? {
            Handler::Does(_) => None,
            Handler::AskedFor(reads) => Some(reads(call).await),
        }
    }

    /// The keys of the tools handled.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.by_key.keys().map(String::as_str)
    }
}

/// Why a server can't be made of these handlers.
#[derive(Debug, Default, PartialEq, thiserror::Error)]
#[error(
    "Althar's tools and what they do don't match: neither handled nor owed {unsaid:?}; owed, though handled {paid:?}; not a tool {unknown:?}; asked for by the person in one place and not in the other {mistaken:?}"
)]
pub struct Mismatch {
    /// Tools with no handler that nothing says are owed.
    pub unsaid: Vec<String>,
    /// Tools owed that have a handler.
    pub paid: Vec<String>,
    /// Handlers and debts of no tool.
    pub unknown: Vec<String>,
    /// Tools the person asks for handled as others are, or the other way round.
    pub mistaken: Vec<String>,
}

/// Every tool, each with what it does or that it is owed.
pub struct Registry<A> {
    pub(crate) catalog: &'static Catalog,
    handlers: BTreeMap<String, Handler<A>>,
    /// Tools this host has nothing for, by name.
    absent: BTreeSet<String>,
}

impl<A> Registry<A> {
    /// The tools of `catalog`, done by `handlers`, but for those `owed`.
    pub fn new(
        catalog: &'static Catalog,
        handlers: Handlers<A>,
        owed: &BTreeSet<String>,
    ) -> Result<Self, Mismatch> {
        let handlers = handlers.by_key;
        let mut wrong = Mismatch::default();
        for tool in &catalog.tools {
            match (handlers.get(&tool.key), owed.contains(&tool.key)) {
                (None, false) => wrong.unsaid.push(tool.key.clone()),
                (Some(_), true) => wrong.paid.push(tool.key.clone()),
                (Some(handler), false)
                    if matches!(handler, Handler::AskedFor(_)) != tool.asked_for =>
                {
                    wrong.mistaken.push(tool.key.clone());
                }
                _ => {}
            }
        }
        let named = handlers.keys().chain(owed);
        wrong.unknown = (named.filter(|key| catalog.tool(key).is_none()).cloned()).collect();
        if wrong == Mismatch::default() {
            Ok(Self {
                catalog,
                handlers,
                absent: BTreeSet::new(),
            })
        } else {
            Err(wrong)
        }
    }

    /// The same, but for a tool this host has nothing for, which no session is offered: `computer`, where nothing drives
    /// this computer's apps.
    pub fn without(mut self, name: &str) -> Self {
        self.absent.insert(name.to_owned());
        self
    }

    /// Whether a tool is served by this host.
    pub(crate) fn has(&self, tool: &Tool) -> bool {
        !self.absent.contains(&tool.name)
    }

    pub(crate) fn handler(&self, tool: &Tool) -> Option<&Handler<A>> {
        self.handlers.get(&tool.key)
    }
}

/// Tools of one area that aren't done here yet, and what they wait for.
#[derive(Debug, Deserialize)]
pub struct Owed {
    /// Their area.
    pub area: String,
    /// What has to be here before they can be.
    pub needs: String,
    /// Their keys.
    pub tools: Vec<String>,
}

#[derive(Deserialize)]
struct Ledger {
    owed: Vec<Owed>,
}

/// The tools owed, by area, as apps/runtime/owedTools.json has them.
pub fn owed() -> Result<Vec<Owed>, serde_json::Error> {
    Ok(serde_json::from_str::<Ledger>(OWED)?.owed)
}
