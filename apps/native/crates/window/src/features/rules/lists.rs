//! A project's rules as lists (the renderer's `ruleLists.ts`): each kind of request on the one list of where it sits,
//! Never before Ask me before Go ahead, and the rest on none; commands with a rule of their own; and what the sandbox
//! lets through, kept as the person's edits. Each change here is worked out from the rules it is given, so the page can
//! work it out again from the rules as they are when it is saved.

use althar_contract::{
    AllowedByPatternMatch, CommandRule, CommandRuleDecision, ProjectRulesView, RuleKind,
    SandboxEdits,
};
use althar_words::words;

/// Where a kind of request sits; the rest on no list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Never,
    Ask,
    Allow,
    Rest,
}

impl Place {
    pub fn as_str(self) -> &'static str {
        match self {
            Place::Never => "never",
            Place::Ask => "ask",
            Place::Allow => "allow",
            Place::Rest => "rest",
        }
    }

    pub fn from(value: &str) -> Place {
        [Place::Never, Place::Ask, Place::Allow]
            .into_iter()
            .find(|one| one.as_str() == value)
            .unwrap_or(Place::Rest)
    }
}

/// The kinds of request, in the order the page lists them.
pub const KINDS: [RuleKind; 7] = [
    RuleKind::DefaultBranch,
    RuleKind::ForcePush,
    RuleKind::ManyBranches,
    RuleKind::DeleteBranch,
    RuleKind::Deploy,
    RuleKind::Outside,
    RuleKind::Speak,
];

/// The kinds of what can't be undone, as What still asks lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskKind {
    History,
    Publish,
    Speak,
}

impl AskKind {
    pub const ALL: [AskKind; 3] = [AskKind::History, AskKind::Publish, AskKind::Speak];

    /// The rule kinds each stands for. Deleting outside the task is lost work too, but its kind is all writing outside
    /// the worktree, which goes ahead: it keeps asking, and isn't made Never with the rest.
    pub fn rules(self) -> &'static [RuleKind] {
        match self {
            AskKind::History => &[
                RuleKind::DefaultBranch,
                RuleKind::ForcePush,
                RuleKind::ManyBranches,
                RuleKind::DeleteBranch,
            ],
            AskKind::Publish => &[RuleKind::Deploy],
            AskKind::Speak => &[RuleKind::Speak],
        }
    }
}

/// The three lists, written whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lists {
    pub never: Vec<RuleKind>,
    pub always_ask: Vec<RuleKind>,
    pub always_allow: Vec<RuleKind>,
}

/// Whether a kind of what can't be undone is never allowed: once every rule kind of it is.
pub fn never_asks(rules: &ProjectRulesView, kind: AskKind) -> bool {
    kind.rules().iter().all(|each| rules.never.contains(each))
}

/// The rule lists with a kind of what can't be undone moved: to Never, off the others; back, on to what asks.
pub fn lists_with_ask(rules: &ProjectRulesView, kind: AskKind, never: bool) -> Lists {
    let moved = kind.rules();
    let off = |list: &[RuleKind]| -> Vec<RuleKind> {
        list.iter()
            .copied()
            .filter(|each| !moved.contains(each))
            .collect()
    };
    let mut lists = Lists {
        never: off(&rules.never),
        always_ask: off(&rules.always_ask),
        always_allow: off(&rules.always_allow),
    };
    if never {
        lists.never.extend(moved);
    } else {
        lists.always_ask.extend(moved);
    }
    lists
}

/// Where a kind sits: the first of the lists a request meets that has it, as the runtime reads them.
pub fn place_of(rules: &ProjectRulesView, kind: RuleKind) -> Place {
    if rules.never.contains(&kind) {
        Place::Never
    } else if rules.always_ask.contains(&kind) {
        Place::Ask
    } else if rules.always_allow.contains(&kind) {
        Place::Allow
    } else {
        Place::Rest
    }
}

