//! The agents' area (packages/runtime/src/agents), held to the TypeScript's by the vectors its own tests write. They are made
//! of Linux's paths and scripts, so Windows leaves them out.
#![cfg(unix)]

mod accounts;
mod catalog;
mod connecting;
mod connections;
mod connections_issues;
mod copilot;
mod fetches;
mod installs;
mod judging;
mod model_names;
mod models;
mod says_models;
mod signing_in;
mod start_cause;
mod support;
mod tool_commands;
mod tool_faults;
mod tool_probe;
mod tool_reads;
mod tool_setup;
mod tool_sync;
mod usage;
