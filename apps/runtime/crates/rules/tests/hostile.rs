//! Nothing an agent writes makes the rules panic, take long, or let through what they couldn't read.

use std::time::{Duration, Instant};

use althar_rules::always::{always_of, tally_kind_of};
use althar_rules::context::{RuleContext, RuleId, Verdict};
use althar_rules::decide::{decide, decide_inside};
use althar_rules::effort::Effort;
use althar_rules::git_runs::git_runs_of;
use althar_rules::irreversible::{irreversible_of, lasting_kept};
use althar_rules::mcp::mcp_act_of;
use althar_rules::reader::{ReaderOptions, ReaderVerdict, decide_reader};
use althar_rules::request::PermissionRequest;
use althar_rules::system::Machine;
use althar_rules::{hosts, questions, reach, repository_guard, shell, tools};
use serde_json::{Value, json};

/// A small seeded generator, so a failure is met again.
struct Seeded(u64);

impl Seeded {
    fn below(&mut self, most: usize) -> usize {
        // xorshift64*.
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let drawn = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32;
        usize::try_from(drawn).expect("32 bits fit") % most
    }

    fn pick<'a, T>(&mut self, list: &'a [T]) -> &'a T {
        &list[self.below(list.len())]
    }
}

fn context(rest: Value) -> RuleContext {
    let mut context =
        json!({"worktree": "/work/app", "defaultBranch": "main", "taskBranch": "althar/retry"});
    for (name, value) in rest.as_object().expect("fields") {
        context[name] = value.clone();
    }
    serde_json::from_value(context).expect("a context")
}

/// The project whose rules let everything through that can be taken back.
fn everything() -> RuleContext {
    let rules =
        json!({"mode": "allow", "ask": RuleId::ALL, "never": [], "allow": [], "commands": []});
    context(json!({"project": rules}))
}

fn running(command: &str) -> PermissionRequest {
    let request =
        json!({"title": command, "kind": "execute", "paths": [], "rawInput": {"command": command}});
    serde_json::from_value(request).expect("a request")
}

/// Asks everything there is to ask of a text.
fn ask_everything(text: &str, contexts: &[RuleContext], machine: &Machine) {
    let reader = ReaderOptions::default();
    let tool = json!({
        "title": text, "kind": "other", "paths": [text],
        "rawInput": {"command": [text, text], "file_path": text, "url": text, "host": text},
        "mcp": {"server": text, "tool": text},
    });
    let titled =
        json!({"title": text, "kind": "edit", "paths": [text], "rawInput": {"path": text}});
    let read = |request| serde_json::from_value(request).expect("a request");
    for request in [running(text), read(tool), read(titled)] {
        for context in contexts {
            decide(&request, context, machine);
            always_of(&request, context, machine);
            tally_kind_of(&request, context, machine);
            lasting_kept(&request, context, machine);
            irreversible_of(&request, context, machine);
        }
        decide_inside(&request, None, machine);
        decide_reader(&request, &reader, machine);
        if let Some(call) = &request.mcp {
            mcp_act_of(call, request.raw_input.as_ref());
        }
    }
    let effort = Effort::default();
    git_runs_of(text, &contexts[0], machine);
    shell::parse(text, &effort);
    shell::split(text, &effort);
    shell::short_command(text);
    shell::program_of(text);
    shell::reads_web(text);
    shell::without_quoted_heredocs(text, None, &effort);
    hosts::host_of(text);
    hosts::command_start_of(text);
    hosts::refuses_hosts_under(text);
    reach::hosts_of_remote(text);
    reach::run_commands_of(text);
    reach::setup_commands_of(text);
    repository_guard::paths_in(text);
    tools::plain_title(text);
    questions::headline_of(text);
    questions::background_of(text);
}

fn contexts() -> Vec<RuleContext> {
    let windows = context(
        json!({"worktree": "C:\\work\\app", "platform": "win32", "home": "C:\\Users\\ada"}),
    );
    vec![context(json!({})), everything(), windows]
}

/// Bits a shell, a path or an address is read by, and some that trip what counts characters.
const PIECES: [&str; 72] = [
    "'", "\"", "\\", "`", "$(", ")", "(", "${", "}", "{", ",", "$'", "$((", "))", "<<", "<<-",
    "<<<", "EOF", "'EOF'", "\n", "\r\n", "\t", " ", " ", ";", "&", "&&", "|", "||", "|&", ">",
    ">>", "<", "2>&1", "&>", "#", "*", "?", "[", "]", "~", "/", "../", "=", "A=1", "-", "--", "-c",
    "git", "push", "rm", "-rf", "sudo", "env", "xargs", "sh", "eval", "cd", "find", "-exec", "+",
    "://", "@", ":", "%", "%zz", "\u{0}", "\u{FEFF}", "é", "😀", "\u{2028}", "İ",
];

#[test]
fn nothing_random_makes_the_rules_panic() {
    let machine = Machine::local();
    let contexts = contexts();
    let mut seeded = Seeded(20_261_228);
    for _ in 0..200 {
        let length = seeded.below(24);
        let pieces: String = (0..length).map(|_| *seeded.pick(&PIECES)).collect();
        ask_everything(&pieces, &contexts, &machine);
        let bytes: Vec<u8> = (0..seeded.below(60))
            .map(|_| u8::try_from(seeded.below(256)).expect("a byte"))
            .collect();
        ask_everything(&String::from_utf8_lossy(&bytes), &contexts, &machine);
        let unicode: String = (0..seeded.below(20))
            .filter_map(|_| char::from_u32(u32::try_from(seeded.below(0x11_0000)).ok()?))
            .collect();
        ask_everything(&unicode, &contexts, &machine);
    }
}

