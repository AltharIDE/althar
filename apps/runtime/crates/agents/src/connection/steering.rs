//! Words said to an agent in the turn it is at, without stopping it: steering (docs/architecture/03). ACP has no request
//! for it; Claude Code's and Codex's adapters take one of their own and say so in `initialize`'s
//! `_meta.steering.supported`. Althar asks them never to start a turn with the words (`idleBehavior: promptRequired`):
//! where no turn can take them, the agent says so and the words stay Althar's, to say as a prompt of its own.

use serde_json::Value;

/// The request that steers a turn.
pub(super) const STEER: &str = "_session/steering";

/// Whether the agent has the words, by what it says it did with them: `injected` into the turn running, which goes on to
/// answer them, or `startedNewTurn`, a turn of its own begun with them, as an adapter that doesn't know `promptRequired`
/// does. Never to be said again, either way. Otherwise `promptRequired`, no turn there to take them, or `failed`, as
/// codex-acp answers a steer it couldn't make.
pub(super) fn steered_in(answer: &Value) -> bool {
    let outcome = answer.get("outcome").and_then(Value::as_str);
    matches!(outcome, Some("injected" | "startedNewTurn"))
}

/// Whether the agent says it steers, as it starts.
pub(super) fn steers(initialized: &Value) -> bool {
    let steering = initialized
        .get("_meta")
        .and_then(|meta| meta.get("steering"));
    steering.and_then(|steering| steering.get("supported")) == Some(&Value::Bool(true))
}
