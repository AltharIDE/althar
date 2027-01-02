//! Althar's tools, served to agents over MCP: the port of packages/runtime/src/agents/tools and src/store/tools
//! (docs/plans/native/runtime.md, 1.8).
//!
//! [`catalog`] is every tool as the TypeScript defines it, read from packages/runtime/tools.json. [`reading`] reads what an
//! agent sends one before it runs, and refuses it in the words the TypeScript does. [`guards`] says which of its role's
//! tools a session may not call, and why, and [`listing`] what it is listed. [`registry`] is what each tool does, or that it
//! is still owed; [`failure`] words what went wrong; and [`server`] puts them together over HTTP.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod access;
pub mod catalog;
pub mod failure;
pub mod guards;
pub mod json;
pub mod listing;
pub mod reading;
pub mod registry;
pub mod server;
pub mod takes;