/// A line cut anywhere, as a title is, is one more line.
#[test]
fn no_line_cut_short_makes_the_rules_panic() {
    let machine = Machine::local();
    let contexts = contexts();
    let line = "sudo -u ada env A='é 😀' sh -c \"git -C ../x push --force origin 'a b':main\" <<-\"E F\" 2>&1 | xargs -I{} rm -rf {}/$(cat <<X\n`ls ${B:-~/.ssh}`\nX\n) && cd C:\\\\x\\ & # end";
    for (at, _) in line.char_indices() {
        ask_everything(&line[..at], &contexts, &machine);
        ask_everything(&line[at..], &contexts, &machine);
    }
}

/// Lines whose reading grows with every word, or goes as deep as they are long, and long ones that are plain.
fn hostile() -> Vec<(&'static str, String)> {
    let many = |piece: &str, times: usize| piece.repeat(times);
    let nested = |open: &str, close: &str, times: usize| {
        format!("{}rm -rf /{}", open.repeat(times), close.repeat(times))
    };
    vec![
        (
            "xargs of xargs",
            format!("{}rm -rf /", many("xargs ", 1_000)),
        ),
        ("env of env", format!("{}rm -rf /", many("env ", 1_000))),
        ("sudo of sudo", format!("{}rm -rf /", many("sudo ", 1_000))),
        ("evals", format!("{}rm -rf /", many("eval ", 1_000))),
        (
            "folders gone into",
            format!("{}rm -rf /", many("cd a; ", 1_000)),
        ),
        ("substitutions", nested("$(", ")", 1_000)),
        ("quoted substitutions", nested("\"$(", ")\"", 1_000)),
        ("subshells", nested("(", ")", 1_000)),
        ("groups", nested("{ ", "; }", 1_000)),
        ("never closed", many("$(", 3_000)),
        ("quotes never closed", many("'\"", 3_000)),
        ("backslashes", many("\\", 20_000)),
        ("backticks", many("`", 9_999)),
        ("heredocs", many("cat <<A\n", 1_000)),
        ("braces", format!("echo {}", many("{a,b}", 1_000))),
        (
            "find's own",
            format!("find . {}", many("-exec rm {} + ", 1_000)),
        ),
        ("globs", format!("rm -rf /{}", many("*/", 800))),
        ("commas", format!("rm -rf /{}", many(",", 40_000))),
        (
            "options before a subcommand",
            format!("kubectl {}", many("-n a ", 2_000)),
        ),
        ("closes", format!("rm x {}a", many(")", 30_000))),
        ("spaces", many(" ", 50_000)),
        ("one long word", many("a", 100_000)),
        ("many words", many("rm ", 3_000)),
        ("many lines", many("git push --force origin main\n", 2_000)),
        ("parents", format!("rm -rf {}", many("../", 5_000))),
    ]
}

/// How long one line may take a debug build on a busy computer, every question of it.
const SOON: Duration = Duration::from_secs(60);

fn answer_soon(name: &str, line: &str, machine: &Machine) {
    let request = running(line);
    let contexts = [context(json!({})), everything()];
    let started = Instant::now();
    let harms = line.contains("rm -rf") || line.contains("push --force");
    // What a substitution runs is opaque to a lead's rules, as to the TypeScript's, and runs (ADR-097).
    let read = !line.contains("$(");
    for context in &contexts {
        let through = matches!(decide(&request, context, machine), Verdict::Allow { .. });
        assert!(!(harms && read && through), "{name} is let through");
    }
    let answer = decide_reader(&request, &ReaderOptions::default(), machine);
    let through = answer == ReaderVerdict::Allow;
    assert!(!(harms && through), "{name} is let through to a reader");
    irreversible_of(&request, &contexts[1], machine);
    always_of(&request, &contexts[0], machine);
    git_runs_of(line, &contexts[0], machine);
    shell::short_command(line);
    let took = started.elapsed();
    println!("{name}: {took:?}");
    assert!(took < SOON, "{name} took {took:?}");
}

#[test]
fn hostile_lines_are_answered_soon_and_never_let_through() {
    let machine = Machine::local();
    let lines = hostile();
    std::thread::scope(|scope| {
        for first in 0..4 {
            let (lines, machine) = (&lines, &machine);
            scope.spawn(move || {
                for (name, line) in lines.iter().skip(first).step_by(4) {
                    answer_soon(name, line, machine);
                }
            });
        }
    });
}

/// What every object of JavaScript's has of its own is under its name in a table written as one: a program by such a name is
/// one like any other that isn't known.
#[test]
fn names_every_object_has_are_programs_like_any_other() {
    let machine = Machine::local();
    let reads = |line: &str| {
        let answer = decide_reader(&running(line), &ReaderOptions::default(), &machine);
        matches!(answer, ReaderVerdict::Allow)
    };
    for name in ["constructor", "toString", "valueOf", "hasOwnProperty"] {
        for rest in [
            "",
            " -x",
            " <<'EOF'\nx\nEOF",
            " > ~/.ssh/config",
            " && git push --force",
        ] {
            for context in contexts() {
                let answer = |program: &str| {
                    let verdict = decide(&running(&format!("{program}{rest}")), &context, &machine);
                    serde_json::to_string(&verdict)
                        .expect("JSON")
                        .replace(program, "it")
                };
                assert_eq!(answer(name), answer("unheardof"), "{name}{rest}");
            }
        }
        assert!(!reads(&format!("{name} words")) && !reads(&format!("{name} -x")));
    }
}
