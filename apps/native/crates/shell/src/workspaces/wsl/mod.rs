//! WSL on this PC, as Electron's `apps/desktop/src/main/workspaces/wsl/` has it: [`paths`] (a distro's folders as Windows
//! reaches them, and the ids the window holds picked folders by), [`distros`] (WSL's distros, read from the registry and
//! wsl.exe), [`keeper`] (keeps a distro running while Althar is open).
//!
//! Not ported yet: `wslSetup.ts` (setup's pieces that touch the distro's own files), for want of time in this pass.

pub mod distros;
pub mod keeper;
pub mod paths;
