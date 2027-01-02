//! The sessions with a real agent's process at the other end: the scripted fake one the TypeScript's tests use, over the
//! client every agent is spoken to by. Run where the packages are installed, as Bun runs the agent from its sources:
//! `cargo test -p althar-rt-sessions --features althar-rt-sessions/fake-agent --test live`.
#![cfg(target_os = "linux")]
#![allow(clippy::disallowed_methods, reason = "a test's own server and waits")]

mod at_rest;
mod chats;
mod chats_switched;
#[path = "../common/mod.rs"]
mod common;
mod goals;
mod going_wrong;
mod hand_overs;
mod here;
mod left_commands;
mod life;
mod may_run;
mod meanwhile;
mod retrying;
mod script;
mod services;
mod stalls;
mod support;
mod turns;
mod undoing;
mod ways_out;
