//! How long, how often and how much a session does (packages/runtime/src/sessions/state.ts).

use std::time::Duration;

/// How long an agent may take to set a session up. The bound covers the whole of it, so it also cuts off one that works but
/// is slow: connecting, `session/new`, and setting the model and effort.
pub const SESSION_START_TIMEOUT: Duration = Duration::from_secs(120);

/// How long an agent may take to start on a worker, beside what its folder's fetches there may.
pub const REMOTE_START: Duration = Duration::from_secs(15 * 60);

/// How long a worker's fetch of one repository from its host may take there, and a minute over (`REMOTE_FETCH_MS`).
pub const REMOTE_FETCH: Duration = Duration::from_secs(61 * 60);

/// How often, at most, a thread's agent is looked at while a round waits for it to be done.
pub const IDLE_EVERY: Duration = Duration::from_millis(250);

/// How often, and for how long, what one left running is read for where it answers. Its output is read each time; the ports
/// its processes listen on, every few.
pub const SERVING_EVERY: Duration = Duration::from_millis(500);
pub const SERVING_TRIES: u32 = 1_200;
pub const PORTS_EVERY: u32 = 4;

/// The longest a turn waits to read what the agent's tree listens on before it begins.
pub const BASELINE_WITHIN: Duration = Duration::from_secs(5);

/// The longest a session that closes spends stopping what it left running, finding it included, before its agent stops.
pub const LEFT_STOPS_WITHIN: Duration = Duration::from_secs(15);

/// How long the coordinator's copies, made fresh as its last turn ended, stay fresh enough for its next.
pub const COPIES_FRESH: Duration = Duration::from_secs(15 * 60);

/// How often a message's text, as far as it has come, goes to watching clients.
pub const STREAM_EVERY: Duration = Duration::from_millis(50);

/// The most words one turn is given of what waits, in UTF-16 units.
pub const PROMPT_BUDGET: usize = 60_000;
