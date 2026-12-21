//! `setup/Computers`: the parts of Settings › Computers that add a worker and watch one.

pub mod add_worker;
pub mod worker_reach_strip;
pub mod worker_update;
pub mod worker_update_strip;

pub use add_worker::{
    AddWorkerDialog, WORKER_STEP_COUNT, WorkerCodeView, WorkerProblem, WorkerSetupView,
    WorkerUnavailable, WorkerWay, key_command,
};
pub use worker_reach_strip::{
    WorkerReachList, WorkerReachStrip, WorkerReachTone, WorkerReachTried, WorkerReachView,
    WorkerReachWay,
};
pub use worker_update::{
    FleetState, FleetStep, FleetUpdate, UpdatingWorker, WORKER_UPDATE_COMMAND, WorkerUpdateStep,
    WorkerUpdateView, WorkerUpdateWait, WorkerUpdateWhy, fleet_update, fleet_update_with,
    short_update, short_update_with,
};
pub use worker_update_strip::WorkerUpdateStrip;
pub mod by_hand;
pub mod overview;
pub mod worker_at_once;
pub mod worker_sheet;
pub mod workspace_sheet;
