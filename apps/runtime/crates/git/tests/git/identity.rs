//! Who a commit of Althar's is written as (packages/runtime/tests/kit/git/commitIdentity.test.ts). Git resolves the author
//! and the committer each on its own, the environment over `author.*`/`committer.*` over `user.*`, so these look at what a
//! real commit is written as.

use std::path::Path;

use althar_git::environment::Variables;
use althar_git::identity::{
    Committer, Identity, Person, Resolved, Role, Source, althar_as, configured_in,
    test_identity_in, test_identity_warning,
};

use crate::support::{althar, environment, environment_with, git, repository, text};

fn from(value: &str, key: &str, origin: &str) -> Source {
    Source {
        value: value.to_owned(),
        key: key.to_owned(),
        origin: origin.to_owned(),
    }
}

/// One role as git resolves it from these sources, its name `Ada` where none is given.
fn person(name: Option<Source>, email: Option<Source>) -> Person {
    let value = |source: &Option<Source>, none: &str| {
        let value = source.as_ref().map(|source| source.value.clone());
        value.unwrap_or_else(|| none.to_owned())
    };
    Person {
        resolved: Some(Resolved {
            name: value(&name, "Ada"),
            email: value(&email, ""),
        }),
        name,
        email,
    }
}

fn both(name: Option<Source>, email: Option<Source>) -> Identity {
    Identity {
        author: person(name.clone(), email.clone()),
        committer: person(name, email),
    }
}

#[test]
fn a_test_identity_is_a_name_t_or_an_address_on_a_test_domain() {
    let config = "/home/you/.gitconfig";
    for (name, email, is_test) in [
        (Some("T"), None, true),
        (None, Some("t@t.test"), true),
        (Some("Fake"), Some("fake@althar.test"), true),
        (Some("Ada"), Some("ada@EXAMPLE.TEST "), true),
        (Some("Tamás"), Some("tamas@pm.me"), false),
        (Some("T. Smith"), Some("t@testing.dev"), false),
        (Some("Ada"), Some("ada@test.example.com"), false),
        (None, None, false),
    ] {
        let identity = both(
            name.map(|name| from(name, "user.name", config)),
            email.map(|email| from(email, "user.email", config)),
        );
        let said = test_identity_warning(&identity);
        assert_eq!(said.is_some(), is_test, "{name:?} {email:?}");
    }
}

#[test]
fn a_test_identity_is_told_with_each_value_its_key_and_where_it_came_from_once() {
    let file = "/home/you/projects/althar/.git/config";
    let said = test_identity_warning(&both(
        Some(from("T", "user.name", file)),
        Some(from("t@t.test", "user.email", file)),
    ));
    assert_eq!(
        said.as_deref(),
        Some(
            "Git here would write commits as a test’s identity (“T” (user.name) from \
             /home/you/projects/althar/.git/config and “t@t.test” (user.email) from \
             /home/you/projects/althar/.git/config), not as you, so Althar commits as itself. Remove it with git config \
             --unset in that file; your own, in ~/.gitconfig, stays."
        )
    );
    let said = test_identity_warning(&Identity {
        author: person(
            None,
            Some(from("t@t.test", "GIT_AUTHOR_EMAIL", "the environment")),
        ),
        committer: person(
            None,
            Some(from("ada@pm.me", "user.email", "/home/you/.gitconfig")),
        ),
    });
    let named = "“t@t.test” from GIT_AUTHOR_EMAIL in Althar’s environment";
    assert!(said.is_some_and(|said| said.contains(named)));
}

#[test]
fn a_test_value_git_made_up_itself_is_gits_own_default() {
    let made = Person {
        resolved: Some(Resolved {
            name: "Ada".to_owned(),
            email: "ada@host.test".to_owned(),
        }),
        name: Some(from("Ada", "user.name", "/home/you/.gitconfig")),
        email: None,
    };
    assert_eq!(
        test_identity_in(&Identity {
            author: made.clone(),
            committer: made
        }),
        [from("ada@host.test", "user.email", "git’s own default")]
    );
}

