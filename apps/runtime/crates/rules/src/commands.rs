//! What a command does, as its program and its words say: deploys or tears down, installs for the whole computer, and
//! which places it replaces or removes.

use crate::effort::Effort;
use crate::git::has_flag;
use crate::js::{self, pattern::patterns};
use crate::places::Places;
use crate::programs::{subcommands_of, takes_value};
use crate::shell::{WRITES_LAST, Words, commands_in, copied, name_of, operands_of, parse, unwrap};

patterns! {
    /// What a dry-run flag may say and still only try: kubectl's `client` and `server`, a boolean's yes.
    DRY_RUN_VALUES = any_case(r"^(client|server|true|1|yes)$");
    DRY_RUN = new(r"^--?(no-)?dry-?run(?:=(.*))?$");
    NOT_DRY = any_case(r"^(none|false|0|no)$");
    /// `terraform apply -destroy`, or `-destroy=true`, and what sets it to false.
    DESTROY = new(r"^--?destroy(?:=(.*))?$");
    NO = any_case(r"^(0|f|false)$");
    DEPLOY_WORD = new(r"^(deploy|publish|release)([:._-]|$)");
    SCRIPT_FILE = new(r"\.(sh|py|js|ts|rb)$");
    /// A folder's contents: `src/.`, `src/*`.
    CONTENTS = new(r"(^|[/\\])\.$|[*?[][^/\\]*$");
    REMOVER = new(r"(^|\/)(rm|rmdir|unlink|shred)$");
    PACMAN_CHANGES = new(r"^-[SRU]");
    /// PowerShell's modules and packages, for every session of the person's.
    POWERSHELL_INSTALLS = any_case(r"^(install|uninstall|update)-(module|package|script|psresource)$");
    PIP = new(r"^pip(3(\.\d+)?)?$");
}

/// The subcommands with which a tool deploys or publishes: read in the subcommand's place, never in arguments or quoted
/// text, so `grep deploy` and `git commit -m "Fix the deploy script"` aren't deploys.
fn deploying(program: &str) -> &'static [&'static str] {
    match program {
        "wrangler" | "vercel" => &["deploy", "publish"],
        "netlify" | "flyctl" | "fly" | "firebase" | "serverless" | "sls" | "sam" => &["deploy"],
        "cdk" => &["deploy", "destroy"],
        "kubectl" => &["apply", "delete", "rollout", "replace", "patch"],
        "terraform" | "tofu" => &["apply", "destroy"],
        "pulumi" => &["up", "destroy"],
        "helm" => &["install", "upgrade", "uninstall", "rollback"],
        "npm" | "bun" | "pnpm" | "yarn" | "cargo" | "poetry" => &["publish"],
        "gem" => &["publish", "push"],
        "twine" => &["upload"],
        _ => &[],
    }
}

/// The subcommands with which a deploy tool does what can't be undone: tearing down what it deployed, deleting it, or
/// publishing a package, whose version a registry never takes again.
fn destroying(program: &str) -> &'static [&'static str] {
    match program {
        "cdk" | "terraform" | "tofu" | "pulumi" | "flyctl" | "fly" => &["destroy"],
        "kubectl" | "wrangler" => &["delete"],
        "helm" => &["uninstall", "delete", "del"],
        "vercel" => &["remove", "rm"],
        "netlify" => &["sites:delete"],
        "npm" | "bun" | "pnpm" | "yarn" | "cargo" | "poetry" => &["publish"],
        "gem" => &["publish", "push"],
        "twine" => &["upload"],
        _ => &[],
    }
}

/// The subcommands with which a package manager installs on this computer for everyone: outside any task's worktree.
fn installing(program: &str) -> &'static [&'static str] {
    match program {
        "brew" => &[
            "install",
            "reinstall",
            "uninstall",
            "remove",
            "rm",
            "upgrade",
            "link",
            "unlink",
            "tap",
            "untap",
            "autoremove",
            "cleanup",
            "services",
        ],
        "cargo" => &["install", "uninstall"],
        "go" => &["install"],
        "gem" => &["install", "uninstall", "update"],
        "pipx" => &[
            "install",
            "uninstall",
            "upgrade",
            "upgrade-all",
            "reinstall",
            "reinstall-all",
            "inject",
            "uninject",
        ],
        "apt" => &[
            "install",
            "reinstall",
            "remove",
            "purge",
            "upgrade",
            "full-upgrade",
            "dist-upgrade",
            "autoremove",
        ],
        "apt-get" => &[
            "install",
            "reinstall",
            "remove",
            "purge",
            "upgrade",
            "dist-upgrade",
            "autoremove",
        ],
        "dnf" | "yum" => &[
            "install",
            "reinstall",
            "remove",
            "erase",
            "upgrade",
            "update",
            "autoremove",
        ],
        "zypper" => &[
            "install",
            "in",
            "remove",
            "rm",
            "update",
            "up",
            "dist-upgrade",
            "dup",
        ],
        "apk" => &["add", "del", "upgrade"],
        "port" => &["install", "uninstall", "upgrade", "activate", "deactivate"],
        "snap" => &["install", "remove", "refresh"],
        "winget" => &[
            "install",
            "add",
            "uninstall",
            "remove",
            "rm",
            "upgrade",
            "update",
            "import",
        ],
        "choco" => &["install", "uninstall", "upgrade"],
        "scoop" => &["install", "uninstall", "update", "reset", "bucket"],
        _ => &[],
    }
}

