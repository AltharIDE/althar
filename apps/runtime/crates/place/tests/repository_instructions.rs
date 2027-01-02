//! What a project's repositories tell agents, as the coordinator's brief carries it: read from its copies, imports put in
//! place, links never followed, and as much as a brief has room for
//! (packages/runtime/tests/workspace/projects/repositoryInstructions.test.ts, ported case for case).

use std::path::PathBuf;

use althar_rt_place::repository_instructions::{
    Copied, INSTRUCTIONS_ALL, INSTRUCTIONS_EACH, read, section, told,
};
use tempfile::TempDir;

/// A folder standing for a copy, with files in it, and one beside it that isn't in it.
struct Copy {
    #[cfg_attr(
        not(unix),
        expect(dead_code, reason = "only the case of links reads beside the copy")
    )]
    place: TempDir,
    root: PathBuf,
}

impl Copy {
    fn of(files: &[(&str, &str)]) -> Self {
        let place = tempfile::tempdir().unwrap();
        let root = place.path().canonicalize().unwrap().join("copy");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(
            place.path().join("outside.md"),
            "A secret beside the copy.\n",
        )
        .unwrap();
        for (path, text) in files {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Self { place, root }
    }

    fn named(&self, name: &str, within: Option<&str>) -> Copied {
        Copied {
            name: name.to_owned(),
            root: self.root.clone(),
            within: within.map(str::to_owned),
        }
    }

    fn says(&self, within: Option<&str>) -> String {
        told(&read(&self.named("meridian", within)))
    }

    /// Where a file is, as a brief says it.
    fn at(&self, path: &str) -> String {
        let path: PathBuf = path.split('/').collect();
        self.root.join(path).display().to_string()
    }
}

#[test]
fn an_agents_file_is_read_and_one_that_only_imports_it_says_nothing_twice() {
    let copy = Copy::of(&[
        ("AGENTS.md", "# Agents\n\nRun bun run check.\n"),
        ("CLAUDE.md", "@AGENTS.md\n"),
    ]);
    let at = copy.at("AGENTS.md");
    let said = format!("meridian, AGENTS.md ({at}):\n# Agents\n\nRun bun run check.");
    assert_eq!(copy.says(None), said);
}

#[test]
fn an_import_is_put_in_place_one_read_already_named_and_one_outside_left_as_written() {
    let copy = Copy::of(&[
        ("AGENTS.md", "Use Effect on the runtime side.\n"),
        (
            "CLAUDE.md",
            "# Claude\n@AGENTS.md\n@docs/agents.md\n@../outside.md\nSee @docs/agents.md for more.\n",
        ),
        (
            "docs/agents.md",
            "Migrations live in packages/persistence-sqlite.\n",
        ),
    ]);
    let said = copy.says(None);
    assert!(said.contains("meridian, AGENTS.md"));
    let at = copy.at("CLAUDE.md");
    let second = format!(
        "meridian, CLAUDE.md ({at}):\n# Claude\n(AGENTS.md, above)\nMigrations live in \
         packages/persistence-sqlite.\n@../outside.md\nSee @docs/agents.md for more."
    );
    assert!(said.contains(&second), "{said}");
    assert!(!said.contains("A secret"));
}

#[cfg(unix)]
#[test]
fn a_link_is_never_followed_to_a_file_or_through_a_folder_out_of_the_copy() {
    use std::os::unix::fs::symlink;
    let copy = Copy::of(&[]);
    let place = copy.place.path();
    symlink(place.join("outside.md"), copy.root.join("AGENTS.md")).unwrap();
    std::fs::create_dir(place.join("elsewhere")).unwrap();
    std::fs::write(place.join("elsewhere/CLAUDE.md"), "A secret elsewhere.\n").unwrap();
    symlink(place.join("elsewhere"), copy.root.join("apps")).unwrap();
    let said = copy.says(Some("apps"));
    assert_eq!(said, "");
    assert_eq!(section(&said), None);
}

#[test]
fn the_projects_folders_are_read_too_where_it_is_one_folder_of_its_repository() {
    let copy = Copy::of(&[
        ("AGENTS.md", "The whole repository.\n"),
        ("apps/web/CLAUDE.md", "Only the web app.\n"),
    ]);
    let said = copy.says(Some("apps/web"));
    assert!(said.contains("meridian, AGENTS.md"));
    let at = copy.at("apps/web/CLAUDE.md");
    let web = format!("meridian, apps/web/CLAUDE.md ({at}):\nOnly the web app.");
    assert!(said.contains(&web), "{said}");
    let section = section(&said).unwrap();
    assert!(
        section.starts_with("What the project's repositories tell the agents that work in them")
    );
    assert!(section.contains("you still change none"));
}

#[test]
fn as_much_is_carried_as_a_brief_has_room_for_and_it_says_where_the_rest_is() {
    let long = "x".repeat(INSTRUCTIONS_EACH + 500);
    let first = Copy::of(&[("AGENTS.md", &long), ("CLAUDE.md", &long)]);
    let second = Copy::of(&[("AGENTS.md", "Left out.\n")]);
    let both = [first.named("one", None), second.named("two", None)];
    let read: Vec<_> = both.iter().flat_map(read).collect();
    let said = told(&read);
    for file in ["AGENTS.md", "CLAUDE.md"] {
        let cut = format!("… (cut here: the rest is in {})", first.at(file));
        assert!(said.contains(&cut));
    }
    let left = second.at("AGENTS.md");
    let left = format!("two, AGENTS.md: left out for room; it is at {left}");
    assert!(said.contains(&left));
    assert!(!said.contains("Left out."));
    assert!(said.encode_utf16().count() < INSTRUCTIONS_ALL + 1_000);
}
