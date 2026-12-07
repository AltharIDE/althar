//! Every permission Althar checks, by name. Code checks permissions, never a role's name, so a custom role later is a
//! row, not a rewrite. A new feature adds its permission here in the same change, and the home's table of calls names
//! it (`packages/runtime/src/policy/permissions/callAccess.ts`).

use serde::{Serialize, Serializer};

/// Bumped when a permission is removed or changes meaning; adding one doesn't need it. Access lists carry it.
pub const CATALOG_VERSION: u64 = 1;

/// Where a permission is held: on the whole organization, on one team (and the teams inside it), or on one project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Organization,
    Team,
    Project,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PermissionInfo {
    pub scope: Scope,
    /// What it lets someone do, in a line.
    pub about: &'static str,
    /// Comes as `own` (tasks the person started or was handed) or `any`.
    pub qualified: bool,
    /// Changes a repository, so a grant limited to some repositories narrows it.
    pub writes: bool,
    /// The person's own word: a service account or an agent never holds it, whatever its role.
    pub word: bool,
}

macro_rules! permissions {
    ($($variant:ident = $name:literal, $scope:ident, $about:literal $(, $flag:ident)*;)*) => {
        /// A permission, by name.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Permission {
            $($variant,)*
        }

        impl Permission {
            /// Every permission, in the catalog's order.
            pub const ALL: &[Permission] = &[$(Permission::$variant,)*];

            pub const fn name(self) -> &'static str {
                match self {
                    $(Permission::$variant => $name,)*
                }
            }

            pub fn from_name(name: &str) -> Option<Permission> {
                match name {
                    $($name => Some(Permission::$variant),)*
                    _ => None,
                }
            }

            pub const fn info(self) -> PermissionInfo {
                match self {
                    $(Permission::$variant => {
                        #[allow(unused_mut)]
                        let mut info = PermissionInfo {
                            scope: Scope::$scope,
                            about: $about,
                            qualified: false,
                            writes: false,
                            word: false,
                        };
                        $(info.$flag = true;)*
                        info
                    })*
                }
            }
        }
    };
}