/// What a JavaScript package manager does to installed packages: with `-g`, it does it for the whole computer.
const JS_INSTALLS: [&str; 14] = [
    "install",
    "i",
    "add",
    "uninstall",
    "un",
    "remove",
    "rm",
    "r",
    "update",
    "up",
    "upgrade",
    "link",
    "ln",
    "unlink",
];

/// Task runners whose targets name what they do: `make deploy`, `just publish-docs`.
const RUNNERS: [&str; 5] = ["make", "just", "task", "rake", "mage"];

/// Whether a command is given one of these flags.
fn given(words: &[String], flags: &[&str]) -> bool {
    js::rest(words, 1)
        .iter()
        .any(|word| flags.contains(&word.as_str()))
}

/// Whether a command asks for a dry run, and nothing in it takes that back: the bare flag, or one set to a value that only
/// tries (`--dry-run=client`, `--dry-run server`), not `none` or `false`, nor one that is another option's value.
fn is_dry_run(words: &[String]) -> bool {
    let program = name_of(js::word(words, 0));
    let mut before = "";
    let mut said = false;
    for (index, word) in words.iter().enumerate() {
        if let Some([_, undone, value]) = DRY_RUN.exec::<3>(word) {
            let tries = undone.is_none()
                && !takes_value(program, before)
                && match value {
                    Some(value) => DRY_RUN_VALUES.test(value),
                    None => !NOT_DRY.test(js::word(words, index + 1)),
                };
            if !tries {
                return false;
            }
            said = true;
        }
        before = word;
    }
    said
}

/// `terraform apply -destroy`, or `-destroy=true`: not one set to false.
fn applies_destroy(word: &str) -> bool {
    DESTROY
        .exec::<2>(word)
        .is_some_and(|[_, value]| !NO.test(value.unwrap_or_default()))
}

/// Whether a command tears down, deletes or publishes, as its program and subcommand say: not a dry run, which does neither.
pub(crate) fn destroys(words: &[String], effort: &Effort) -> bool {
    let program = name_of(js::word(words, 0));
    let destroying = destroying(program);
    if destroying.is_empty() || is_dry_run(words) {
        return false;
    }
    subcommands_of(words, effort).iter().any(|(sub, next)| {
        destroying.contains(sub)
            // `terraform apply -destroy`, `fly apps destroy`.
            || (["terraform", "tofu"].contains(&program)
                && *sub == "apply"
                && words.iter().any(|word| applies_destroy(word)))
            || (["fly", "flyctl"].contains(&program) && *sub == "apps" && *next == "destroy")
    })
}

/// Whether a line tears down, deletes or publishes what reaches past this computer, as the irreversible list says: never a
/// step Althar runs with nobody asked, as a setup's teardown runs. One that would take too much to read may.
pub fn tears_down(line: &str) -> bool {
    let effort = Effort::default();
    parse(line, &effort).commands.iter().any(|words| {
        commands_in(&unwrap(words), &effort)
            .iter()
            .any(|each| destroys(each, &effort))
    }) || effort.is_over()
}

/// Whether a command deploys or publishes, as its program and subcommand say.
pub(crate) fn deploys(words: &[String], effort: &Effort) -> bool {
    let first = js::word(words, 0);
    let program = name_of(first);
    // A script named for it: `./deploy.sh`, `scripts/release`.
    if (DEPLOY_WORD.test(program) && program != "release")
        || (program == "vercel" && given(words, &["--prod"]))
        || (RUNNERS.contains(&program)
            && js::rest(words, 1)
                .iter()
                .any(|word| !word.starts_with('-') && DEPLOY_WORD.test(word)))
    {
        return true;
    }
    let deploying = deploying(program);
    // A script given its own subcommand: `./ops.sh deploy prod`.
    let script = first.contains('/') || SCRIPT_FILE.test(program);
    subcommands_of(words, effort).iter().any(|(sub, next)| {
        deploying.contains(sub)
            || (program == "gh" && *sub == "release" && *next == "create")
            || (["npm", "pnpm", "yarn", "bun"].contains(&program)
                && *sub == "run"
                && DEPLOY_WORD.test(next))
            || (script && DEPLOY_WORD.test(sub))
    })
}

