//! A session's tool calls as they run: each one item, placed as it starts and written as it moves. An event that changes
//! nothing of it writes nothing, and one that changes only what it says while it runs waits a moment for the next.

use althar_agents::connection::{ToolCallUpdate, pages_in};
use althar_domain::{ThreadItemKind, kinds};
use althar_record::json::Json;
use althar_record::{Writing, fields, set};

use super::marks::{mcp_kept, over, server_down, sub_agent_kept, web_kept, words_in};
use super::{Inner, Recorder, json_of, word_of};
use crate::acts::ActError;
use crate::artifacts::diagnostics::{Failed, diagnostic_of, printed_fields};
use crate::artifacts::handed::HandedNow;
use crate::artifacts::output::{Output, error_in, exit_in, printed_in};
use crate::items::write::{moved, read_call, said as say_changed};
use crate::items::{At, Content, Links, add_linked, tool_item, update_item};
use crate::reads::{first, rows};
use crate::tools::calls::{command_in, essentials, stopped_in};

/// A tool call as this recorder last wrote it.
#[derive(Clone, Debug)]
pub(super) struct Call {
    id: String,
    /// Its content as it will be written, with what is held.
    content: Content,
    /// Its content as last written, as written.
    written: String,
    /// Where it stood as last written: a call that moves on is written at once.
    stood: Option<Json>,
    /// The revision it was last written or read at: another writer moved it where the store's differs
    /// (`keep_althar_call`).
    revision: i64,
    /// What its events said since it was last written, to put over what another writer kept on it meanwhile.
    held: Json,
}

fn nothing() -> Json {
    Json::Fields(Vec::new())
}

/// Whether a tool call has ended: what comes after changes little, and it needn't be kept to hand.
fn is_over(content: &Content) -> bool {
    matches!(content.text_of("status"), Some("completed" | "failed"))
}

/// What an item already holds of what was handed back, as it was stored.
fn handed_in(content: &Content) -> HandedNow {
    let list = |name| match content.get(name) {
        Some(Json::List(kept)) => kept.clone(),
        _ => Vec::new(),
    };
    HandedNow {
        pictures: list("pictures"),
        files: list("files"),
    }
}

/// What a call left out, as it says, with what this event leaves out, each once.
fn cut_of(stored: Option<&Content>, now: Vec<String>, output: bool) -> Vec<Json> {
    let had = stored.and_then(|stored| stored.get("cut"));
    let mut cut: Vec<Json> = match had {
        Some(Json::List(had)) => had.clone(),
        _ => Vec::new(),
    };
    let now = now.into_iter().chain(output.then(|| "output".to_owned()));
    cut.extend(now.map(Json::from));
    let mut once: Vec<Json> = Vec::new();
    for one in cut {
        if !once.contains(&one) {
            once.push(one);
        }
    }
    once
}

impl Recorder {
    /// More of a tool call, or one as it starts, of its `kind`.
    pub(super) async fn tool_call(
        &self,
        said: &ToolCallUpdate,
        kind: Option<String>,
    ) -> Result<(), ActError> {
        let inner = &self.0;
        let id = &said.tool_call_id;
        inner.flush_message().await?;
        let existing = inner.call_of(id).await?;
        let stored = existing.as_ref().map(|call| &call.content);
        let mut marked = inner.marked(said, kind, stored);
        let has_parent = stored.is_some_and(|stored| stored.text_of("parent").is_some());
        if let Some(call) = said.says.parent.as_deref().filter(|_| !has_parent) {
            // The sub-agent's call it is made by, by that call's item; where that isn't in the thread yet, the agent's id
            // for it, until it comes.
            match inner.item_of(call).await? {
                Some(parent) => marked.set_before("parent", parent, &[]),
                None => marked.set_before("parentCall", call, &[]),
            }
        }
        let is_sub_agent = marked.get("subAgent").is_some();
        let Some(mut existing) = existing else {
            let item = inner.start(said, marked).await?;
            if is_sub_agent {
                inner.adopt(id, &item).await?;
            }
            return Ok(());
        };
        let was_sub_agent = existing.content.get("subAgent").is_some();
        let mut merged = existing.content.clone();
        if marked.get("parent").is_some() {
            merged.remove("parentCall");
        }
        merged.set_all(marked.clone());
        let read = inner.read_skills(&merged).await?;
        merged.set_all(read.clone());
        let extras = inner.extras_of(&existing.id, &merged, said).await;
        merged.set_all(extras.clone().unwrap_or_else(nothing));
        existing.content = merged;
        over(&mut existing.held, marked);
        over(&mut existing.held, read);
        over(&mut existing.held, extras.clone().unwrap_or_else(nothing));
        let moves = existing.content.get("status") != existing.stood.as_ref();
        let changed = existing.content.stored() != existing.written;
        let item = existing.id.clone();
        inner.state().calls.set(id, existing);
        // Where it stands, and what it handed back, show at once; what it says as it runs, a moment later, gathered.
        if moves || extras.is_some() {
            inner.write_call(id).await?;
        } else if changed {
            self.write_soon();
        }
        if is_sub_agent && !was_sub_agent {
            inner.adopt(id, &item).await?;
        }
        Ok(())
    }

