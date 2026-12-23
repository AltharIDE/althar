//! The renderer's `shared/words` (its `.ts` files): what several screens say the same way: this computer's name, a
//! preset, a code host, a project's ink, a workspace, and times (`time`).
//!
//! Not ported: `Now.tsx` and `useNow` (`time.ts`), the window's one clock a view reads: the scope's clock and a
//! timer a view owns do that here; `inks.ts`' mapping between the contract's ink and the kit's `ProjectInk` (a view's:
//! `inks` has the pick of a new project's); `useFollowed` and `useWorkspaceState`
//! (`workspaceName.ts`: React hooks on the host's workspaces, which `shared::state` and the host port carry).

mod device;
mod folders;
mod inks;
pub mod names;
mod presets;
mod products;
mod time;
mod workspace_name;

pub use device::{Platform, device, device_words, platform};
pub use folders::{short_folder, under};
pub use inks::ink_for;
pub use presets::{parts_about, preset_about, preset_name, preset_name_of};
pub use products::{
    Brand, IssuePriority, IssueStatus, issue_priority, issue_status, product_brand, product_name,
};
pub use time::{
    MINUTE, SECOND, ago, ago_in, clock, clock_in, day_and_month, running, time_left, took,
    took_between,
};
pub use workspace_name::{WorkspaceName, workspace_name};
