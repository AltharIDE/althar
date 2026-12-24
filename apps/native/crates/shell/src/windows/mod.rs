//! Althar's own windows, as Electron's main keeps them (apps/desktop/src/main/windows): their size, which places they
//! take turns in, bringing one forward, which of their links go to the browser, and the app's menu.
//!
//! A window opens at 1280×840, centred on the screen it opens on, and never smaller than 880×600, as Electron's
//! `BrowserWindow` opens it (`windows.ts`). Like Electron's, its size and place aren't kept from one launch to the next:
//! each opens centred. A window asked for apart opens a step down and to the right of the one it was asked from
//! ([`BESIDE`]), so the two don't hide each other.

pub mod accent;
pub mod caret;
pub mod chrome;
pub mod contrast;
pub mod desktop;
pub mod external;
pub mod forward;
pub mod menu;
pub mod motion;
pub mod places;
pub mod portal;
pub mod scheme;

/// A window's size as it opens, in points.
pub const OPENS_AT: (f32, f32) = (1280.0, 840.0);
/// The smallest a window can be made, in points.
pub const SMALLEST: (f32, f32) = (880.0, 600.0);
/// How far down and to the right a window apart opens from the one it was asked from, in points.
pub const BESIDE: f32 = 28.0;
