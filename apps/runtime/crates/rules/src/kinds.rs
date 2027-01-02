//! What a request does that the rules keep for the person, whatever the project says of it: every kind it is, and why.

use std::collections::HashSet;

use crate::code_host::host_kept;
use crate::commands::{deploys, destroys, installs_globally, overwrites, removes};
use crate::context::{Kept, RuleContext, RuleId, any_lasting};
use crate::git::{GitCall, discards, git_call, git_kinds, push_kinds, reads_elsewhere};
use crate::js::{self, pattern::patterns};
use crate::json::Json;
use crate::mcp::{McpKind, mcp_act_of};
use crate::paths::Paths;
use crate::places::{
    Folder, Following, Places, changes_checkout, env_file, env_kept, paths_in_word, walk_folders,
    within,
};
use crate::request::{McpCall, PermissionRequest, ToolKind};
use crate::shell::{
    Words, commands_in, line_readings, name_of, readings, redirects, takes_script, unwrap,
    without_quoted_heredocs, writes, xargs_runs,
};
use crate::system::Asked;

patterns! {
    /// The words that run a command as root: `sudo`, `doas` and `pkexec` before it, `su` with a command.
    AS_ROOT = new(r"(?:^|[\s;&|()`$])(?:sudo|doas|pkexec)(\s|$)|(?:^|[\s;&|()`$])su\s+(?:\S+\s+)*-c\b");
    MAY_LEAVE = new(r"\bpush\b|\bdeploy\b|\bpublish\b|\bmerge\b");
    PUSHES = new(r"\bpush\b");
}

/// What the person reads of a command run as root on a worker, why it asks: as ask cards say it.
pub const AS_ROOT_REASON: &str = "Running a command as root on a worker changes it for every task and user there, so it asks you first.";

/// One command of a line, and what of it the rules keep for the person: every kind, and those of where its output goes.
pub(crate) struct CommandKinds {
    pub words: Words,
    pub kinds: Vec<Kept>,
    /// Writes outside the worktree its redirects make, which no rule for the command itself covers.
    pub redirected: Vec<Kept>,
}

/// A line's commands, as the shell would run them, with every kind each one is.
#[derive(Default)]
pub(crate) struct LineKinds {
    pub opaque: bool,
    pub commands: Vec<CommandKinds>,
}

/// Where a line's commands run, and what they are read against.
pub(crate) struct Line<'a> {
    context: &'a RuleContext,
    places: Places<'a>,
}

/// How to follow a line's `cd`s from the task's worktree.
impl Following for Line<'_> {
    fn resolve(&self, from: Option<&str>, path: &str) -> Option<String> {
        Some(
            self.places
                .locate(from.unwrap_or(&self.context.worktree), path),
        )
    }
    fn paths(&self) -> &Paths {
        &self.places.system.paths
    }
    fn is_folder(&self, path: &str) -> bool {
        self.places.is_folder(path)
    }
    fn unknown(&self) -> String {
        self.places.root().to_owned()
    }
    fn unsettled(&self, word: &str) -> bool {
        self.places.unsettled(word)
    }
}

/// Adds what isn't there yet.
fn add(kinds: &mut Vec<Kept>, found: impl IntoIterator<Item = Kept>) {
    let new: Vec<Kept> = found
        .into_iter()
        .filter(|one| !kinds.contains(one))
        .collect();
    kinds.extend(new);
}

/// A write outside the task's worktree.
fn writes_outside(path: &str) -> Kept {
    Kept::new(
        format!("Writing outside the task's worktree always asks: {path}"),
        RuleId::Outside,
    )
}

/// Deleting or moving away what's outside the task's worktree, and there.
fn removes_outside(path: &str) -> Kept {
    Kept::new(
        format!(
            "Deleting or moving away what's outside the task's worktree always asks: it could be someone's only copy: {path}"
        ),
        RuleId::Outside,
    )
    .lasting()
}

/// A command's program by name, and what `xargs` runs: `xargs rm`.
fn program_named(words: &[String]) -> String {
    let inner = unwrap(words);
    let runs = xargs_runs(&inner);
    let xargs = runs.as_deref().and_then(<[String]>::first);
    std::iter::once(js::word(&inner, 0))
        .chain(xargs.map(String::as_str))
        .map(name_of)
        .collect::<Vec<_>>()
        .join(" ")
}