    /// Writes what is held of tool calls a moment from now, gathering whatever else comes meanwhile; once, however much is
    /// held.
    fn write_soon(&self) {
        if std::mem::replace(&mut self.0.state().write_due, true) {
            return;
        }
        let writes = &self.0.writes;
        let (recorder, gather) = (self.clone(), writes.gather);
        writes.background.run(
            "tool-calls-gathered",
            &writes.scope,
            move |looping| async move {
                looping.sleep(gather).await;
                let write = async {
                    let inner = &recorder.0;
                    let _turn = inner.turn.lock().await;
                    inner.state().write_due = false;
                    inner.write_held().await;
                };
                looping.round(write).await;
            },
        );
    }
}

impl Inner {
    /// What an event says of its call, as its item keeps it: the call's command and paths, not what it writes or what came
    /// back (docs/architecture/07).
    fn marked(
        &self,
        said: &ToolCallUpdate,
        kind: Option<String>,
        stored: Option<&Content>,
    ) -> Json {
        let kept = said
            .raw_input
            .as_ref()
            .map(|input| essentials(Some(&Json::from(input.clone()))));
        let (input, left_out) = match kept {
            Some(kept) => (Some(kept.input), kept.cut),
            None => (None, Vec::new()),
        };
        // A web call's title names the address it reads: kept to where its page is, as its block keeps it.
        let was_web = stored.and_then(|stored| stored.get("web"));
        let web = said.says.web.is_some() || matches!(was_web, Some(Json::Fields(_)));
        let title = said.title.as_deref().map(|title| {
            if web {
                pages_in(title)
            } else {
                title.to_owned()
            }
        });
        let cut = cut_of(stored, left_out, said.raw_output.is_some());
        let cut = (!cut.is_empty()).then_some(cut);
        let loads = said.says.skill.as_deref();
        let skill = loads.map(|name| fields! { "names" => vec![name], "reported" => true });
        let mcp = mcp_kept(said, stored);
        let server = {
            let mut state = self.state();
            let state = &mut *state;
            server_down(
                said,
                &mut state.servers,
                &state.down,
                self.place.lead_id.as_deref(),
            )
        };
        let web = web_kept(said, stored);
        let sub_agent = sub_agent_kept(said, stored);
        let status = said.status.as_ref().map(word_of);
        let locations = said.says.locations.as_ref().map(json_of);
        fields! {
            "title" if title,
            "kind" if kind,
            "status" if status,
            "rawInput" if input,
            "locations" if locations,
            "cut" if cut,
            "skill" if skill,
            "mcp" if mcp,
            "server" if server,
            "web" if web,
            "subAgent" if sub_agent,
        }
    }

