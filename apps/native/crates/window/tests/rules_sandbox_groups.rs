//! The sandbox's two lists, grouped by what each entry is for, the same way every time (`sandboxGroups.test.ts`).

use althar_window::features::rules::sandbox_groups::{
    Group, SandboxKind, command_group_of, command_groups, domain_of, group_of_typed, owner_of,
    program_of, site_groups,
};

/// Commands, and the group each goes in: a project's own list, as Althar gathers one, then what a person may add.
const CASES: [(&str, &str); 71] = [
    ("playwright", "Tests"),
    ("vitest", "Tests"),
    ("jest", "Tests"),
    ("vp test", "Tests"),
    ("bunx vp test run", "Tests"),
    ("bunx vp test run --coverage", "Tests"),
    ("bunx vp test bench --run", "Tests"),
    ("bunx vp test run --config vite.agents.config.ts", "Tests"),
    ("node scripts/e2e.ts", "Tests"),
    ("npm run test", "Tests"),
    ("electron", "Servers and apps"),
    ("node dist/althar.js", "Servers and apps"),
    ("node dist/althar-host.js", "Servers and apps"),
    ("node relay/main.ts", "Servers and apps"),
    ("bunx wrangler dev", "Servers and apps"),
    ("vp dev", "Servers and apps"),
    ("vite", "Servers and apps"),
    ("next dev", "Servers and apps"),
    ("next start", "Servers and apps"),
    ("astro dev", "Servers and apps"),
    ("nuxt dev", "Servers and apps"),
    ("storybook dev", "Servers and apps"),
    ("webpack serve", "Servers and apps"),
    ("react-scripts start", "Servers and apps"),
    ("docker", "Servers and apps"),
    ("docker-compose", "Servers and apps"),
    ("npm run dev", "Servers and apps"),
    ("npm run start", "Servers and apps"),
    ("$HOME/.cargo/bin/cargo run -- migrate", "Servers and apps"),
    ("$HOME/.cargo/bin/cargo run -- serve", "Servers and apps"),
    ("cargo fetch", "Builds and packages"),
    ("xcrun simctl", "Apple and Android"),
    ("xcrun devicectl", "Apple and Android"),
    ("xcrun xctrace", "Apple and Android"),
    ("xcodebuild", "Apple and Android"),
    ("pod install", "Apple and Android"),
    ("bundle exec pod install", "Apple and Android"),
    ("emulator", "Apple and Android"),
    ("gradle", "Apple and Android"),
    ("./gradlew", "Apple and Android"),
    ("expo run:ios", "Apple and Android"),
    ("expo run:android", "Apple and Android"),
    ("bunx expo start --dev-client", "Apple and Android"),
    ("npx expo prebuild -p ios", "Apple and Android"),
    (
        "security find-identity -v -p codesigning",
        "Apple and Android",
    ),
    ("git submodule", "Git"),
    ("git submodule update --init", "Git"),
    ("rm -rf vendor/althar", "This Mac"),
    ("ps", "This Mac"),
    ("env -i", "This Mac"),
    ("open", "This Mac"),
    ("osascript", "This Mac"),
    ("CI=1 NODE_ENV=test vitest run", "Tests"),
    ("env -u HOME FOO=1 jest", "Tests"),
    ("npx -y playwright test", "Tests"),
    ("npx -p @playwright/test playwright install", "Tests"),
    ("bun x vite build", "Builds and packages"),
    ("pnpm dlx storybook dev", "Servers and apps"),
    ("npm test", "Tests"),
    ("yarn dev", "Servers and apps"),
    ("npm install", "Builds and packages"),
    ("node_modules/.bin/vitest", "Tests"),
    ("./scripts/e2e.sh", "Tests"),
    ("./scripts/release-build.sh", "Builds and packages"),
    ("python3 manage.py runserver", "Servers and apps"),
    ("deno run server.ts", "Servers and apps"),
    ("cargo test", "Tests"),
    ("go run ./cmd/api", "Servers and apps"),
    ("gh pr view", "Git"),
    ("terraform", "Other"),
    ("my-own-tool --flag", "Other"),
];

fn owned(all: &[&str]) -> Vec<String> {
    all.iter().map(|one| one.to_string()).collect()
}

fn names(groups: &[Group]) -> Vec<&str> {
    groups.iter().map(|group| group.name.as_str()).collect()
}

fn items<'a>(groups: &'a [Group], name: &str) -> &'a [String] {
    let group = groups.iter().find(|group| group.name == name);
    group
        .map(|group| group.items.as_slice())
        .unwrap_or_default()
}

fn all_sorted(groups: &[Group]) -> Vec<String> {
    let mut all: Vec<String> = groups.iter().flat_map(|one| one.items.clone()).collect();
    all.sort();
    all
}