impl<'a> Line<'a> {
    pub fn of(context: &'a RuleContext, asked: &'a Asked<'a>) -> Self {
        Self {
            context,
            places: Places::of(context, asked),
        }
    }

    pub fn places(&self) -> &Places<'a> {
        &self.places
    }

    /// Where a line starts, and whether that is known: the folder the agent's shell is in, where its own record says and it
    /// is the task's or a temp folder, else the worktree's top, which is only a guess (`Folder`'s `guessed`).
    pub fn shell(&self) -> (String, bool) {
        let shell = self
            .context
            .shell
            .as_ref()
            .map(|shell| self.places.real(shell))
            .filter(|shell| !self.places.outside(shell));
        match shell {
            Some(shell) => (shell, true),
            None => (self.context.worktree.clone(), false),
        }
    }

    /// Each command of a line, as the shell would run them, with every kind each one is.
    pub fn each_command(&self, text: &str) -> LineKinds {
        let effort = &self.places.asked.effort;
        let (start, known) = self.shell();
        let mut each = LineKinds::default();
        for line in line_readings(text, &self.places.system, effort) {
            each.opaque |= line.opaque;
            walk_folders(
                &line,
                Some(&start),
                known,
                self,
                effort,
                |written, folders| {
                    each.commands
                        .push(self.command_in_folders(written, folders, &start));
                },
            );
        }
        each
    }

    /// Every kind one command is, from each folder it could run in.
    fn command_in_folders(
        &self,
        written: &[String],
        folders: &[Folder],
        start: &str,
    ) -> CommandKinds {
        let mut kinds = Vec::new();
        let mut redirected = Vec::new();
        let mut blind = false;
        for folder in folders {
            let at = folder.at.as_deref().unwrap_or(start);
            for words in readings(written) {
                let found = self.kinds_of(&words, at, folder.guessed);
                if folder.blind {
                    blind |= any_lasting(&found.kinds);
                    // Blind only where it is the folder that makes it so: `rm -rf ~/Documents` is that from anywhere.
                    let anywhere = self.kinds_of(&words, start, false).kinds;
                    add(
                        &mut kinds,
                        found.kinds.into_iter().map(|one| Kept {
                            blind: !anywhere.contains(&one),
                            ..one
                        }),
                    );
                } else {
                    add(&mut kinds, found.kinds);
                }
                add(&mut redirected, found.redirected);
            }
        }
        if blind {
            kinds.insert(
                0,
                Kept::unclear(
                    "Althar can't tell which folder `cd` goes to until it runs, so it asks.",
                )
                .lasting(),
            );
        }
        CommandKinds {
            words: written.to_vec(),
            kinds,
            redirected,
        }
    }

    /// Every kind one command is, read one way, from the folder it runs in. `guessed` says whether `cwd` is where the rules
    /// guess the shell is.
    fn kinds_of(&self, words: &[String], cwd: &str, guessed: bool) -> CommandKinds {
        // Where its output goes, whatever the command: `git status > ~/.zshrc`, `cd . > ~/.zshrc`, from where it runs.
        let redirected: Vec<Kept> = redirects(words)
            .iter()
            .find(|path| self.places.leads_outside(cwd, path))
            .map(|path| writes_outside(path))
            .into_iter()
            .collect();
        let mut kinds = redirected.clone();
        let effort = &self.places.asked.effort;
        let runs = commands_in(words, effort);
        kinds.extend(runs.iter().filter_map(|each| host_kept(each, effort)));
        if runs.iter().any(|each| destroys(each, effort)) {
            kinds.push(
                Kept::new("Tearing down, deleting or publishing always asks: once it is gone or published, it can’t be taken back.", RuleId::Deploy)
                    .lasting(),
            );
        } else if runs.iter().any(|each| deploys(each, effort)) {
            kinds.push(Kept::new(
                "Deploying or publishing always asks.",
                RuleId::Deploy,
            ));
        }
        if js::word(words, 0) != "cd" {
            match git_call(words, cwd, &self.places.system.paths) {
                Some(git) => self.git_call_kinds(&git, cwd, &mut kinds),
                None => self.write_kinds(words, &runs, cwd, guessed, &mut kinds),
            }
        }
        // What it could be once it runs, where that is firmer than what it is as written.
        if !any_lasting(&kinds) && self.hides_lasting(words, cwd) {
            kinds.push(
                Kept::unclear(format!(
                    "Althar can't tell what `{}` acts on until it runs, so it asks.",
                    program_named(words)
                ))
                .lasting(),
            );
        }
        CommandKinds {
            words: words.to_vec(),
            kinds,
            redirected,
        }
    }

    /// Whether a command could do what can't be undone where its words are worked out only when it runs.
    fn hides_lasting(&self, words: &[String], cwd: &str) -> bool {
        let unseen = self.unseen_readings(words);
        if unseen.is_empty() {
            return false;
        }
        // Too deep to read is taken for the worst it could be.
        let Some(_deeper) = self.places.asked.effort.deeper() else {
            return true;
        };
        unseen
            .iter()
            .any(|each| any_lasting(&self.kinds_of(each, cwd, false).kinds))
    }

    /// A command as it could run where its words are worked out only then: what `xargs` adds from its input, and each such
    /// word, standing for the root of the disk or the default branch, the worst each could be. None where the rules can
    /// read all of it.
    fn unseen_readings(&self, words: &[String]) -> Vec<Words> {
        let xargs = xargs_runs(&unwrap(words)).is_some();
        if !xargs && !words.iter().any(|word| self.places.unsettled(word)) {
            return Vec::new();
        }
        [self.places.root(), &self.context.default_branch]
            .into_iter()
            .map(|worst| {
                let read: Words = words
                    .iter()
                    .map(|word| {
                        if self.places.unsettled(word) {
                            worst.to_owned()
                        } else {
                            word.clone()
                        }
                    })
                    .collect();
                if !xargs {
                    return read;
                }
                let mut runs = xargs_runs(&unwrap(&read)).unwrap_or_default();
                runs.push(worst.to_owned());
                runs
            })
            .collect()
    }

    /// Every kind a git command is.
    fn git_call_kinds(&self, git: &GitCall, cwd: &str, kinds: &mut Vec<Kept>) {
        let (context, places) = (self.context, &self.places);
        let paths = &places.system.paths;
        let discards_in = |how: &str, at: &str| {
            Kept::new(
                format!("`git {}` in {how}: {at}", git.subcommand),
                RuleId::Outside,
            )
            .lasting()
        };
        let repository: Vec<String> = std::iter::once(&git.cwd)
            .chain(&git.elsewhere)
            .map(|path| places.locate(cwd, path))
            .collect();
        if let Some(elsewhere) = repository.iter().find(|path| places.outside(path)) {
            // A read of another repository changes nothing; a write there is a visible outside write the coordinator refuses.
            if !context.read_only || !reads_elsewhere(git) {
                kinds.push(Kept::new(
                    format!("Git in another folder always asks: {elsewhere}"),
                    RuleId::Outside,
                ));
            }
            // The person's own checkout, say: what they haven't committed there is nowhere else.
            let is_path = |name: &str| {
                repository
                    .iter()
                    .any(|folder| places.exists(&paths.resolve(&[folder, name])))
            };
            // In a folder that is there but in no checkout, git has no work to throw away: it fails. Not the root of the disk,
            // which stands for a folder the rules can't tell.
            let no_checkout = elsewhere != places.root()
                && places.is_folder(elsewhere)
                && places.checkout_of(elsewhere).is_none();
            if !no_checkout && discards(git, &is_path) {
                kinds.push(discards_in(
                    "another checkout always asks: it could throw away work there",
                    elsewhere,
                ));
            }
        } else if let Some(shared) = repository.iter().find(|path| {
            // A Local task's folder is the person's own checkout (ADR-091): what isn't committed there may be theirs, so
            // throwing it away asks there too.
            places.shared.iter().any(|root| within(paths, root, path))
        }) {
            let is_path = |name: &str| places.exists(&paths.resolve(&[shared, name]));
            if discards(git, &is_path) {
                kinds.push(discards_in(
                    "your checkout always asks: it could throw away your own uncommitted work",
                    shared,
                ));
            }
        }
        if git.subcommand == "push" {
            kinds.extend(push_kinds(&git.args, context));
        } else {
            kinds.extend(git_kinds(git, context, places.asked));
        }
        if git.subcommand != "worktree" && git.subcommand != "clone" {
            return;
        }
        let actions = ["add", "remove", "prune", "move", "lock", "unlock"];
        let touched: Words = std::iter::once("touch")
            .chain(git.args.iter().map(String::as_str))
            .filter(|arg| !actions.contains(arg))
            .map(str::to_owned)
            .collect();
        let touched = writes(&touched);
        let Some(target) = touched.iter().find(|path| places.leads_outside(cwd, path)) else {
            return;
        };
        let removes = git.subcommand == "worktree" && git.args.iter().any(|arg| arg == "remove");
        kinds.push(if removes {
            Kept::new(
                format!(
                    "Removing a worktree that isn't the task's always asks: what isn't committed there is nowhere else: {target}"
                ),
                RuleId::Outside,
            )
            .lasting()
        } else {
            writes_outside(target)
        });
    }

    /// What any other command changes outside the task's worktree.
    fn write_kinds(
        &self,
        words: &[String],
        runs: &[Words],
        cwd: &str,
        guessed: bool,
        kinds: &mut Vec<Kept>,
    ) {
        let places = &self.places;
        let outside = |path: &String| places.leads_outside(cwd, path);
        if runs
            .iter()
            .any(|each| installs_globally(each, &places.asked.effort))
        {
            kinds.push(Kept::new(
                "Installing on this computer, outside the task, always asks.",
                RuleId::Outside,
            ));
        }
        // What it deletes or moves away outside the worktree could be anyone's work: the person's own checkout, their documents.
        let removed: Words = runs
            .iter()
            .flat_map(|each| removes(each))
            .filter(outside)
            .collect();
        // What isn't there when it asks loses no one anything: the line made it itself, or it runs from a folder the shell never reaches.
        let gone = removed
            .iter()
            .find(|path| !places.missing(path, &places.locate(cwd, path), guessed));
        if let Some(gone) = gone {
            kinds.push(removes_outside(gone));
        } else if let Some(absent) = removed.first() {
            kinds.push(Kept::new(
                format!("Deleting or moving away what's outside the task's worktree always asks: {absent}"),
                RuleId::Outside,
            ));
        } else if let Some(replaced) = self.replaced(runs, cwd) {
            kinds.push(changes_checkout(&replaced));
        } else {
            let output: HashSet<String> = redirects(words).into_iter().collect();
            let target = writes(words)
                .into_iter()
                .filter(|path| !output.contains(path))
                .find(outside);
            kinds.extend(target.map(|path| writes_outside(&path)));
        }
        // A project's secrets, in a `.env` file the task doesn't own: the person's checkout's, say.
        let env = js::rest(words, 1)
            .iter()
            .flat_map(|word| paths_in_word(word))
            .find(|path| env_file(path) && places.leads_outside(cwd, path));
        kinds.extend(env.map(env_kept));
    }

    /// What commands replace in another checkout.
    fn replaced(&self, runs: &[Words], cwd: &str) -> Option<String> {
        runs.iter()
            .flat_map(|each| overwrites(each, &self.places, cwd))
            .find(|path| self.in_checkout(cwd, path))
    }

    /// Whether a path is outside the task's own places, in another checkout.
    fn in_checkout(&self, cwd: &str, path: &str) -> bool {
        let at = self.places.locate(cwd, path);
        self.places.outside(&at) && self.places.checkout_of(&at).is_some()
    }

    /// What a command line does that the rules keep for the person: every kind, in every command of it.
    pub fn command_kinds(&self, text: &str) -> Vec<Kept> {
        let line = self.each_command(text);
        // What a quoted heredoc holds is text: words in it say nothing of what the command does.
        let read = without_quoted_heredocs(text, None, &self.places.asked.effort);
        let mut kinds = Vec::new();
        // On a worker, as root changes the machine outside the task's worktree for good: the person says first (ADR-103).
        if self.context.worker.is_some() && AS_ROOT.test(&read) {
            kinds.push(Kept::new(AS_ROOT_REASON, RuleId::Outside).lasting());
        }
        if line.opaque && MAY_LEAVE.test(&read) {
            kinds.push(
                Kept::unclear(
                    "Althar can't tell what this command does until it runs, so it asks.",
                )
                .lasting_if(PUSHES.test(&read)),
            );
        }
        kinds.extend(line.commands.into_iter().flat_map(|command| command.kinds));
        kinds
    }

    /// What the rules keep for the person in a request, whatever the project says of it: every kind it is, and why.
    pub fn kept_of(&self, request: &PermissionRequest) -> Vec<Kept> {
        // A call to one of the person's MCP servers is read by its tool and arguments, not as a command (ADR-097).
        if let Some(call) = &request.mcp {
            return mcp_kept(call, request.raw_input.as_ref())
                .into_iter()
                .collect();
        }
        if request.runs() {
            // A network request names a host: none of the command kinds (a deploy, a push) are what it does.
            if request.network_host().is_some() {
                return Vec::new();
            }
            return self.command_kinds(&request.command());
        }
        let cwd = self.context.worktree.as_str();
        let paths = request.every_path();
        // A `.env` file the task doesn't own, read or changed: the person's checkout's, say.
        let env = paths
            .iter()
            .find(|path| env_file(path) && self.places.leads_outside(cwd, path));
        let mut kinds: Vec<Kept> = env.map(|path| env_kept(path)).into_iter().collect();
        if !request.kind.changes() {
            return kinds;
        }
        let edits = request.kind == ToolKind::Edit;
        if paths.is_empty() {
            return vec![Kept::unclear(if edits {
                "Althar can't tell where this edit writes, so it asks."
            } else {
                "Althar can't tell where this change goes, so it asks."
            })];
        }
        let mut escaping = paths
            .iter()
            .filter(|path| self.places.leads_outside(cwd, path));
        let Some(first) = escaping.clone().next() else {
            return kinds;
        };
        // Deleting or moving away what's outside could be anyone's work; an edit there only writes.
        kinds.push(if !edits {
            removes_outside(first)
        } else {
            // Any of them in another checkout, wherever it comes in the edit: a new file first doesn't hide it.
            match escaping.find(|path| self.in_checkout(cwd, path)) {
                Some(replaced) => changes_checkout(replaced),
                None => writes_outside(first),
            }
        });
        kinds
    }

    /// What can't be undone in a request with everything allowed (ADR-067's amendment): only what the rules read as that.
    /// Not what they can't tell (`Kept`'s `unclear`, or what is only the worst a folder it can't tell could be, `blind`),
    /// nor the words of a script in a language other than the shell's (`python3 - <<'EOF'`).
    pub fn lasting_of(&self, request: &PermissionRequest) -> Option<Kept> {
        let kinds = if request.mcp.is_some() || !request.runs() {
            self.kept_of(request)
        } else if request.network_host().is_some() {
            // A host is no command, so none of what a command could do that can't be undone.
            return None;
        } else {
            let effort = &self.places.asked.effort;
            let read = without_quoted_heredocs(&request.command(), Some(takes_script), effort);
            self.command_kinds(&read)
        };
        kinds
            .into_iter()
            .find(|each| each.plainly_lasting().is_some())
    }
}

/// What of an MCP call the rules keep for the person: one of the kinds that can't be undone, by what its tool does.
fn mcp_kept(call: &McpCall, input: Option<&Json>) -> Option<Kept> {
    let act = mcp_act_of(call, input);
    let rule = match act.kind? {
        McpKind::Publish => RuleId::Deploy,
        McpKind::Speak => RuleId::Speak,
        _ if call.tool.contains("force") => RuleId::ForcePush,
        _ => RuleId::DeleteBranch,
    };
    Some(
        Kept::new(
            format!(
                "{} through {} always asks: it can't be undone.",
                act.verb, call.server
            ),
            rule,
        )
        .lasting(),
    )
}