    /// Places a call at once, as it is when it happened, with what it handed back already: one write. Its item's id.
    async fn start(&self, said: &ToolCallUpdate, marked: Json) -> Result<String, ActError> {
        let mut first = fields! { "title" => "", "kind" => "other", "status" => "pending" };
        over(&mut first, marked);
        let mut content = Content::made(ThreadItemKind::ToolCall, first);
        let read = self.read_skills(&content).await?;
        content.set_all(read);
        let id = self.writes.ledger.making().id::<kinds::ThreadItem>()?;
        if let Some(extras) = self.extras_of(&id, &content, said).await {
            content.set_all(extras);
        }
        let links = Links {
            tool_call_id: Some(said.tool_call_id.clone()),
            id: Some(id.clone()),
            ..Links::default()
        };
        let (at, whole) = (self.place.at.clone(), content.clone());
        self.writes
            .ledger
            .write::<_, ActError>(None, move |writing| add_linked(writing, &at, &whole, links))
            .await?;
        if !is_over(&content) {
            let call = Call {
                id: id.clone(),
                written: content.stored(),
                stood: content.get("status").cloned(),
                content,
                revision: 1,
                held: nothing(),
            };
            self.state().calls.set(&said.tool_call_id, call);
        }
        Ok(id)
    }

    /// The item of a tool call of this session's.
    async fn item_of(&self, tool_call_id: &str) -> Result<Option<String>, ActError> {
        let found = self.tool_item(tool_call_id).await?;
        Ok(found.map(|item| item.id))
    }

    async fn tool_item(
        &self,
        tool_call_id: &str,
    ) -> Result<Option<crate::items::ToolItem>, ActError> {
        let (session, call) = (self.session_id.clone(), tool_call_id.to_owned());
        let ledger = &self.writes.ledger;
        ledger
            .write(None, move |writing| tool_item(writing, &session, &call))
            .await
    }

    /// A tool call as last written, or as the store has it where another writer moved it since, or this recorder never saw
    /// it.
    async fn call_of(&self, tool_call_id: &str) -> Result<Option<Call>, ActError> {
        let known = self.state().calls.get(tool_call_id).cloned();
        let found = self.tool_item(tool_call_id).await?;
        let Some(found) = found else {
            self.state().calls.take(tool_call_id);
            return Ok(None);
        };
        let held = match known {
            Some(known) if known.id == found.id && known.revision == found.revision => {
                return Ok(Some(known));
            }
            Some(known) => known.held,
            None => nothing(),
        };
        // What was held of it goes over what the store has now.
        let mut call = Call {
            id: found.id,
            written: found.content.stored(),
            stood: found.content.get("status").cloned(),
            content: found.content,
            revision: found.revision,
            held: held.clone(),
        };
        call.content.set_all(held);
        self.state().calls.set(tool_call_id, call.clone());
        Ok(Some(call))
    }

    /// Writes a tool call as it stands now, with its next revision, unless it is as last written. Where another writer kept
    /// something on it since, what that kept stays, under what this call's events said since.
    pub(super) async fn write_call(&self, tool_call_id: &str) -> Result<(), ActError> {
        let (call, json) = {
            let mut state = self.state();
            let Some(call) = state.calls.get_mut(tool_call_id) else {
                return Ok(());
            };
            let json = call.content.stored();
            if json == call.written {
                call.held = nothing();
                return Ok(());
            }
            (call.clone(), json)
        };
        let at = self.place.at.clone();
        let wrote = self
            .writes
            .ledger
            .write(None, move |writing| written(writing, &at, call, json))
            .await?;
        let mut state = self.state();
        match wrote {
            // Ended, its next event (if any) reads it again from the store.
            Some(call) if !is_over(&call.content) => state.calls.set(tool_call_id, call),
            // Gone from the thread, there is nothing to show it on, and a later event of it starts it again.
            _ => drop(state.calls.take(tool_call_id)),
        }
        Ok(())
    }

    /// Writes every tool call with something held, each on its own: one that fails says so and the rest are written.
    pub(super) async fn write_held(&self) {
        let held: Vec<String> = {
            let state = self.state();
            let calls = state.calls.0.iter();
            let held = calls.filter(|(_, call)| call.content.stored() != call.written);
            held.map(|(id, _)| id.clone()).collect()
        };
        for id in held {
            if let Err(error) = self.write_call(&id).await {
                tracing::warn!(%error, "Could not record a tool call");
            }
        }
    }

