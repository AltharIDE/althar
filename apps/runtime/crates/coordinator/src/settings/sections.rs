//! The sections of the Settings screens, by their address, with each setting's words as the screen shows them, what it takes,
//! and when a change to it waits for the person (`SECTIONS`, packages/runtime/src/coordinator/tools/settingsTools.ts).

use std::sync::LazyLock;

use althar_kit::js;
use althar_record::json::Json;

use super::values::{Map, Part, Takes};
use super::words::{
    Diffed, Means, NULL, Names, Room, agents_turned_off, default_efforts, models_turned_off,
    only_accounts,
};

/// What a change to a setting says, where the diff of its value doesn't say it well.
pub type Say = fn(Option<&Json>, Option<&Json>, &dyn Names, Room) -> Vec<String>;

/// One setting of a section.
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    /// What it takes, in words.
    pub words: String,
    pub takes: Takes,
    pub map: Map,
    /// Its lists go by their order.
    pub ordered: bool,
    pub say: Option<Say>,
    /// What its words stand for on a card, where they don't say it.
    pub means: Means,
    /// When a change to it waits for the person's yes, in words; none for one that never does.
    pub asks: Option<&'static str>,
}

impl Field {
    pub fn diffed(&self) -> Diffed {
        Diffed {
            whole: self.map == Map::Whole,
            ordered: self.ordered,
            means: self.means,
        }
    }
}

/// Whose a section is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    Project,
    Althar,
}

/// A section of the Settings screens.
pub struct Section {
    pub id: &'static str,
    pub title: &'static str,
    pub whose: Whose,
    /// What else the screen holds that isn't changed here, and why.
    pub note: Option<&'static str>,
    pub fields: Vec<Field>,
}

impl Section {
    pub fn field(&self, key: &str) -> Option<&Field> {
        self.fields.iter().find(|field| field.key == key)
    }

    /// The keys of its settings, as a refusal lists them.
    pub fn keys(&self) -> String {
        let keys: Vec<&str> = self.fields.iter().map(|field| field.key).collect();
        keys.join(", ")
    }
}

const SWITCH: &str = "true or false";
const KINDS: [&str; 7] = [
    "default-branch",
    "force-push",
    "many-branches",
    "delete-branch",
    "deploy",
    "outside",
    "speak",
];
const INKS: [&str; 12] = [
    "clay", "ochre", "sand", "olive", "moss", "teal", "slate", "indigo", "plum", "rose", "brick",
    "umber",
];
const ROLES: [&str; 6] = [
    "service",
    "frontend",
    "infrastructure",
    "library",
    "docs",
    "other",
];
const STRATEGIES: [&str; 5] = ["first", "most_room", "least_room", "random", "in_order"];
const ENDS: [&str; 4] = ["draft", "ready", "none", "here"];
const LIMITS: [&str; 3] = ["move", "wait", "ask"];
const AFTER_MERGE: [&str; 3] = ["none", "major", "all"];
const WAITS: [&str; 5] = ["smart", "day", "week", "month", "never"];
const SEALS: [&str; 3] = ["ring", "wax", "colophon"];

const TURNED_ON: Option<&str> = Some("turned on");
const MOVES_ON: Option<&str> = Some("it goes on to another agent");
const ENDS_FURTHER: Option<&str> =
    Some("it goes further: here, then none, then draft (or null), then ready");
const REVIEWS_LESS: Option<&str> = Some("it moves, but for major to all");

const WORKED_OUT: Means = &[(NULL, "what Althar works out")];
const EACH_SAYS: Means = &[(NULL, "what each repository says")];
const ENDS_SAID: Means = &[
    ("here", "kept on this computer, nothing pushed"),
    ("none", "its branch pushed, with no pull request"),
    ("draft", "a draft pull request"),
    ("ready", "a pull request, ready for review"),
    (NULL, "a draft pull request, where Althar is connected"),
];
const REVIEWS_SAID: Means = &[
    (
        "major",
        "reviewed, and only blocking and major findings come back",
    ),
    ("all", "reviewed, and any finding comes back"),
    ("none", "no review"),
];
const LIMITS_SAID: Means = &[("move", "it moves to another agent")];