#[test]
fn a_command_goes_in_its_group() {
    for (command, group) in CASES {
        assert_eq!(command_group_of(command).as_str(), group, "{command}");
    }
}

#[test]
fn is_run_by_what_is_past_its_runners_and_variables() {
    assert_eq!(program_of("CI=1 bunx --bun vite").program, "vite");
    assert_eq!(program_of("bundle exec pod install").program, "pod");
    assert_eq!(program_of("env -i").program, "env");
    assert_eq!(program_of("$HOME/.cargo/bin/cargo run").program, "cargo");
}

const COMMANDS: [&str; 10] = [
    "vitest",
    "cargo fetch",
    "xcrun simctl",
    "vite",
    "jest",
    "git submodule",
    "ps",
    "terraform",
    "bunx vp test run",
    "vp test",
];

#[test]
fn commands_come_in_one_order_each_once_a_program_s_together() {
    let groups = command_groups(&owned(&COMMANDS));
    assert_eq!(
        names(&groups),
        [
            "Tests",
            "Servers and apps",
            "Builds and packages",
            "Apple and Android",
            "Git",
            "This Mac",
            "Other"
        ]
    );
    let mut all = owned(&COMMANDS);
    all.sort();
    assert_eq!(all_sorted(&groups), all);
    assert_eq!(
        items(&groups, "Tests"),
        ["jest", "vitest", "bunx vp test run", "vp test"]
    );
    assert_eq!(
        all_sorted(&command_groups(&owned(&["vite", "vite"]))).len(),
        1
    );
    assert!(command_groups(&[]).is_empty());
}

#[test]
fn never_move_the_rest_when_one_is_added() {
    let groups = command_groups(&owned(&COMMANDS));
    let mut more = owned(&COMMANDS);
    more.push("npm run dev".to_owned());
    let after = command_groups(&more);
    for group in &groups {
        let mut now = items(&after, &group.name).to_vec();
        now.retain(|item| item != "npm run dev");
        assert_eq!(now, group.items);
    }
}

#[test]
fn a_site_is_its_owner_s_the_longest_name_it_ends_with_winning() {
    assert_eq!(
        owner_of("playwright.download.prss.microsoft.com"),
        Some("Playwright")
    );
    assert_eq!(owner_of("login.microsoft.com"), None);
    assert_eq!(owner_of("objects.githubusercontent.com"), Some("GitHub"));
    assert_eq!(owner_of("notgithub.com"), None);
    assert_eq!(owner_of("localhost"), Some("This Mac"));
    assert_eq!(owner_of("127.0.0.1"), Some("This Mac"));
}

#[test]
fn has_its_own_domain_three_names_deep_under_a_shared_or_a_country_s_ending() {
    for (host, domain) in [
        ("api.example.com", "example.com"),
        ("shop.example.co.uk", "example.co.uk"),
        ("me.github.io", "me.github.io"),
        ("docs.my-app.vercel.app", "my-app.vercel.app"),
        ("*.example.com", "example.com"),
        ("10.0.0.4", "10.0.0.4"),
    ] {
        assert_eq!(domain_of(host), domain);
    }
}

#[test]
fn sites_go_by_owner_then_by_a_domain_with_several_this_mac_and_other_last() {
    let hosts = owned(&[
        "github.com",
        "api.github.com",
        "raw.githubusercontent.com",
        "registry.npmjs.org",
        "cdn.playwright.dev",
        "playwright.download.prss.microsoft.com",
        "playwright.azureedge.net",
        "api.example.com",
        "cdn.example.com",
        "lonely.dev",
        "localhost",
    ]);
    let groups = site_groups(&hosts);
    assert_eq!(
        names(&groups),
        [
            "example.com",
            "GitHub",
            "npm",
            "Playwright",
            "This Mac",
            "Other"
        ]
    );
    // A domain's sites together, its own first.
    assert_eq!(
        items(&groups, "GitHub"),
        ["github.com", "api.github.com", "raw.githubusercontent.com"]
    );
    let mut all = hosts.clone();
    all.sort();
    assert_eq!(all_sorted(&groups), all);
    assert_eq!(items(&groups, "Other"), ["lonely.dev"]);
}

#[test]
fn names_where_a_typed_entry_goes_as_it_would_stand_among_the_rest() {
    let hosts = |value: &str, all: &[&str]| group_of_typed(SandboxKind::Hosts, value, &owned(all));
    assert_eq!(
        group_of_typed(SandboxKind::Commands, "npx vitest", &[]),
        "Tests"
    );
    // A second site of one domain makes it a group of its own.
    assert_eq!(
        hosts("cdn.example.com", &["api.example.com"]),
        "example.com"
    );
    assert_eq!(hosts("cdn.example.com", &[]), "Other");
}
