//! What git said when it failed, in a line, with nothing that signs Althar in left in it, wherever it is shown or logged
//! (packages/runtime/tests/kit/git/gitSaid.test.ts). What the store's words make of it (`words`, `summarize`) is owed to
//! the crate that says errors.

use std::time::Duration;

use althar_git::said::{
    git_fields, git_line, git_summary, home_shortened, redacted, subcommand_of,
};
use althar_git::{GitFailed, GitFailure};

const HOME: &str = "/home/someone";

fn failed(args: &[&str], stderr: &str) -> GitFailure {
    GitFailure {
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: format!("{HOME}/projects/orchy").into(),
        stderr: stderr.to_owned(),
        ..GitFailure::default()
    }
}

fn summary(args: &[&str], stderr: &str) -> String {
    git_summary(&failed(args, stderr), Some(HOME))
}

#[test]
fn names_the_subcommand_and_the_line_of_gits_that_says_most() {
    let cases: [(&[&str], &str, &str); 7] = [
        (
            &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
            "fatal: gitfile does not point to a valid repository: \
             /home/someone/.local/share/althar/worktrees/orchy/fix-login/orchy/.git",
            "git rev-parse: gitfile does not point to a valid repository: \
             ~/.local/share/althar/worktrees/orchy/fix-login/orchy/.git",
        ),
        // The fatal line before what git said around it.
        (
            &["fetch", "--quiet", "https://github.com/acme/orchy.git"],
            "remote: Repository not found.\nfatal: repository 'https://github.com/acme/orchy.git/' not found\nhint: check \
             the URL",
            "git fetch: repository 'https://github.com/acme/orchy.git/' not found",
        ),
        // The error line where there is no fatal one.
        (
            &["merge", "--no-edit", "origin/main"],
            "error: Your local changes to the following files would be overwritten by merge:\n\tsrc/a.ts\nPlease commit \
             your changes or stash them before you merge.\nAborting",
            "git merge: Your local changes to the following files would be overwritten by merge:",
        ),
        // Without the advice after a remote it couldn't read, for what ssh said.
        (
            &["fetch", "origin"],
            "git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.\n\nPlease make \
             sure you have the correct access rights\nand the repository exists.",
            "git fetch: git@github.com: Permission denied (publickey).",
        ),
        (
            &["fetch", "origin", "+refs/heads/nope:refs/x"],
            "fatal: couldn't find remote ref refs/heads/nope",
            "git fetch: couldn't find remote ref refs/heads/nope",
        ),
        // The last line where nothing is marked.
        (
            &["worktree", "add", "x"],
            "Preparing worktree (new branch)\nsomething went wrong",
            "git worktree: something went wrong",
        ),
        // What git said before its usage, not the usage.
        (
            &["diff", "--name-only"],
            "warning: Not a git repository. Use --no-index to compare two paths outside a working tree\nusage: git diff \
             --no-index [<options>] <path> <path>\n\nDiff output format options\n    --output <file>       output to a \
             specific file",
            "git diff: Not a git repository. Use --no-index to compare two paths outside a working tree",
        ),
    ];
    for (args, stderr, said) in cases {
        assert_eq!(summary(args, stderr), said);
    }
}

#[test]
fn says_how_it_ended_where_git_said_nothing() {
    let cases = [
        (
            GitFailure {
                code: Some(1),
                ..failed(&["rev-parse", "--verify", "--quiet", "nope"], "")
            },
            "git rev-parse: failed with code 1",
        ),
        (
            GitFailure {
                timed_out: Some(Duration::from_secs(120)),
                ..failed(&["fetch", "origin"], "")
            },
            "git fetch: no answer in 120 s",
        ),
        (
            GitFailure {
                signal: Some("SIGTERM".to_owned()),
                ..failed(&["status"], "")
            },
            "git status: stopped by SIGTERM",
        ),
        (
            GitFailure {
                reason: Some("git said more than Althar reads.".to_owned()),
                ..failed(&["status"], "")
            },
            "git status: git said more than Althar reads",
        ),
        (failed(&[], ""), "git: failed"),
    ];
    for (failure, said) in cases {
        assert_eq!(git_summary(&failure, Some(HOME)), said);
    }
}

#[test]
fn finds_the_subcommand_past_options_before_it() {
    for (args, sub) in [
        (&["--no-pager", "core.x=1"][..], ""),
        (
            &["-c", "core.hooksPath=/dev/null", "status", "--short"],
            "status",
        ),
        (
            &["--git-dir", "/x/.git", "--work-tree", "/x", "diff"],
            "diff",
        ),
    ] {
        assert_eq!(subcommand_of(args), sub);
    }
}

#[test]
fn cuts_a_very_long_line_short() {
    let said = git_line(&format!("fatal: {}", "x".repeat(500)), Some(HOME));
    assert_eq!(said.chars().count(), 240);
    assert!(said.ends_with('…'));
}

#[test]
fn shortens_the_home_folder_only_where_it_is_one() {
    for (text, home, said) in [
        ("/a/b", "/", "/a/b"),
        ("/a/b", "", "/a/b"),
        (
            "/home/someone/a and /home/someone-other/b",
            HOME,
            "~/a and /home/someone-other/b",
        ),
    ] {
        assert_eq!(home_shortened(text, home), said);
    }
}