#[test]
fn reads_each_key_of_gits_config_with_where_it_came_from() {
    let root = if cfg!(windows) { "C:\\work" } else { "/work" };
    let root = Path::new(root);
    let global = root.join("ada").join(".gitconfig");
    let keys = configured_in(
        &root.join("repo"),
        &format!(
            "file:.git/config\tuser.name T\ncommand line:\tuser.email t@t.test\nfile:{}\tAuthor.Name\n",
            text(&global)
        ),
    );
    let own = root.join("repo").join(".git").join("config");
    assert_eq!(keys["user.name"], from("T", "user.name", text(&own)));
    assert_eq!(
        keys["user.email"],
        from("t@t.test", "user.email", "command line:")
    );
    assert_eq!(keys["author.name"], from("", "author.name", text(&global)));
    assert_eq!(keys.len(), 3);
}

/// The repository's config names someone.
fn identify(path: &Path, name: &str, email: &str) {
    git(path, &["config", "user.name", name]);
    git(path, &["config", "user.email", email]);
}

/// Who a real commit is written as, made with `over` as Althar's own environment and `own` over it, as Althar's git runs:
/// `author | committer`; none where git refuses.
fn committed(path: &Path, over: &[(&'static str, &str)], own: &Variables) -> Option<String> {
    let mut env = environment_with(over.iter().copied()).variables().clone();
    env.extend(own.clone());
    let env = althar_git::environment::Environment::of(env);
    // Run bare, with no author of the test's own.
    let run = |args: &[&str]| {
        let ended = std::process::Command::new("git")
            .args(args)
            .current_dir(path)
            .env_clear()
            .envs(env.variables())
            .output()
            .expect("git starts");
        let said = String::from_utf8(ended.stdout).expect("text");
        ended.status.success().then(|| said.trim().to_owned())
    };
    run(&["commit", "-q", "--allow-empty", "-m", "Work"])?;
    run(&["log", "-1", "--format=%an <%ae> | %cn <%ce>"])
}

fn althars() -> Variables {
    Role::ALL.into_iter().flat_map(althar_as).collect()
}

const ALTHAR: &str = "Althar <althar@localhost> | Althar <althar@localhost>";

#[tokio::test]
async fn is_the_person_where_git_has_them_and_althar_where_it_has_no_one() {
    let path = repository();
    let said = althar().committer_identity(&path, &environment()).await;
    let nobody = Committer {
        env: althars(),
        warning: None,
    };
    assert_eq!(said, nobody);
    assert_eq!(committed(&path, &[], &said.env).as_deref(), Some(ALTHAR));
    identify(&path, "Ada", "ada@pm.me");
    let said = althar().committer_identity(&path, &environment()).await;
    let ada = Committer {
        env: Variables::new(),
        warning: None,
    };
    assert_eq!(said, ada);
    assert_eq!(
        committed(&path, &[], &said.env).as_deref(),
        Some("Ada <ada@pm.me> | Ada <ada@pm.me>")
    );
}

#[tokio::test]
async fn is_althar_and_says_so_with_the_file_where_the_repositorys_config_has_a_tests() {
    let path = repository();
    identify(&path, "T", "t@t.test");
    let config = path.join(".git").join("config");
    let found = althar().identity_in(&path, &environment()).await;
    assert_eq!(found.author.name.expect("a name").value, "T");
    assert_eq!(
        found.committer.email.expect("an address").origin,
        text(&config)
    );
    let said = althar().committer_identity(&path, &environment()).await;
    assert_eq!(said.env, althars());
    let named = format!("“t@t.test” (user.email) from {}", text(&config));
    assert!(said.warning.is_some_and(|said| said.contains(&named)));
    assert_eq!(committed(&path, &[], &said.env).as_deref(), Some(ALTHAR));
    // The repository's config is as the test left it: Althar never edits it.
    let kept = git(&path, &["config", "--local", "--get", "user.name"]);
    assert_eq!(kept, "T");
}

#[tokio::test]
async fn a_test_address_in_angle_brackets_is_judged_as_git_resolves_it() {
    let path = repository();
    identify(&path, "Ada", "<t@t.test>");
    // Git itself reads it as t@t.test.
    assert_eq!(
        committed(&path, &[], &Variables::new()).as_deref(),
        Some("Ada <t@t.test> | Ada <t@t.test>")
    );
    let said = althar().committer_identity(&path, &environment()).await;
    assert!(
        said.warning
            .is_some_and(|said| said.contains("“<t@t.test>” (user.email)"))
    );
    assert_eq!(committed(&path, &[], &said.env).as_deref(), Some(ALTHAR));
}

/// What the config and the environment hold, who git writes without the guard, what the warning has in it, and who is
/// written with it.
struct Case {
    config: (&'static str, &'static str),
    author_email: Option<&'static str>,
    over: &'static [(&'static str, &'static str)],
    bare: Option<&'static str>,
    warned: Option<&'static str>,
    written: &'static str,
}

#[tokio::test]
async fn each_role_is_judged_on_its_own_and_only_a_tests_is_althars() {
    const ADA: (&str, &str) = ("Ada", "ada@pm.me");
    const BEA: [(&str, &str); 2] = [
        ("GIT_COMMITTER_NAME", "Bea"),
        ("GIT_COMMITTER_EMAIL", "bea@pm.me"),
    ];
    let cases = [
        // A test author in author.*, though user.* is the person's.
        Case {
            config: ADA,
            author_email: Some("t@t.test"),
            over: &[],
            bare: Some("Ada <t@t.test> | Ada <ada@pm.me>"),
            warned: Some("“t@t.test” (author.email) from "),
            written: "Althar <althar@localhost> | Ada <ada@pm.me>",
        },
        // One in the environment, beside a real committer there.
        Case {
            config: ADA,
            author_email: None,
            over: &[
                ("GIT_AUTHOR_NAME", "T"),
                ("GIT_AUTHOR_EMAIL", "t@t.test"),
                BEA[0],
                BEA[1],
            ],
            bare: Some("T <t@t.test> | Bea <bea@pm.me>"),
            warned: Some("“t@t.test” from GIT_AUTHOR_EMAIL in Althar’s environment"),
            written: "Althar <althar@localhost> | Bea <bea@pm.me>",
        },
        // One in the config, beside a real committer in the environment.
        Case {
            config: ("T", "t@t.test"),
            author_email: None,
            over: &BEA,
            bare: Some("T <t@t.test> | Bea <bea@pm.me>"),
            warned: Some("“T” (user.name) from "),
            written: "Althar <althar@localhost> | Bea <bea@pm.me>",
        },
        // The environment empties its address: git would write one with none.
        Case {
            config: ADA,
            author_email: None,
            over: &[("GIT_AUTHOR_EMAIL", "")],
            bare: Some("Ada <> | Ada <ada@pm.me>"),
            warned: None,
            written: "Althar <althar@localhost> | Ada <ada@pm.me>",
        },
        // Its name: git would refuse.
        Case {
            config: ADA,
            author_email: None,
            over: &[("GIT_AUTHOR_NAME", "")],
            bare: None,
            warned: None,
            written: "Althar <althar@localhost> | Ada <ada@pm.me>",
        },
    ];
    for case in cases {
        let path = repository();
        identify(&path, case.config.0, case.config.1);
        if let Some(email) = case.author_email {
            git(&path, &["config", "author.email", email]);
        }
        let bare = committed(&path, case.over, &Variables::new());
        assert_eq!(bare.as_deref(), case.bare);
        let environment = environment_with(case.over.iter().copied());
        let said = althar().committer_identity(&path, &environment).await;
        match case.warned {
            Some(warned) => assert!(said.warning.is_some_and(|said| said.contains(warned))),
            None => assert_eq!(said.warning, None),
        }
        let written = committed(&path, case.over, &said.env);
        assert_eq!(written.as_deref(), Some(case.written));
    }
}
