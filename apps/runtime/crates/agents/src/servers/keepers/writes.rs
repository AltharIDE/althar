//! How each of the person's agents writes a server: what its own command is given, its entry in a file, and the lines
//! Settings shows of it.

use althar_kit::js::patterns;
use serde_json::{Value, json};

use crate::json::{Fields, Texts, parse, stringify, stringify_spaced};
use crate::servers::files::codex_servers_in;
use crate::servers::spec::{
    ServerSpec, ServerTransport, bearer, is_reference, reference_of, without_bearer,
};

/// Why a server can't go to an agent in the way it is set up, whoever writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerCant {
    /// It is reached over server-sent events.
    Sse,
    /// It has headers the agent doesn't take.
    Headers,
    /// Its environment names a variable, where the agent takes values.
    Reference,
}

patterns! {
    /// Any header's value: the `Bearer ` it may start with, and the rest of its first line.
    HEADER = any_case(r"^(Bearer\s+)?(.*)");
    BARE_KEY = new(r"^[A-Za-z0-9_-]+$");
}

/// A reference as Claude Code writes one, from any agent's way.
fn claude_value(value: &str) -> String {
    match reference_of(value) {
        Some(name) => format!("${{{name}}}"),
        None => value.to_owned(),
    }
}

/// A header's value as Claude Code writes it.
fn claude_header(value: &str) -> String {
    let [whole, before, rest] = HEADER.exec::<3>(value).unwrap_or_default();
    let after = value.get(whole.unwrap_or_default().len()..);
    [
        before.unwrap_or_default(),
        &claude_value(rest.unwrap_or_default()),
        after.unwrap_or_default(),
    ]
    .concat()
}

/// A reference as OpenCode writes one.
fn opencode_value(value: &str) -> String {
    let after = bearer(value);
    match (reference_of(after.unwrap_or(value)), after) {
        (None, _) => value.to_owned(),
        (Some(name), None) => format!("{{env:{name}}}"),
        (Some(name), Some(_)) => format!("Bearer {{env:{name}}}"),
    }
}

fn mapped(values: &Texts, each: impl Fn(&str) -> String) -> Texts {
    let made = values.iter().map(|(name, value)| (name, each(value)));
    made.collect()
}

fn value_of(texts: &Texts) -> Value {
    let fields = texts
        .iter()
        .map(|(name, text)| (name.to_owned(), text.into()));
    Value::Object(fields.collect())
}

/// Its headers as an agent that takes any writes them, its bearer token by its variable among them: none where it has
/// neither.
fn headers(
    spec: &ServerSpec,
    each: impl Fn(&str) -> String,
    token: impl Fn(&str) -> String,
) -> Option<Value> {
    if spec.headers.is_none() && spec.token_variable.is_none() {
        return None;
    }
    let mut made = mapped(&spec.headers.clone().unwrap_or_default(), each);
    if let Some(variable) = &spec.token_variable {
        made.set("Authorization", token(variable));
    }
    Some(value_of(&made))
}

/// An object of the fields that are there.
fn object<const N: usize>(fields: [(&str, Option<Value>); N]) -> Fields {
    let there = fields.into_iter();
    there
        .filter_map(|(name, value)| Some((name.to_owned(), value?)))
        .collect()
}

/// A server as Claude Code's `add-json` takes it.
pub fn claude_json(spec: &ServerSpec) -> Fields {
    if spec.transport == ServerTransport::Stdio {
        return object([
            ("type", Some("stdio".into())),
            ("command", spec.command.clone().map(Value::from)),
            (
                "args",
                Some(json!(spec.args.as_deref().unwrap_or_default())),
            ),
            (
                "env",
                spec.env
                    .as_ref()
                    .map(|env| value_of(&mapped(env, claude_value))),
            ),
        ]);
    }
    object([
        ("type", serde_json::to_value(spec.transport).ok()),
        ("url", spec.url.clone().map(Value::from)),
        (
            "headers",
            headers(spec, claude_header, |variable| {
                format!("Bearer ${{{variable}}}")
            }),
        ),
    ])
}