#[test]
fn is_a_failures_message_so_what_prints_it_says_it() {
    let error = GitFailed::from(failed(
        &["rev-parse", "HEAD"],
        "fatal: not a git repository: /x/.git",
    ));
    assert_eq!(
        error.to_string(),
        "git rev-parse: not a git repository: /x/.git"
    );
}

/// A token, and what a header carries of it.
fn secrets() -> (String, String) {
    use base64::Engine as _;
    let token = "ghp_made_up_for_a_test".to_owned();
    let basic = base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{token}"));
    (token, basic)
}

#[test]
fn blanks_headers_and_what_config_carries_of_them() {
    let (token, basic) = secrets();
    for text in [
        format!("Authorization: Basic {basic}"),
        format!("> authorization: bearer {token}"),
        format!("-c http.extraHeader=AUTHORIZATION: basic {basic}"),
        format!("http.https://github.com/.extraheader AUTHORIZATION: basic {basic}"),
        format!("GIT_CONFIG_VALUE_0=AUTHORIZATION: basic {basic}"),
    ] {
        let out = redacted(&text);
        assert!(!out.contains(&basic) && !out.contains(&token), "{text}");
        assert!(out.contains("[redacted]"), "{text}");
    }
}

#[test]
fn blanks_credentials_in_a_url_keeping_its_host() {
    let said = |who: &str| {
        format!(
            "fatal: unable to access 'https://{who}@github.com/acme/orchy.git/': The requested URL returned error: 403"
        )
    };
    // A credential with an `@` in it goes whole, up to the last before the host.
    for who in ["x-access-token:s3cret", "me:p@ss@w", "me@corp.test:pw"] {
        assert_eq!(redacted(&said(who)), said("[redacted]"), "{who}");
    }
    let path = "https://github.com/acme/a@b";
    assert_eq!(redacted(path), path);
}

#[test]
fn blanks_anything_shaped_like_a_token() {
    for secret in [
        secrets().0,
        "github_pat_made_up_for_a_test".to_owned(),
        "glpat-made-up-for-a-test".to_owned(),
        "ATBBmade-up-for-a-test".to_owned(),
        "xoxb-made-up-for-a-test".to_owned(),
        "lin_api_madeUpOnlyForATest".to_owned(),
        "eyJmade-up-for.a-test-of-it.not-a-token".to_owned(),
        "MadeUpForATestMadeUpForATest0000".to_owned(),
    ] {
        assert_eq!(
            redacted(&format!("said {secret} there")),
            "said [redacted] there"
        );
    }
}

#[test]
fn keeps_commit_ids_branches_and_the_paths_of_tasks() {
    for text in [
        "fatal: bad object 3f786850e387550fdab836ed7e6dc881de23001b",
        "error: cannot lock ref refs/heads/althar/dev-188-pass-the-persons-skills-through-and-show-what-agents-used",
        "fatal: gitfile does not point to a valid repository: \
         ~/worktrees/orchy/show-git-s-error-on-failures-repair-broken-workt/orchy/.git",
    ] {
        assert_eq!(redacted(text), text);
    }
}

#[test]
fn leaves_no_secret_in_the_summary_the_message_the_logs_fields_or_the_debug_print() {
    let (token, basic) = secrets();
    let header = format!("http.extraHeader=AUTHORIZATION: basic {basic}");
    let url = format!("https://bot:{token}@github.com/acme/orchy.git");
    let failure = GitFailure {
        args: ["-c", &header, "fetch", &url].map(str::to_owned).to_vec(),
        cwd: "/w".into(),
        stderr: format!(
            "> GET /acme/orchy.git/info/refs HTTP/1.1\n> Authorization: Basic {basic}\nfatal: unable to access '{url}/': The \
             requested URL returned error: 403"
        ),
        ..GitFailure::default()
    };
    let error = GitFailed::from(failure.clone());
    let fields = git_fields(&failure).into_iter().map(|(_, value)| value);
    let said = [
        git_summary(&failure, None),
        error.to_string(),
        format!("{error:?}"),
    ];
    for out in said.into_iter().chain(fields) {
        assert!(!out.contains(&token) && !out.contains(&basic), "{out}");
    }
    assert_eq!(
        error.to_string(),
        "git fetch: unable to access 'https://[redacted]@github.com/acme/orchy.git/': The requested URL returned error: 403"
    );
}

#[test]
fn the_logs_fields_keep_its_arguments_where_it_ran_and_all_git_said() {
    let failure = GitFailure {
        code: Some(128),
        cwd: "/w/orchy".into(),
        ..failed(
            &["rev-parse", "HEAD"],
            "fatal: not a git repository: /w/.git",
        )
    };
    let field = |name, value: &str| (name, value.to_owned());
    assert_eq!(
        git_fields(&failure),
        [
            field("git_args", "rev-parse HEAD"),
            field("git_cwd", "/w/orchy"),
            field("git_stderr", "fatal: not a git repository: /w/.git"),
            field("git_code", "128"),
        ]
    );
    // A secret in where it ran is hidden, as in its arguments and what git said.
    let token = "glpat-made-up-for-a-test";
    let failure = GitFailure {
        cwd: format!("/w/{token}/orchy").into(),
        ..failed(&["status"], "")
    };
    assert_eq!(
        git_fields(&failure)[1],
        field("git_cwd", "/w/[redacted]/orchy")
    );
}
