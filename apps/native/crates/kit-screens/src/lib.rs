//! The kit's screens, `packages/ui/src/screens`: whole screens made from the parts. It stands on every area, as on
//! the web.
//!
//! Each component keeps its React counterpart's name, in a module named after its folder; `crates/kit/PORTING.md`
//! says how it is made from it and shown to match.

pub mod account_door;
pub mod artifacts;
pub mod automations;
pub mod coming_next;
pub mod home;
pub mod launch;
pub mod new_project;
pub mod not_open;
pub mod project_repositories;
pub mod project_rules;
pub mod project_task_rules;
pub mod update_workspace;
pub mod welcome;
pub mod whats_new;
pub mod workspace_welcome;
pub mod your_account;

pub use account_door::{
    AccountDoor, AccountDoorStep, CloudAccountPanel, initials_of, sign_in_code_compact,
};
pub use artifacts::{
    ArtifactRow, ArtifactSaved, Artifacts, ArtifactsFilter, ArtifactsLayout, ArtifactsProps,
    SaveState,
};
pub use automations::{AutomationPage, AutomationPageProps, Automations, AutomationsProps};
pub use coming_next::{ComingNext, RoadmapItem, RoadmapPicture, RoadmapStage};
pub use home::{ChatBar, ChatBarProject, Home, HomeEvent, HomeNeed, HomeOpenChat};
pub use launch::Launch;
pub use new_project::{
    NewProject, NewProjectFinding, NewProjectFound, NewProjectProps, NewProjectRepository,
    NewProjectSuggestion, new_project_text,
};
pub use not_open::{ApiVersionMismatch, Broke, DataNotMoved, OpenFailed, ProfileInUse, StoppedAt};
pub use project_repositories::ProjectRepositories;
pub use project_rules::ProjectRules;
pub use project_task_rules::{Naming, ProjectTaskRules};
pub use welcome::{Welcome, WelcomeBring, WelcomeError, WelcomeProps, WelcomeStep, welcome_text};
pub use whats_new::{
    FeatureArt, FeatureWay, FollowKind, FollowLink, ReleaseNotes, WhatsNew, WhatsNewFeature,
    WhatsNewLead, YourWorkers,
};