/// Every kind on the one list of where it sits, with one moved.
pub fn lists_with(rules: &ProjectRulesView, moved: RuleKind, to: Place) -> Lists {
    let on = |place: Place| {
        KINDS
            .into_iter()
            .filter(|kind| {
                let at = if *kind == moved {
                    to
                } else {
                    place_of(rules, *kind)
                };
                at == place
            })
            .collect()
    };
    Lists {
        never: on(Place::Never),
        always_ask: on(Place::Ask),
        always_allow: on(Place::Allow),
    }
}

pub fn is_exact(rule: &CommandRule) -> bool {
    rule.r#match == Some(AllowedByPatternMatch::Exact)
}

/// A command rule's id on the page: its place, how it matches, and its words.
pub fn command_id(rule: &CommandRule) -> String {
    let matches = rule.r#match.unwrap_or(AllowedByPatternMatch::Prefix);
    format!("{}:{}:{}", rule.decision, matches, rule.pattern)
}

/// A command as a rule keeps it: by how it starts, its words with single spaces; for the whole line, as it is.
pub fn pattern_of(typed: &str, exact: bool) -> String {
    if exact {
        typed.trim().to_owned()
    } else {
        typed.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// What adding a command comes to.
#[derive(Clone, Debug, PartialEq)]
pub enum Added {
    Commands(Vec<CommandRule>),
    /// Why it can't be: going ahead never takes the place of what always asks or is never allowed, which come first.
    Problem(String),
    /// It is there already.
    There,
}

/// Adds a command to a list, once, in place of the same words in another; or says why it can't be.
pub fn with_command(
    rules: &ProjectRulesView,
    decision: CommandRuleDecision,
    typed: &str,
    exact: bool,
) -> Added {
    let pattern = pattern_of(typed, exact);
    let same = |rule: &&CommandRule| rule.pattern == pattern && is_exact(rule) == exact;
    if rules
        .commands
        .iter()
        .filter(same)
        .any(|rule| rule.decision == decision)
    {
        return Added::There;
    }
    if decision == CommandRuleDecision::Allow
        && let Some(held) = rules.commands.iter().find(same)
    {
        return Added::Problem(
            words()
                .app
                .settings
                .rule_lists
                .on_other_list(&pattern, held.decision.as_str()),
        );
    }
    let mut commands: Vec<_> = rules
        .commands
        .iter()
        .filter(|rule| !same(rule))
        .cloned()
        .collect();
    commands.push(CommandRule {
        decision,
        r#match: exact.then_some(AllowedByPatternMatch::Exact),
        pattern,
        extra: Default::default(),
    });
    Added::Commands(commands)
}

/// The commands with one rule's decision changed where it stands, as the person picks it on its row: any other rule of
/// the same words goes, so the words have one rule.
pub fn with_decision(
    rules: &ProjectRulesView,
    id: &str,
    decision: CommandRuleDecision,
) -> Vec<CommandRule> {
    let Some(at) = rules
        .commands
        .iter()
        .position(|each| command_id(each) == id)
    else {
        return rules.commands.clone();
    };
    let rule = &rules.commands[at];
    rules
        .commands
        .iter()
        .enumerate()
        .filter(|(i, each)| {
            *i == at || each.pattern != rule.pattern || is_exact(each) != is_exact(rule)
        })
        .map(|(i, each)| CommandRule {
            decision: if i == at { decision } else { each.decision },
            ..each.clone()
        })
        .collect()
}

/// A sandbox list's edits with one value added or taken out: added, it is no longer taken out; taken out, it is no longer
/// added, and stays out of what Althar works out later.
pub fn sandbox_edited(edits: &SandboxEdits, value: &str, add: bool) -> SandboxEdits {
    let without = |list: &[String]| -> Vec<String> {
        list.iter().filter(|each| *each != value).cloned().collect()
    };
    let with = |list: &[String]| -> Vec<String> {
        let mut list = list.to_vec();
        if !list.iter().any(|each| each == value) {
            list.push(value.to_owned());
        }
        list
    };
    let (added, removed) = if add {
        (with(&edits.added), without(&edits.removed))
    } else {
        (without(&edits.added), with(&edits.removed))
    };
    SandboxEdits {
        added,
        removed,
        ..Default::default()
    }
}