    /// A sub-agent's call come after calls it made: they go under it now.
    async fn adopt(&self, tool_call_id: &str, id: &str) -> Result<(), ActError> {
        let (session, waits_for) = (self.session_id.clone(), tool_call_id.to_owned());
        let (project_id, parent) = (self.place.at.project_id.clone(), id.to_owned());
        let adopted: Vec<String> = self
            .writes
            .ledger
            .write::<_, ActError>(None, move |writing| {
                let waiting: Vec<(String, String)> = writing.read(|connection| {
                    rows(
                        connection,
                        "SELECT id, content FROM thread_items
      WHERE provider_session_id = ?1 AND kind = 'tool_call' AND json_extract(content, '$.parentCall') = ?2",
                        [session, waits_for],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .map_err(ActError::from)
                })?;
                let mut adopted = Vec::new();
                for (child, json) in waiting {
                    let mut content = read_call(&json);
                    content.remove("parentCall");
                    content.set("parent", parent.as_str());
                    update_item(writing, &project_id, &child, &content)?;
                    adopted.push(child);
                }
                Ok(adopted)
            })
            .await?;
        // One held to hand is read again on its next event; what it holds names its sub-agent's item now too.
        let mut state = self.state();
        for (_, call) in &mut state.calls.0 {
            if adopted.contains(&call.id) {
                call.held.remove("parentCall");
                call.held.set_before("parent", id, &[]);
            }
        }
        Ok(())
    }

    /// What a tool call's event adds to its item beyond what it is: pictures and files it hands back, and, for a command,
    /// its output once it ends. Its output so far is held here, for watching clients, until then.
    async fn extras_of(
        &self,
        item_id: &str,
        stored: &Content,
        said: &ToolCallUpdate,
    ) -> Option<Json> {
        let kind = stored.text_of("kind").unwrap_or("other");
        let content = said.says.content.as_deref().unwrap_or_default();
        let input = said.raw_input.clone().map(Json::from);
        let mut extras = None;
        if !content.is_empty() || kind == "edit" {
            let had = handed_in(stored);
            let before = (had.pictures.len(), had.files.len());
            let place = self.beside(item_id);
            let now = self
                .keeper
                .by_tool(&place, content, input.as_ref(), kind)
                .await;
            let all = had.and(now);
            if all.pictures.len() > before.0 || all.files.len() > before.1 {
                let (pictures, files) = all.kept();
                extras = Some(fields! { "pictures" if pictures, "files" if files });
            }
        }
        let (output, status) = match self.heard_output(item_id, stored, said, kind) {
            Some((output, status)) => (output, status),
            None => return extras,
        };
        let failed = status == "failed";
        let raw = said.raw_output.clone().map(Json::from);
        // What a failed command printed goes on its item with its status, in short, before the agent says anything of it.
        let command = stored.get("rawInput").and_then(command_in);
        let diagnostic = failed.then(|| {
            diagnostic_of(&Failed {
                command: command.as_deref(),
                printed: &output.text,
                error: output.error.as_deref(),
                exit: output.exit,
                raw_output: raw.as_ref(),
            })
        });
        // What the boundary refused, git's guard or the sandbox, is counted as a refusal of its kind. A call that went on
        // after a refusal (`|| true`, a script that carried on) still had it.
        let mut all = vec![
            output.text.as_str(),
            output.error.as_deref().unwrap_or_default(),
        ];
        all.extend(printed_fields(raw.as_ref()));
        let all = all.join("\n");
        let stopped = stopped_in(&all, self.place.sandboxed, failed);
        let mut extras = extras.unwrap_or_else(nothing);
        over(&mut extras, self.ended(&said.tool_call_id, &output).await);
        if let Some(diagnostic) = diagnostic.flatten() {
            extras.set_before("diagnostic", diagnostic, &[]);
        }
        if let Some(stopped) = stopped {
            extras.set_before("stopped", stopped, &[]);
        }
        Some(extras)
    }

    /// What an event says of its command's output, taken in: that output and how the command ended, where it did. A command
    /// that ended keeps what it printed: what comes after, in this turn or a later one, changes none of it.
    fn heard_output(
        &self,
        item_id: &str,
        stored: &Content,
        said: &ToolCallUpdate,
        kind: &str,
    ) -> Option<(Output, String)> {
        use althar_agents::connection::{Held, ToolContent};
        let content = said.says.content.as_deref().unwrap_or_default();
        let runs = |entry: &ToolContent| matches!(entry, ToolContent::Held(Held::Terminal { .. }));
        let is_command =
            kind == "execute" || said.says.terminal.is_some() || content.iter().any(runs);
        let mut state = self.state();
        if !is_command
            || state.finished.contains(&said.tool_call_id)
            || stored.get("output").is_some()
        {
            return None;
        }
        if state.outputs.get(&said.tool_call_id).is_none() {
            state.outputs.set(&said.tool_call_id, Output::of(item_id));
        }
        let output = state.outputs.get_mut(&said.tool_call_id)?;
        let status = said.status.as_ref().map(word_of).unwrap_or_default();
        let raw = said.raw_output.clone().map(Json::from);
        let more = said
            .says
            .terminal
            .as_ref()
            .and_then(|report| report.output.as_deref());
        if let Some(more) = more {
            output.add(more);
        } else if !output.terminal && kind == "execute" {
            // OpenCode says a command's output as the tool's own words, whole each time, and whole in its raw output's
            // metadata where it has it. Its error report is the error, not its output: what it printed stays, and the error
            // is kept beside it.
            let words = words_in(said);
            let failed = status == "failed";
            let whole = raw.as_ref().and_then(printed_in);
            if let Some(whole) = whole {
                output.replace(whole);
            } else if !failed && !words.is_empty() {
                output.replace(&words.join("\n"));
            }
            if failed {
                let error = raw.as_ref().and_then(error_in).map(str::to_owned);
                output.error = error.or_else(|| (!words.is_empty()).then(|| words.join("\n")));
            }
        }
        let report = said
            .says
            .terminal
            .as_ref()
            .and_then(|report| report.exit.as_ref());
        let code = report.and_then(|exit| exit.code.as_ref()?.as_f64());
        if let Some(exit) = code.or_else(|| raw.as_ref().and_then(exit_in)) {
            output.exit = Some(exit);
        }
        matches!(status.as_str(), "completed" | "failed").then(|| (output.clone(), status))
    }

    /// Keeps a command's output once it ends, and its exit, on its item.
    async fn ended(&self, tool_call_id: &str, output: &Output) -> Json {
        {
            let mut state = self.state();
            state.outputs.take(tool_call_id);
            state.finished.insert(tool_call_id.to_owned());
        }
        let kept = self
            .keeper
            .output(&self.beside(&output.item_id), output)
            .await;
        fields! { "output" => kept, "exit" => output.exit }
    }

    /// Keeps each command's output the turn left open, as far as it came.
    pub(super) async fn end_outputs(&self) -> Result<(), ActError> {
        loop {
            let open = self.state().outputs.0.first().cloned();
            let Some((tool_call_id, output)) = open else {
                return Ok(());
            };
            let item = self.tool_item(&tool_call_id).await?;
            let kept = self.ended(&tool_call_id, &output).await;
            self.state().calls.take(&tool_call_id);
            if let Some(mut item) = item {
                item.content.set_all(kept);
                self.update(&item.id, item.content).await?;
            }
        }
    }
}

/// A call written, as it stands then; none where its item is gone.
fn written(
    writing: &Writing<'_>,
    at: &At,
    mut call: Call,
    json: String,
) -> Result<Option<Call>, ActError> {
    let now: Option<(i64, String)> = writing.read(|connection| {
        first(
            connection,
            "SELECT revision, content FROM thread_items WHERE id = ?1",
            [&call.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(ActError::from)
    })?;
    let Some((revision, kept)) = now else {
        return Ok(None);
    };
    call.written = json;
    if revision != call.revision {
        call.content = read_call(&kept);
        call.content.set_all(call.held);
        call.written = call.content.stored();
    }
    let columns = set!("thread_items"; "content" => call.written.clone());
    call.revision = writing.change(&call.id, &columns)?;
    call.held = nothing();
    say_changed(writing, &at.project_id, &call.id, call.revision)?;
    let stands = call.content.get("status").cloned();
    if stands != call.stood {
        moved(writing, &at.thread_id);
    }
    call.stood = stands;
    Ok(Some(call))
}
