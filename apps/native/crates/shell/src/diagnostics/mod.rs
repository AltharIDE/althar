//! What the app keeps of itself (apps/desktop/src/main/diagnostics/): main.log, this launch's steps and how late its
//! loop ran, and, with the person's consent, the crash reports and usage data the backend reads, masked as a report is.

pub mod crash_reports;
pub mod crashes;
pub mod lag;
pub mod launch;
pub mod logs;
pub mod mask;
pub mod posthog;
pub mod processes;
pub mod usage;