/// A server as OpenCode's `mcp` keeps it.
pub fn opencode_entry(spec: &ServerSpec) -> Fields {
    if spec.transport == ServerTransport::Stdio {
        let command = spec.command.as_deref().unwrap_or_default();
        let args = spec.args.iter().flatten().map(String::as_str);
        let line: Vec<&str> = std::iter::once(command).chain(args).collect();
        return object([
            ("type", Some("local".into())),
            ("command", Some(json!(line))),
            (
                "environment",
                spec.env
                    .as_ref()
                    .map(|env| value_of(&mapped(env, opencode_value))),
            ),
        ]);
    }
    object([
        ("type", Some("remote".into())),
        ("url", spec.url.clone().map(Value::from)),
        (
            "headers",
            headers(spec, opencode_value, |variable| {
                format!("Bearer {{env:{variable}}}")
            }),
        ),
    ])
}

/// The variable Codex reads a server's bearer token from: its own, or the one its `Authorization` header names.
fn codex_bearer(spec: &ServerSpec) -> Option<String> {
    if spec.token_variable.is_some() {
        return spec.token_variable.clone();
    }
    let headers = spec.headers.as_ref()?;
    let said = headers
        .get("Authorization")
        .or_else(|| headers.get("authorization"))?;
    reference_of(&without_bearer(said)).map(str::to_owned)
}

/// A server as `codex mcp add` takes it.
pub fn codex_args(spec: &ServerSpec) -> Vec<String> {
    let mut args = vec!["mcp".to_owned(), "add".to_owned(), spec.name.clone()];
    if spec.transport != ServerTransport::Stdio {
        args.extend(["--url".to_owned(), spec.url.clone().unwrap_or_default()]);
        if let Some(variable) = codex_bearer(spec) {
            args.extend(["--bearer-token-env-var".to_owned(), variable]);
        }
        return args;
    }
    for (name, value) in spec.env.iter().flat_map(Texts::iter) {
        args.extend(["--env".to_owned(), format!("{name}={value}")]);
    }
    args.extend(["--".to_owned(), spec.command.clone().unwrap_or_default()]);
    args.extend(spec.args.iter().flatten().cloned());
    args
}

/// Why a server can't go to Codex in the way it is set up: Codex takes streamable HTTP, not SSE; a bearer token by its
/// variable, not other headers; values, not names, for a command.
pub(super) fn codex_cant(spec: &ServerSpec) -> Option<ServerCant> {
    if spec.transport == ServerTransport::Sse {
        return Some(ServerCant::Sse);
    }
    let taken = |(name, value): (&str, &str)| {
        name.to_lowercase() == "authorization" && is_reference(&without_bearer(value))
    };
    if !spec.headers.iter().flat_map(Texts::iter).all(taken) {
        return Some(ServerCant::Headers);
    }
    let mut env = spec.env.iter().flat_map(Texts::iter);
    env.any(|(_, value)| is_reference(value))
        .then_some(ServerCant::Reference)
}

/// A server as `codex mcp add` would leave it in Codex's file: an address with its bearer token by its variable, or a
/// command.
pub fn as_codex_writes(spec: &ServerSpec) -> ServerSpec {
    if spec.transport == ServerTransport::Stdio {
        return ServerSpec {
            command: Some(spec.command.clone().unwrap_or_default()),
            args: spec.args.clone(),
            env: spec.env.clone(),
            ..ServerSpec::new(&spec.name, ServerTransport::Stdio)
        };
    }
    ServerSpec {
        url: Some(spec.url.clone().unwrap_or_default()),
        token_variable: codex_bearer(spec),
        ..ServerSpec::new(&spec.name, ServerTransport::Http)
    }
}

/// Claude Code's entry of a server, on a line: what its `add-json` takes.
pub(super) fn claude_entry_in(text: &str, name: &str) -> Option<String> {
    let config = parse(text).ok()?;
    let entry = config.get("mcpServers")?.get(name)?;
    entry.is_object().then(|| stringify(entry))
}

/// Codex's entry of a server, as JSON: none where it says more than `codex mcp add` can write, as a server turned off or
/// its tools chosen one by one.
pub(super) fn codex_entry_in(text: &str, name: &str) -> Option<String> {
    let config: Value = toml::from_str(text).ok()?;
    let entry = config.get("mcp_servers")?.get(name)?;
    let is_text = Value::is_string;
    let written = entry.as_object()?.iter().all(|(field, value)| {
        let texts = |value: &Value| match value {
            Value::Array(all) => all.iter().all(is_text),
            Value::Object(all) => all.values().all(is_text),
            _ => false,
        };
        match field.as_str() {
            "command" => is_text(value) && entry.get("url").is_none(),
            "url" | "bearer_token_env_var" => is_text(value) && entry.get("command").is_none(),
            "args" | "env" => texts(value) && entry.get("command").is_some(),
            _ => false,
        }
    });
    written.then(|| stringify(entry))
}

