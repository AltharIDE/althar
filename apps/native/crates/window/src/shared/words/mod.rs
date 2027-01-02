//! The renderer's `shared/words` (its `.ts` files): what several screens say the same way: this computer's name, a
//! preset, a code host, a project's ink, a workspace, and times (`time`).

mod device;
mod folders;
mod inks;
pub mod names;
mod presets;
mod products;
mod services;
mod time;
mod workspace_name;

pub use device::{Platform, device, platform};
pub use folders::{short_folder, under};
pub use inks::ink_for;
pub use presets::{parts_about, preset_about, preset_name, preset_name_of};
pub use products::{
    Brand, IssuePriority, IssueStatus, issue_priority, issue_status, product_brand, product_name,
};
pub use services::{
    SERVICES, hosts_code, service_brand, service_id, service_name, service_named,
    service_of_product,
};
pub use time::{
    MINUTE, SECOND, ago, ago_in, clock, clock_in, day_and_month, running, time_left, took,
    took_between,
};
pub use workspace_name::{WorkspaceName, name_of, workspace_name};
