//! The workspace on a server (apps/host): what it is told and keeps ([`config`]), the system's side of it ([`service`]),
//! how devices reach it ([`network`]), its releases ([`updates`]), its operator as a client of it ([`client`]), its setup over SSH ([`setup`]), and setting up a computer as its
//! worker ([`worker`]).
//! Linux alone serves one; the rest builds everywhere, so a change here is checked on every computer.
//!
//! What it keeps is the TypeScript's, file by file, so either program opens what the other left.

pub mod client;
pub mod config;
pub mod network;
pub mod service;
pub mod setup;
pub mod updates;
pub mod worker;
pub mod worker_port;
