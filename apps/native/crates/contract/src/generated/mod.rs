// Written by apps/native/scripts/contract.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The wire's types and calls, as the contract's schema has them (apps/native/scripts/contract.ts says how each shape is read).

#![allow(clippy::all, clippy::pedantic, missing_docs, non_camel_case_types)]

pub mod calls;
mod literals;
mod methods;
mod types_00;
mod types_01;
mod types_02;
mod types_03;
mod types_04;
mod types_05;
mod types_06;
mod types_07;
mod types_08;
mod types_09;

pub use calls::API_VERSION;
pub use literals::{LITERALS, lit};
pub use types_00::*;
pub use types_01::*;
pub use types_02::*;
pub use types_03::*;
pub use types_04::*;
pub use types_05::*;
pub use types_06::*;
pub use types_07::*;
pub use types_08::*;
pub use types_09::*;
