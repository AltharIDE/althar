//! The built-in roles: few, and fixed in code so they gain new permissions as features are added. People choose between
//! these; every check underneath is against a permission.

use serde::Serialize;

use crate::catalog::Permission::{self, *};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OrganizationRole {
    Owner,
    Admin,
    Member,
    BillingManager,
    Auditor,
}

impl OrganizationRole {
    pub const ALL: &[OrganizationRole] = &[
        Self::Owner,
        Self::Admin,
        Self::Member,
        Self::BillingManager,
        Self::Auditor,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Admin => "admin",
            Self::Member => "member",
            Self::BillingManager => "billing_manager",
            Self::Auditor => "auditor",
        }
    }

    /// What the role may do on the organization itself. A member's invite and project rights are the organization's
    /// settings.
    pub fn permissions(self) -> &'static [Permission] {
        match self {
            Self::Owner => OWNER,
            Self::Admin => ADMINS,
            Self::Member => &[OrgView],
            Self::BillingManager => &[OrgView, BillingView, BillingManage, SpendManage, UsageView],
            Self::Auditor => &[OrgView, UsageView, AuditView, AuditExport],
        }
    }

    /// Owners, admins and members hold a seat. Billing managers and auditors see no project content and are free.
    pub const fn holds_seat(self) -> bool {
        matches!(self, Self::Owner | Self::Admin | Self::Member)
    }

    /// Owners and admins are admin on every project that isn't private.
    pub const fn admin_on_projects(self) -> bool {
        matches!(self, Self::Owner | Self::Admin)
    }
}

/// Access to one project, lowest first: a higher level holds everything a lower one does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectAccess {
    View,
    Contribute,
    Maintain,
    Admin,
}

impl ProjectAccess {
    pub const ALL: &[ProjectAccess] = &[Self::View, Self::Contribute, Self::Maintain, Self::Admin];

    pub const fn name(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::Contribute => "contribute",
            Self::Maintain => "maintain",
            Self::Admin => "admin",
        }
    }

    /// What this level of project access may do.
    pub fn permissions(self) -> &'static [Permission] {
        match self {
            Self::View => &PROJECT[..VIEW],
            Self::Contribute => &PROJECT[..CONTRIBUTE],
            Self::Maintain => &PROJECT[..MAINTAIN],
            Self::Admin => PROJECT,
        }
    }

    pub fn allows(self, permission: Permission) -> bool {
        self.permissions().contains(&permission)
    }
}

/// The higher of two levels, either possibly none.
pub fn higher(a: Option<ProjectAccess>, b: Option<ProjectAccess>) -> Option<ProjectAccess> {
    a.max(b)
}

/// For permissions that come as `own` or `any`: the lowest access that reaches anyone's tasks.
pub const ANY_TASK_FROM: ProjectAccess = ProjectAccess::Maintain;

/// A team admin's rights over their team and the teams inside it. A team member may see the team.
pub const TEAM_ADMIN: &[Permission] = &[
    TeamView,
    TeamManage,
    TeamMembersManage,
    TeamSetupManage,
    TeamSpendManage,
    ProjectsCreate,
];

const ADMINS: &[Permission] = &[
    OrgView,
    OrgManage,
    MembersInvite,
    MembersManage,
    RolesManage,
    BillingView,
    UsageView,
    AuditView,
    IntegrationsManage,
    OrgSecretsManage,
    ServiceAccountsManage,
    HomesManage,
    PoolsManage,
    FunctionsManage,
];

const OWNER: &[Permission] = &[
    OrgView,
    OrgManage,
    MembersInvite,
    MembersManage,
    RolesManage,
    BillingView,
    UsageView,
    AuditView,
    IntegrationsManage,
    OrgSecretsManage,
    ServiceAccountsManage,
    HomesManage,
    PoolsManage,
    FunctionsManage,
    OrgDelete,
    SignInManage,
    BillingManage,
    SpendManage,
    AuditExport,
];

/// Each level's permissions, each level's after the one below it.
const PROJECT: &[Permission] = &[
    // View
    ProjectView,
    ProjectComment,
    // Contribute
    CoordinatorTalk,
    TasksRun,
    TasksSteer,
    AsksAnswer,
    ChangesShip,
    ReviewsPost,
    IssuesManage,
    NotesManage,
    RunsUse,
    WorkDownload,
    ComputeSpend,
    // Maintain
    ChangesMerge,
    TerminalsUse,
    AutomationsRun,
    AutomationsManage,
    ToolsManage,
    RepositoriesManage,
    RulesTighten,
    ProjectManage,
    // Admin
    RulesLoosen,
    ProjectSetupManage,
    SecretsManage,
    PlacesManage,
    Permission::ProjectAccess,
    ProjectDelete,
    ProjectTransfer,
];
const VIEW: usize = 2;
const CONTRIBUTE: usize = VIEW + 11;
const MAINTAIN: usize = CONTRIBUTE + 8;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Scope;

    #[test]
    fn gives_each_role_only_permissions_of_its_own_scope() {
        for role in OrganizationRole::ALL {
            assert!(
                role.permissions()
                    .iter()
                    .all(|p| p.info().scope == Scope::Organization),
                "{role:?}"
            );
        }
        for level in ProjectAccess::ALL {
            assert!(
                level
                    .permissions()
                    .iter()
                    .all(|p| p.info().scope == Scope::Project),
                "{level:?}"
            );
        }
        assert!(TEAM_ADMIN.iter().all(|p| p.info().scope == Scope::Team));
    }

    #[test]
    fn reaches_every_project_permission_from_admin_once() {
        let project: Vec<_> = Permission::ALL
            .iter()
            .filter(|p| p.info().scope == Scope::Project)
            .collect();
        assert_eq!(project.len(), PROJECT.len());
        assert!(project.iter().all(|p| ProjectAccess::Admin.allows(**p)));
        assert_eq!(
            ProjectAccess::View.permissions(),
            &[ProjectView, ProjectComment]
        );
        assert_eq!(
            ProjectAccess::Contribute.permissions().last(),
            Some(&ComputeSpend)
        );
        assert_eq!(
            ProjectAccess::Maintain.permissions().last(),
            Some(&ProjectManage)
        );
    }

    #[test]
    fn gives_owners_all_an_admin_has() {
        assert!(ADMINS.iter().all(|p| OWNER.contains(p)));
        assert_eq!(
            higher(None, Some(ProjectAccess::View)),
            Some(ProjectAccess::View)
        );
        assert_eq!(
            higher(Some(ProjectAccess::Admin), Some(ProjectAccess::View)),
            Some(ProjectAccess::Admin)
        );
    }
}