/// A server as `codex mcp add` takes it, from its entry.
pub(super) fn codex_again(name: &str, entry: &str) -> Vec<String> {
    let entry = parse(entry).unwrap_or_default();
    let config = json!({ "mcp_servers": { name: entry } });
    let read = codex_servers_in(&config);
    read.first().map(codex_args).unwrap_or_default()
}

/// A text as JSON writes it, which TOML reads too.
fn quoted(text: &str) -> String {
    stringify(&Value::from(text))
}

/// `"name": {…}`, a line at a time, pretty-printed as the agents' JSON files have it.
fn json_entry(name: &str, value: Fields) -> Vec<String> {
    let entry = format!("{}: {}", quoted(name), stringify_spaced(&value.into()));
    entry.split('\n').map(str::to_owned).collect()
}

/// Claude Code's entry under `mcpServers`.
pub(super) fn claude_lines(spec: &ServerSpec) -> Vec<String> {
    json_entry(&spec.name, claude_json(spec))
}

/// OpenCode's entry under `mcp`.
pub(super) fn opencode_lines(spec: &ServerSpec) -> Vec<String> {
    let mut entry = opencode_entry(spec);
    if spec.off == Some(true) {
        entry.insert("enabled".to_owned(), false.into());
    }
    json_entry(&spec.name, entry)
}

/// A TOML key: bare where it can be, quoted otherwise.
fn toml_key(key: &str) -> String {
    if BARE_KEY.test(key) {
        key.to_owned()
    } else {
        quoted(key)
    }
}

/// Codex's `[mcp_servers.<name>]` table, with its environment and headers as tables of their own.
pub(super) fn codex_lines(spec: &ServerSpec) -> Vec<String> {
    let table = format!("mcp_servers.{}", toml_key(&spec.name));
    let mut lines = vec![format!("[{table}]")];
    if spec.transport == ServerTransport::Stdio {
        let command = spec.command.as_deref().unwrap_or_default();
        lines.push(format!("command = {}", quoted(command)));
        let args: Vec<String> = spec.args.iter().flatten().map(|arg| quoted(arg)).collect();
        lines.push(format!("args = [{}]", args.join(", ")));
    } else {
        let url = spec.url.as_deref().unwrap_or_default();
        lines.push(format!("url = {}", quoted(url)));
    }
    if let Some(variable) = &spec.token_variable {
        lines.push(format!("bearer_token_env_var = {}", quoted(variable)));
    }
    if spec.off == Some(true) {
        lines.push("enabled = false".to_owned());
    }
    for (name, values) in [("env", &spec.env), ("http_headers", &spec.headers)] {
        let mut values = values.iter().flat_map(Texts::iter).peekable();
        if values.peek().is_some() {
            lines.extend([String::new(), format!("[{table}.{name}]")]);
        }
        lines.extend(values.map(|(key, value)| format!("{} = {}", toml_key(key), quoted(value))));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codexs_entry_is_given_back_only_where_its_command_can_write_all_of_it() {
        let text = concat!(
            "[mcp_servers.books]\ncommand = \"npx\"\nargs = [\"-y\", \"books\"]\nenv = { LANG = \"en\" }\n",
            "[mcp_servers.docs]\nurl = \"https://docs.example\"\nbearer_token_env_var = \"DOCS\"\n",
            "[mcp_servers.off]\ncommand = \"npx\"\nenabled = false\n",
        );
        let again =
            |name| codex_entry_in(text, name).map(|entry| codex_again(name, &entry).join(" "));
        assert_eq!(
            again("books").as_deref(),
            Some("mcp add books --env LANG=en -- npx -y books")
        );
        assert_eq!(
            again("docs").as_deref(),
            Some("mcp add docs --url https://docs.example --bearer-token-env-var DOCS")
        );
        assert_eq!(again("off"), None);
        assert_eq!(again("none"), None);
    }
}