fn one(words: &[&'static str]) -> Takes {
    Takes::One(words.to_vec())
}

fn field(key: &'static str, label: &'static str, words: impl Into<String>, takes: Takes) -> Field {
    Field {
        key,
        label,
        words: words.into(),
        takes,
        map: Map::Named,
        ordered: false,
        say: None,
        means: &[],
        asks: None,
    }
}

fn switch(key: &'static str, label: &'static str) -> Field {
    field(key, label, SWITCH, Takes::Switch)
}

impl Field {
    fn asks(self, asks: Option<&'static str>) -> Self {
        Self { asks, ..self }
    }

    fn map(self, map: Map) -> Self {
        Self { map, ..self }
    }

    fn says(self, say: Say) -> Self {
        let say = Some(say);
        Self { say, ..self }
    }

    fn means(self, means: Means) -> Self {
        Self { means, ..self }
    }

    fn ordered(self) -> Self {
        let ordered = true;
        Self { ordered, ..self }
    }
}

const ONLY_ACCOUNTS: &str = "Accounts its work runs on";

fn parts(parts: Vec<(&'static str, Takes, bool)>) -> Takes {
    let part = |(key, takes, needed)| Part { key, takes, needed };
    Takes::Parts(parts.into_iter().map(part).collect())
}

fn words() -> Takes {
    Takes::list(Takes::Words)
}

fn general() -> Vec<Field> {
    let inks = format!("the ink of the project's mark: {}", INKS.join(", "));
    vec![
        field("name", "Name", "a few words", Takes::Words),
        field("ink", "Colour", inks, one(&INKS)),
    ]
}

fn code() -> Vec<Field> {
    let repository = parts(vec![
        ("role", one(&ROLES), false),
        (
            "changeTarget",
            one(&["upstream", "fork", "upstream_branch"]).or_none(),
            false,
        ),
    ]);
    let container = parts(vec![
        ("id", Takes::Words, true),
        ("name", Takes::Words, true),
    ]);
    let tracker = parts(vec![
        ("connectionId", Takes::Words, true),
        ("container", container.or_none(), true),
    ]);
    let artifacts = parts(vec![
        ("repository", Takes::Words, false),
        ("folder", Takes::Words, false),
        ("how", one(&["pr", "main"]), false),
        ("follow", Takes::Switch, false),
    ]);
    vec![
        field(
            "repositories",
            "Repositories",
            format!(
                "by name, each one's role ({}) and, for a fork, where its work goes (upstream or fork): {{ \"app\": {{ \"role\": \"frontend\" }} }}",
                ROLES.join(", ")
            ),
            Takes::named(repository),
        )
        .asks(Some("a fork's work goes upstream")),
        field(
            "tracker",
            "Tracker",
            "the connection its issues are on, by its id as althar/code-hosts lists it, and where on it ({ id, name }), or null to learn it from its issues",
            tracker.or_none(),
        )
        .map(Map::Whole)
        .means(&[(NULL, "learned from its issues")])
        .asks(Some("it moves")),
        field(
            "artifacts",
            "Artifacts",
            "where Save to repo puts an artifact unless someone picks somewhere else: { repository (by name), folder (in it, ending in /, or \"\" for its root), how (pr: a pull request of its own; main: straight to its default branch), follow (true: each new version committed as it is published) }, naming only what changes; null until the first save sets it",
            artifacts.or_none(),
        )
        .asks(Some(
            "it goes to a repository or a folder it didn't, straight to main, or each version follows",
        )),
    ]
}

/// What a project's tasks and a new project's defaults both hold, by the labels each screen has.
struct Labels {
    end: &'static str,
    push_commits: &'static str,
    post_screenshots: &'static str,
    resolve_conflicts: &'static str,
    move_issues: &'static str,
    after_merge_review: &'static str,
    usage_limit: &'static str,
    rotate_accounts: &'static str,
    account_strategy: &'static str,
}

fn tasks() -> Vec<Field> {
    let files = parts(vec![
        ("writeSkills", Takes::Switch, true),
        ("writeOpenSpec", Takes::Switch, true),
        ("pushProtected", Takes::Switch, true),
    ]);
    vec![
        field(
            "worksIn",
            "New tasks start",
            "worktree (a folder of their own) or checkout (Local, in the person’s checkout)",
            one(&["worktree", "checkout"]),
        )
        .asks(Some("they start in the person’s checkout")),
        field(
            "workToward",
            "Work toward",
            "by repository name, the branch new tasks work toward there, or null for its default branch: { \"app\": \"release/0.8.0\" }",
            Takes::named(Takes::Words.or_none()),
        )
        .means(&[(NULL, "its default branch")])
        .asks(Some("new tasks work toward another branch")),
        field(
            "usageLimit",
            "At an agent’s usage limit",
            "move (to another), wait, or ask",
            one(&LIMITS),
        )
        .means(LIMITS_SAID)
        .asks(MOVES_ON),
        switch("rotateAccounts", "Move to an agent’s next account").asks(TURNED_ON),
        field(
            "accountStrategy",
            "Account strategy",
            "first, most_room, least_room, random, or in_order",
            one(&STRATEGIES),
        )
        .asks(Some("it was first, which moves to no other account")),
        field(
            "onlyAccounts",
            ONLY_ACCOUNTS,
            "by agent id, the account ids it may use, or null for every account",
            Takes::named(words()).or_none(),
        )
        .map(Map::Whole)
        .says(|before, after, names, room| only_accounts(ONLY_ACCOUNTS, before, after, names, room))
        .means(&[(NULL, "every account")])
        .asks(Some(
            "an account is let in, as every one is where none that is there is left",
        )),
        field(
            "branchPattern",
            "Branch names",
            "a pattern, or null for what each repository says",
            Takes::Words.or_none(),
        )
        .means(EACH_SAYS),
        field(
            "titlePattern",
            "Pull request titles",
            "a pattern, or null for what each repository says",
            Takes::Words.or_none(),
        )
        .means(EACH_SAYS),
        field(
            "end",
            "How a task ends",
            "draft, ready (a pull request), none (its branch pushed), here (kept on this computer, nothing pushed), or null for a draft where Althar is connected",
            one(&ENDS).or_none(),
        )
        .means(ENDS_SAID)
        .asks(ENDS_FURTHER),
        switch("pushCommits", "Push the lead’s commits automatically").asks(TURNED_ON),
        switch("postScreenshots", "Post screenshots automatically").asks(TURNED_ON),
        switch("resolveConflicts", "Resolve conflicts automatically").asks(TURNED_ON),
        switch("moveIssues", "Move issues automatically").asks(TURNED_ON),
        switch(
            "linkIssues",
            "Link pull requests on their issues (a comment on ClickUp)",
        )
        .asks(TURNED_ON),
        field(
            "afterMergeReview",
            "After a small change merges",
            "major (reviewed; only blocking and major findings come back to the person), all (any finding comes back), or none (no review after the merge)",
            one(&AFTER_MERGE),
        )
        .means(REVIEWS_SAID)
        .asks(REVIEWS_LESS),
        field(
            "repositoryFiles",
            "Skill and OpenSpec files",
            "{ \"writeSkills\", \"writeOpenSpec\", \"pushProtected\" }, each true or false",
            files,
        )
        .map(Map::Whole)
        .asks(Some("any of them turned on")),
    ]
}

fn rules() -> Vec<Field> {
    let kinds = || format!("a list of the rules' kinds: {}", KINDS.join(", "));
    let command = parts(vec![
        ("pattern", Takes::Words, true),
        ("decision", one(&["ask", "never", "allow"]), true),
        ("match", one(&["prefix", "exact"]), false),
    ]);
    vec![
        field(
            "permissions",
            "What no rule keeps",
            "ask, coordinator (it decides) or rules (allowed)",
            one(&["ask", "coordinator", "rules"]),
        )
        .means(&[
            ("ask", "asked about"),
            ("coordinator", "the coordinator decides"),
            ("rules", "allowed"),
        ])
        .asks(Some("it goes toward fewer asks: ask, then coordinator, then rules")),
        switch("allowEverything", "Allow everything").asks(TURNED_ON),
        field("alwaysAsk", "Ask me", kinds(), Takes::list(one(&KINDS)))
            .asks(Some("a kind taken out, unless it moves to Never")),
        field("never", "Never", kinds(), Takes::list(one(&KINDS)))
            .asks(Some("a kind taken out")),
        field("alwaysAllow", "Always allow", kinds(), Takes::list(one(&KINDS)))
            .asks(Some("a kind added")),
        field(
            "commands",
            "Commands",
            "the whole list of commands named: { \"pattern\": \"npm publish\", \"decision\": \"ask\" | \"never\" | \"allow\", \"match\"?: \"prefix\" | \"exact\" }",
            Takes::list(command),
        )
        .asks(Some(
            "a command taken out of never or ask, moved toward allow, or allowed",
        )),
        field(
            "sandboxCommands",
            "Commands that run outside the sandbox",
            "the whole list, by how each starts",
            words(),
        )
        .asks(Some("a command added")),
        field(
            "sandboxHosts",
            "Hosts the sandbox reaches",
            "the whole list, by name",
            words(),
        )
        .asks(Some("a host added")),
        switch("leadsReachWeb", "Leads can reach the web").asks(TURNED_ON),
    ]
}

fn running() -> Vec<Field> {
    let setup = parts(vec![
        ("copy", words(), true),
        ("commands", words(), true),
        ("teardown", words(), false),
    ]);
    vec![
        field(
            "setup",
            "Setup before each task",
            "by repository name, { \"copy\": [files from its checkout], \"commands\": [lines run in each new worktree] }, or null for what Althar works out",
            Takes::named(setup.or_none()),
        )
        .map(Map::Each)
        .ordered()
        .means(WORKED_OUT)
        .asks(Some("a file or a command is added or moved, or Althar works it out")),
    ]
}

fn agents() -> Vec<Field> {
    vec![
        field(
            "efforts",
            "Default efforts",
            "by \"agent/model\" (as list_models names them), the effort a session on it starts at, or null for the agent's own: { \"claude-code/opus\": \"high\" }",
            Takes::named(Takes::Words.or_none()),
        )
        .map(Map::Forgets)
        .says(default_efforts)
        .asks(Some("an effort isn't lower than it was")),
        field(
            "turnedOff",
            "Models turned off",
            "by agent id, the whole list of its models turned off: { \"codex\": [\"gpt-6.1-luna\"] }",
            Takes::named(words()),
        )
        .says(models_turned_off)
        .asks(Some("a model is turned on")),
        field(
            "agentsOff",
            "Agents turned off",
            "the whole list of agent ids turned off as a whole: none of their models takes work, and their work goes to the next fallback: [\"opencode\"]",
            words(),
        )
        .says(agents_turned_off)
        .asks(Some("an agent is turned on")),
    ]
}

fn skills() -> Vec<Field> {
    vec![
        field(
            "skills",
            "Skills on",
            "by skill id, true for on, false for off: { \"frontend-design\": false }",
            Takes::named(Takes::Switch),
        )
        .asks(TURNED_ON),
    ]
}

fn computers() -> Vec<Field> {
    vec![
        field(
            "workersAtOnce",
            "Agents at once, on each worker",
            "by worker id, a number from 1 to 16, or null for what Althar works out from its cores and memory; only those named change",
            Takes::named(Takes::Within(1, 16).or_none()),
        )
        .means(WORKED_OUT)
        .asks(Some("a number isn't lower than it was")),
    ]
}

fn this_mac() -> Vec<Field> {
    vec![
        field(
            "agentsAtOnce",
            "Agents at once",
            "a number from 1 to 16, or null for what Althar works out",
            Takes::Within(1, 16).or_none(),
        )
        .means(WORKED_OUT)
        .asks(Some("more may work at once")),
        field(
            "folderWait",
            "When finished tasks’ folders go",
            WAITS.join(", "),
            one(&WAITS),
        )
        .asks(Some("they go sooner")),
        switch("automationsPaused", "Pause all automations").asks(Some("un-paused")),
    ]
}

fn defaults(labels: &Labels) -> Vec<Field> {
    vec![
        field("end", labels.end, "draft, ready or none", one(&ENDS))
            .means(ENDS_SAID)
            .asks(ENDS_FURTHER),
        switch("pushCommits", labels.push_commits).asks(TURNED_ON),
        switch("postScreenshots", labels.post_screenshots).asks(TURNED_ON),
        switch("resolveConflicts", labels.resolve_conflicts).asks(TURNED_ON),
        switch("moveIssues", labels.move_issues).asks(TURNED_ON),
        field(
            "afterMergeReview",
            labels.after_merge_review,
            "major (only blocking and major findings come back), all, or none (no review after the merge)",
            one(&AFTER_MERGE),
        )
        .means(REVIEWS_SAID)
        .asks(REVIEWS_LESS),
        field(
            "usageLimit",
            labels.usage_limit,
            "move, wait or ask",
            one(&LIMITS),
        )
        .means(LIMITS_SAID)
        .asks(MOVES_ON),
        switch("rotateAccounts", labels.rotate_accounts).asks(TURNED_ON),
        field(
            "accountStrategy",
            labels.account_strategy,
            "first, most_room, least_room, random, or in_order",
            one(&STRATEGIES),
        )
        .asks(Some("it was first, which moves to no other account")),
    ]
}

fn every_task() -> Vec<Field> {
    let mut fields = vec![
        field(
            "countdown",
            "Plan countdown",
            "seconds: 0, 10, 25 or 60",
            Takes::Number(&[0, 10, 25, 60]),
        )
        .asks(Some("it is shorter")),
        field(
            "rounds",
            "Review rounds",
            "1, 2, 3 or 5",
            Takes::Number(&[1, 2, 3, 5]),
        )
        .asks(Some("there are more, or fewer")),
        field(
            "roundsOut",
            "When rounds run out",
            "settled (go on once findings are settled) or ask",
            one(&["settled", "ask"]),
        )
        .asks(Some("it no longer asks")),
        field(
            "sendMidTurn",
            "What sending does while an agent is mid-turn",
            "queue (it waits for the turn to end) or steer (it goes to the agent at once)",
            one(&["queue", "steer"]),
        ),
    ];
    fields.extend(defaults(&Labels {
        end: "New projects: when a task is done",
        push_commits: "New projects: push the lead’s commits automatically",
        post_screenshots: "New projects: post screenshots to pull requests automatically",
        resolve_conflicts: "New projects: resolve merge conflicts automatically",
        move_issues: "New projects: move issues along with their tasks",
        after_merge_review: "New projects: after a small change merges",
        usage_limit: "New projects: at an agent’s usage limit",
        rotate_accounts: "New projects: try an agent’s other accounts first",
        account_strategy: "New projects: account strategy",
    }));
    fields
}

fn pull_requests() -> Vec<Field> {
    let route = parts(vec![
        ("review", Takes::Switch, true),
        ("far", one(&["push", "ready", "merge"]), true),
    ]);
    vec![
        switch(
            "postTeamReviews",
            "Post reviews of the team’s pull requests without asking",
        )
        .asks(TURNED_ON),
        switch("coAuthor", "Althar as co-author"),
        switch("reviewSeal", "The review seal"),
        field("reviewSealStyle", "The seal’s look", SEALS.join(", "), one(&SEALS)),
        field(
            "shipRoute",
            "Ship’s default route",
            "{ review: true or false, far: push, ready or merge }, or null for each task’s own (its review, then as far as its ending)",
            route.or_none(),
        )
        .map(Map::Whole)
        .means(&[(NULL, "each task’s own")])
        .asks(Some("it goes further, or no review comes first")),
    ]
}

const PROJECT: Whose = Whose::Project;
const ALTHAR: Whose = Whose::Althar;
const IN_THE_WINDOW: &str = "Kept in the window on this computer: the person sets these there.";

/// The person's Althar account.
const ACCOUNT: &str = "althar/account";

/// Every section, in the order the screens have them. The person's Althar account is one an agent
/// reads only while accounts are on ([`shown`]).
pub static SECTIONS: LazyLock<Vec<Section>> = LazyLock::new(|| {
    let section = |id, title, whose, note, fields| Section {
        id,
        title,
        whose,
        note,
        fields,
    };
    vec![
        section("project/general", "General", PROJECT, None, general()),
        section(
            "project/code",
            "Code and issues",
            PROJECT,
            Some(
                "Adding a repository, connecting a code host or a tracker, and leaving a repository out are the person's: say so, and they do it here.",
            ),
            code(),
        ),
        section(
            "project/tasks",
            "Tasks",
            PROJECT,
            Some(
                "Where its tasks start, how they go, and what a finished task makes: its pull request and its issue. What new projects start with is althar/tasks.",
            ),
            tasks(),
        ),
        section("project/rules", "Rules", PROJECT, None, rules()),
        section(
            "project/running",
            "Running",
            PROJECT,
            Some("What the project runs is set_run_command and keep_run."),
            running(),
        ),
        section(
            "project/instructions",
            "Instructions",
            PROJECT,
            Some(
                "The person's own instructions for this project, in their words, which every brief gives after those for every project (althar/instructions). Only the person changes them, in the project's settings.",
            ),
            Vec::new(),
        ),
        section(
            "project/notes",
            "Notes",
            PROJECT,
            Some("Keep one with keep_note, drop one with drop_note."),
            Vec::new(),
        ),
        section(
            "althar/agents",
            "Agents",
            ALTHAR,
            Some("Signing an agent's accounts in or out is the person's."),
            agents(),
        ),
        section(
            "althar/mcp-servers",
            "MCP servers",
            ALTHAR,
            Some(
                "The person's own servers, from their agents' settings, and which roles get each. Which roles get one, and keeping their agents' servers the same, are the person's: sync writes into files that are theirs.",
            ),
            Vec::new(),
        ),
        section(
            "althar/skills",
            "Skills",
            ALTHAR,
            Some("Installing and removing a skill is the person's."),
            skills(),
        ),
        section(
            "althar/instructions",
            "Instructions",
            ALTHAR,
            Some(
                "The person's own instructions for every project, in their words, which every brief gives before the project's (project/instructions). Only the person changes them, in Settings.",
            ),
            Vec::new(),
        ),
        section(
            "althar/code-hosts",
            "Code hosts and trackers",
            ALTHAR,
            Some("Connecting, signing in and removing a connection are the person's."),
            Vec::new(),
        ),
        section(
            "althar/computers",
            "Computers",
            ALTHAR,
            Some(
                "Where the workspace's agents run: the workspace, and the workers it runs tasks on, as many side by side as each takes. Adding a worker and removing one are the person's.",
            ),
            computers(),
        ),
        section(
            "althar/this-mac",
            "Work on this computer",
            ALTHAR,
            Some(
                "Keeping awake, CPU and memory in the bar, opening at login, and dictation (the microphone and the speech model) are kept in the window; the person sets them there.",
            ),
            this_mac(),
        ),
        section(
            "althar/tasks",
            "Tasks",
            ALTHAR,
            Some(
                "How every task goes (the first four), and what the rules of a new project start with (the rest): changing one of those leaves the projects there already as they are; a project’s own is project/tasks. Allow everything is the default for every project.",
            ),
            every_task(),
        ),
        section(
            "althar/pull-requests",
            "Pull requests",
            ALTHAR,
            None,
            pull_requests(),
        ),
        section(
            "althar/notifications",
            "Notifications",
            ALTHAR,
            Some(IN_THE_WINDOW),
            Vec::new(),
        ),
        section(
            "althar/appearance",
            "Appearance",
            ALTHAR,
            Some(IN_THE_WINDOW),
            Vec::new(),
        ),
        section(
            "althar/editor-and-browser",
            "Editor and browser",
            ALTHAR,
            Some(IN_THE_WINDOW),
            Vec::new(),
        ),
        section(
            ACCOUNT,
            "Your account",
            ALTHAR,
            Some("The person’s Althar account: they sign in and out there, in their browser."),
            Vec::new(),
        ),
        section(
            "althar/about",
            "About Althar",
            ALTHAR,
            Some(
                "Usage data and crash reports are kept in the window on this computer: the person sets them there.",
            ),
            Vec::new(),
        ),
    ]
});

/// Where a section of Althar's own went, by its address from before they moved (`MOVED_SETTINGS_SECTIONS`): a change recorded
/// before keeps the old one.
fn moved(id: &str) -> Option<&'static str> {
    Some(match id {
        "plans-and-reviews" | "new-projects" => "tasks",
        "reviews" => "pull-requests",
        "editor" | "browser" => "editor-and-browser",
        "dictation" => "this-mac",
        _ => return None,
    })
}

/// The section an agent names, or a change was recorded by.
pub fn section_of(id: &str) -> Option<&'static Section> {
    let wanted = js::trim(id).to_lowercase();
    let wanted = wanted.strip_prefix('/').unwrap_or(&wanted);
    let named = |one: &&Section| {
        let last = one.id.split_once('/').map(|(_, last)| last);
        one.id == wanted || last == Some(wanted)
    };
    if let Some(found) = SECTIONS.iter().find(named) {
        return Some(found);
    }
    if wanted.starts_with("project/") {
        return None;
    }
    let old = wanted.strip_prefix("althar/").unwrap_or(wanted);
    let id = format!("althar/{}", moved(old)?);
    SECTIONS.iter().find(|one| one.id == id)
}

/// The sections an agent reads: the person's Althar account only while accounts are on (`accounts`).
pub fn shown(accounts: bool) -> impl Iterator<Item = &'static Section> {
    (SECTIONS.iter()).filter(move |section| accounts || section.id != ACCOUNT)
}

/// The sections' addresses, as a refusal lists them.
pub fn all_ids(accounts: bool) -> String {
    let ids: Vec<&str> = shown(accounts).map(|one| one.id).collect();
    ids.join(", ")
}
