//! The workspace on a server (apps/host): what it is told and keeps ([`config`]), and the system's side of it ([`service`]).
//! Linux alone serves one; the rest builds everywhere, so a change here is checked on every computer.
//!
//! What it keeps is the TypeScript's, file by file, so either program opens what the other left.

pub mod config;
pub mod service;