permissions! {
    OrgView = "org.view", Organization, "See the organization, its members and teams";
    OrgManage = "org.manage", Organization, "Name, slug, avatar, default region, base access, domains";
    OrgDelete = "org.delete", Organization, "Delete or transfer the organization", word;
    MembersInvite = "members.invite", Organization, "Invite people and make invite links, up to the inviter’s own access";
    MembersManage = "members.manage", Organization, "Change members’ roles, suspend or remove them, answer join requests";
    RolesManage = "roles.manage", Organization, "Define custom roles";
    SignInManage = "sign_in.manage", Organization, "Single sign-on, directory sync, verified domains, required sign-in methods";
    BillingView = "billing.view", Organization, "See the plan, invoices and credits";
    BillingManage = "billing.manage", Organization, "Change the plan, the payment method and credits", word;
    SpendManage = "spend.manage", Organization, "Spending limits for the organization, its teams, projects and members";
    UsageView = "usage.view", Organization, "Usage by member, project and meter";
    AuditView = "audit.view", Organization, "Read the audit log";
    AuditExport = "audit.export", Organization, "Export and stream the audit log";
    IntegrationsManage = "integrations.manage", Organization, "The organization’s code host app, tracker workspaces";
    OrgSecretsManage = "org.secrets.manage", Organization, "Organization secrets: provider API keys, registry tokens";
    ServiceAccountsManage = "service_accounts.manage", Organization, "Service accounts and their keys";
    HomesManage = "homes.manage", Organization, "Hosted homes: create, region, maintenance window, restart, export, delete";
    PoolsManage = "pools.manage", Organization, "Pools: private workers, managed capacity, which projects may use them";
    FunctionsManage = "functions.manage", Organization, "The organization’s list of functions";
    TeamView = "team.view", Team, "See the team, its members and its projects";
    TeamManage = "team.manage", Team, "Rename the team, make teams inside it, set its default access";
    TeamMembersManage = "team.members.manage", Team, "Add and remove the team’s members and admins";
    TeamSetupManage = "team.setup.manage", Team, "The team’s presets, skills and MCP servers, and marking them required";
    TeamSpendManage = "team.spend.manage", Team, "Pass part of the team’s budget to the teams inside it";
    ProjectsCreate = "projects.create", Team, "Make projects owned by the team";
    ProjectView = "project.view", Project, "See the board, tasks, threads, diffs, canvases, notes and rules";
    ProjectComment = "project.comment", Project, "Comment on canvases, findings and tasks";
    CoordinatorTalk = "coordinator.talk", Project, "Talk to the coordinator, start, hold or change its plans";
    TasksRun = "tasks.run", Project, "Make and start tasks", writes;
    TasksSteer = "tasks.steer", Project, "Message, interrupt, switch model or agent, stop, reopen, take back, undo", qualified;
    AsksAnswer = "asks.answer", Project, "Answer permission requests and questions", qualified, word;
    ChangesShip = "changes.ship", Project, "Push branches, open pull requests, post screenshots", writes;
    ChangesMerge = "changes.merge", Project, "Merge, and push to the default branch", writes, word;
    ReviewsPost = "reviews.post", Project, "Post reviews on the code host";
    IssuesManage = "issues.manage", Project, "File and change issues in the tracker";
    NotesManage = "notes.manage", Project, "Edit the project’s notes and decisions";
    RunsUse = "runs.use", Project, "Run the project and open its previews";
    TerminalsUse = "terminals.use", Project, "Type into a terminal on a task’s machine";
    WorkDownload = "work.download", Project, "Copy a task’s work to your own computer";
    ComputeSpend = "compute.spend", Project, "Place work on paid cloud capacity, within the member’s limit";
    AutomationsRun = "automations.run", Project, "Run an automation now";
    AutomationsManage = "automations.manage", Project, "Make, change or delete automations";
    ToolsManage = "tools.manage", Project, "The project’s MCP servers, skills and agents";
    RepositoriesManage = "repositories.manage", Project, "Add or leave out repositories";
    RulesTighten = "rules.tighten", Project, "Make agents ask about more";
    RulesLoosen = "rules.loosen", Project, "Make agents ask about less", word;
    ProjectManage = "project.manage", Project, "Name, ink, presets, ship route, review seal, tracker";
    ProjectSetupManage = "project.setup.manage", Project, "The project’s presets, skills and MCP servers, and marking them required";
    SecretsManage = "secrets.manage", Project, "The project’s secrets";
    PlacesManage = "places.manage", Project, "Which pools and workers the project’s work may use";
    ProjectAccess = "project.access", Project, "Grant and revoke access to the project";
    ProjectDelete = "project.delete", Project, "Remove the project", word;
    ProjectTransfer = "project.transfer", Project, "Give the project to another team or owner", word;
}

impl Serialize for Permission {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_every_permission_once_as_resource_dot_action() {
        for (at, permission) in Permission::ALL.iter().enumerate() {
            let name = permission.name();
            assert_eq!(Permission::from_name(name), Some(*permission));
            assert!(
                Permission::ALL[..at]
                    .iter()
                    .all(|other| other.name() != name),
                "{name} twice"
            );
            let parts: Vec<&str> = name.split('.').collect();
            assert!(parts.len() >= 2, "{name}");
            assert!(
                parts.iter().all(|part| !part.is_empty()
                    && part.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')),
                "{name}"
            );
        }
        assert_eq!(Permission::from_name("toString"), None);
    }

    #[test]
    fn gives_a_permission_only_the_flags_it_says() {
        let merge = Permission::ChangesMerge.info();
        assert_eq!(
            (merge.scope, merge.writes, merge.word, merge.qualified),
            (Scope::Project, true, true, false)
        );
        assert!(Permission::TasksSteer.info().qualified);
        assert!(!Permission::OrgView.info().word);
    }

    #[test]
    fn writes_a_permission_by_its_name() {
        assert_eq!(
            serde_json::to_string(&[Permission::TasksRun, Permission::OrgSecretsManage]).unwrap(),
            r#"["tasks.run","org.secrets.manage"]"#
        );
    }
}