/// Whether a command installs or removes software for the whole computer, as its words say, outside any task.
pub(crate) fn installs_globally(words: &[String], effort: &Effort) -> bool {
    let program = name_of(js::word(words, 0));
    let runs = subcommands_of(words, effort);
    let runs_one = |subcommands: &[&str]| runs.iter().any(|(sub, _)| subcommands.contains(sub));
    if runs_one(installing(program)) {
        return true;
    }
    match program {
        "pacman" => js::rest(words, 1)
            .iter()
            .any(|word| PACMAN_CHANGES.test(word)),
        "npm" | "pnpm" | "bun" => {
            runs_one(&JS_INSTALLS) && given(words, &["-g", "--global", "--location=global"])
        }
        "yarn" => runs_one(&["global"]),
        "uv" => {
            runs.iter().any(|(sub, next)| {
                *sub == "tool" && ["install", "uninstall", "upgrade"].contains(next)
            }) || (runs_one(&["pip"]) && given(words, &["--system"]))
        }
        program if POWERSHELL_INSTALLS.test(program) => true,
        program if PIP.test(program) => {
            runs_one(&["install", "uninstall"])
                && given(words, &["--user", "--break-system-packages"])
        }
        _ => false,
    }
}

/// The places a command replaces what's there, as far as its words say: a `>` redirect, where a copy or move goes, `tee`,
/// `truncate`, `sed -i`, `dd of=`. Not `>>`, `touch`, `mkdir` or `chmod`, which keep it.
pub(crate) fn overwrites(words: &[String], places: &Places<'_>, cwd: &str) -> Words {
    let program = name_of(js::word(words, 0));
    let mut replaced: Words = words
        .iter()
        .zip(js::rest(words, 1))
        .filter(|(word, into)| [">", "&>", "2>"].contains(&word.as_str()) && !into.starts_with('&'))
        .map(|(_, into)| into.clone())
        .collect();
    replaced.extend(
        words
            .iter()
            .filter_map(|word| word.strip_prefix("of="))
            .map(str::to_owned),
    );
    match program {
        "truncate" => replaced.extend(operands_of(words)),
        "tee" if !has_flag(js::rest(words, 1), &["-a", "--append"]) => {
            replaced.extend(operands_of(words));
        }
        "sed"
            if words
                .iter()
                .any(|word| word.starts_with("-i") || word == "--in-place") =>
        {
            replaced.extend(operands_of(words).into_iter().skip(1));
        }
        program if WRITES_LAST.contains(&program) => {
            let copied = copied(words);
            let Some(target) = copied.target else {
                return replaced;
            };
            let into = places.locate(cwd, &target);
            if !places.is_folder(&into) {
                replaced.push(target);
                return replaced;
            }
            // Into a folder that's there, a copy or move lands on what has its source's name in it: `cp main.ts ~/code/app`,
            // `cp -r src ~/code/app`. A folder's contents (`src/.`, `src/*`, rsync's `src/`) land on the folder itself.
            let paths = &places.system.paths;
            replaced.extend(copied.sources.iter().map(|source| {
                if CONTENTS.test(source) || (program == "rsync" && source.ends_with(['/', '\\'])) {
                    into.clone()
                } else {
                    paths.join(&[&into, paths.basename(&places.locate(cwd, source))])
                }
            }));
        }
        _ => {}
    }
    replaced
}

/// The places a command deletes or moves away, as its words say: what `rm` and the like name, the sources of `mv`, the
/// folders `find -delete` starts from, and what `rsync --delete` or `--remove-source-files` removes.
pub(crate) fn removes(words: &[String]) -> Words {
    let has = |flag: &str| words.iter().any(|word| word == flag);
    match name_of(js::word(words, 0)) {
        "rm" | "rmdir" | "unlink" | "shred" | "rimraf" | "trash" => operands_of(words),
        "mv" => copied(words).sources,
        "rsync" => {
            let mut sources = operands_of(words);
            let last = sources.pop();
            if !has("--remove-source-files") {
                sources.clear();
            }
            let deletes = words.iter().any(|word| word.starts_with("--delete"));
            last.filter(|_| deletes)
                .into_iter()
                .chain(sources)
                .collect()
        }
        "find" => {
            let deletes = has("-delete")
                || words.iter().zip(js::rest(words, 1)).any(|(word, runs)| {
                    ["-exec", "-execdir", "-ok", "-okdir"].contains(&word.as_str())
                        && REMOVER.test(runs)
                });
            if !deletes {
                return Words::new();
            }
            // Its folders come before its first test or action, `-delete` or `-exec` among them.
            let roots: Words = js::rest(words, 1)
                .iter()
                .take_while(|word| !word.starts_with('-') && *word != "(" && *word != "!")
                .cloned()
                .collect();
            if roots.is_empty() {
                vec![".".to_owned()]
            } else {
                roots
            }
        }
        _ => Words::new(),
    }
}
