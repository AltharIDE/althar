//! A paragraph's Markdown, read in time in proportion to its length. What closes an opener is found without searching again
//! from each of many: brackets are paired in one pass, code spans close at the next run of backticks of their length, looked
//! up, and each stretch of text read remembers which emphasis has nothing to close it, since a later opener of that kind
//! would find nothing either.

use std::collections::HashMap;
use std::sync::OnceLock;

use althar_kit::js::is_space;

use super::DEEPEST;

/// How a stretch of text is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Style {
    Strong,
    Em,
    Strike,
}

/// A piece of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Inline {
    Text(String),
    Code(String),
    Break,
    Styled(Style, Vec<Inline>),
    Link { href: String, content: Vec<Inline> },
}

/// Reads a paragraph.
pub(super) fn parse_inline(text: &str) -> Vec<Inline> {
    let reader = Reader {
        text: text.chars().collect(),
        runs: OnceLock::new(),
        brackets: OnceLock::new(),
        parens: OnceLock::new(),
    };
    reader.read(0, reader.text.len(), false, 0)
}

struct Reader {
    text: Vec<char>,
    /// Where each run of backticks starts, by its length, in order.
    runs: OnceLock<HashMap<usize, Vec<usize>>>,
    brackets: OnceLock<HashMap<usize, usize>>,
    parens: OnceLock<HashMap<usize, usize>>,
}

/// Emphasis found: how it is set, what it holds, and where what follows starts.
struct Emphasis {
    style: Style,
    from: usize,
    to: usize,
    next: usize,
}

/// The emphasis a stretch of text was found to have nothing to close: each mark, once and twice.
#[derive(Default)]
struct Failed(Vec<(char, usize)>);

/// A letter or a number, of those JavaScript has in one unit: half of any other is neither.
fn is_letter(c: Option<char>) -> bool {
    c.is_some_and(|c| u32::from(c) < 0x10000 && super::wiki_line::is_word(c))
}

impl Reader {
    fn at(&self, at: usize) -> Option<char> {
        self.text.get(at).copied()
    }

    fn slice(&self, from: usize, to: usize) -> String {
        self.text.get(from..to).into_iter().flatten().collect()
    }

    /// How long the run of a character that starts here goes.
    fn run(&self, at: usize) -> usize {
        let from = self.text.get(at..).unwrap_or_default();
        from.iter().take_while(|c| Some(*c) == from.first()).count()
    }

    fn runs(&self) -> &HashMap<usize, Vec<usize>> {
        self.runs.get_or_init(|| {
            let mut runs: HashMap<usize, Vec<usize>> = HashMap::new();
            let mut at = 0;
            while let Some(c) = self.at(at) {
                let length = self.run(at);
                if c == '`' {
                    runs.entry(length).or_default().push(at);
                }
                at += length;
            }
            runs
        })
    }

    /// Each bracket that opens and the one that closes it, in one pass, as a stack pairs them.
    fn pairs(&self, left: char, right: char) -> HashMap<usize, usize> {
        let mut pairs = HashMap::new();
        let mut open = Vec::new();
        let mut at = 0;
        while let Some(c) = self.at(at) {
            if c == '\\' {
                at += 1;
            } else if c == left {
                open.push(at);
            } else if c == right
                && let Some(start) = open.pop()
            {
                pairs.insert(start, at);
            }
            at += 1;
        }
        pairs
    }

    /// Where a code span of `length` backticks, opened before `from`, closes: the next run of just as many.
    fn span_end(&self, from: usize, length: usize) -> Option<usize> {
        let starts = self.runs().get(&length)?;
        let next = starts.partition_point(|start| *start < from);
        starts.get(next).copied()
    }

    /// Emphasis opened at `at`, if something closes it before `to`: `*`, `_`, `**`, `__` or `~~`.
    fn emphasis(&self, at: usize, to: usize, failed: &mut Failed) -> Option<Emphasis> {
        // What lies past the stretch being read isn't there for it.
        let within = |index: usize| self.at(index).filter(|_| index < to);
        let before = |index: usize| index.checked_sub(1).and_then(|before| self.at(before));
        let space = |c: Option<char>| c.is_none_or(is_space);
        let mark = self.at(at)?;
        let double = within(at + 1) == Some(mark);
        if mark == '~' && !double {
            return None;
        }
        let long = if double { 2 } else { 1 };
        if failed.0.contains(&(mark, long))
            || space(within(at + long))
            || (mark == '_' && is_letter(before(at)))
        {
            return None;
        }
        let mut close = at + long + 1;
        while close < to {
            let there =
                self.at(close) == Some(mark) && (!double || self.at(close + 1) == Some(mark));
            if self.at(close) == Some('`') {
                // Code spans are passed over whole; a lone mark passes over a double one, which is emphasis within.
                let length = self.run(close);
                let end = self.span_end(close + length, length);
                close = end.filter(|end| end + length <= to).unwrap_or(close) + length;
                continue;
            }
            let twice = !double && within(close + 1) == Some(mark);
            if there && !twice && !space(before(close)) {
                if mark == '_' && is_letter(within(close + long)) {
                    close += 1;
                    continue;
                }
                let mut end = close;
                while double && within(end + long) == Some(mark) {
                    end += 1;
                }
                if end + long > to {
                    break;
                }
                let style = match (mark, double) {
                    ('~', _) => Style::Strike,
                    (_, true) => Style::Strong,
                    (_, false) => Style::Em,
                };
                return Some(Emphasis {
                    style,
                    from: at + long,
                    to: end,
                    next: end + long,
                });
            }
            close += if twice && self.at(close) == Some(mark) {
                2
            } else {
                1
            };
        }
        failed.0.push((mark, long));
        None
    }

    /// A link starting at `at`, and where what follows starts: `[text](href)`, `<https://…>`, or a bare one.
    fn link(&self, at: usize, to: usize, depth: usize) -> Option<(Inline, usize)> {
        match self.at(at)? {
            '[' => {
                let brackets = self.brackets.get_or_init(|| self.pairs('[', ']'));
                let close = *brackets.get(&at)?;
                if self.at(close + 1) != Some('(') {
                    return None;
                }
                let parens = self.parens.get_or_init(|| self.pairs('(', ')'));
                let end = *parens.get(&(close + 1))?;
                if end >= to {
                    return None;
                }
                let target = self.slice(close + 2, end);
                let target = althar_kit::js::trim(&target);
                let angled = target
                    .strip_prefix('<')
                    .and_then(|rest| rest.split_once('>'));
                let href = match angled {
                    Some((href, _)) => href,
                    None => target.split(is_space).next().unwrap_or_default(),
                };
                let link = Inline::Link {
                    href: href.to_owned(),
                    content: self.read(at + 1, close, true, depth + 1),
                };
                Some((link, end + 1))
            }
            '<' => {
                let end = self.web(at + 1, &["https:", "http:", "mailto:"], &['<', '>'])?;
                let closed = self.at(end) == Some('>') && end < to;
                closed.then(|| (self.plain_link(at + 1, end), end + 1))
            }
            'h' if !is_letter(at.checked_sub(1).and_then(|before| self.at(before))) => {
                let start = at + if self.at(at + 4) == Some('s') { 8 } else { 7 };
                let mut end = self.web(at, &["https://", "http://"], &['<'])?;
                // Neither a sentence's own marks nor a bracket around it are of the address.
                let marks = ".,;:!?'\")]";
                while end > start && self.at(end - 1).is_some_and(|c| marks.contains(c)) {
                    end -= 1;
                }
                (end > start && end <= to).then(|| (self.plain_link(at, end), end))
            }
            _ => None,
        }
    }

    fn plain_link(&self, from: usize, to: usize) -> Inline {
        let href = self.slice(from, to);
        Inline::Link {
            content: vec![Inline::Text(href.clone())],
            href,
        }
    }

    /// Where an address that starts here, in one of these ways, ends: at a space or one of these marks, past one character
    /// of its own at least.
    fn web(&self, at: usize, ways: &[&str], marks: &[char]) -> Option<usize> {
        let starts = |way: &&&str| {
            way.chars()
                .enumerate()
                .all(|(i, c)| self.at(at + i) == Some(c))
        };
        let start = at + ways.iter().find(starts)?.len();
        let rest = self.text.get(start..).unwrap_or_default();
        let own = |c: &&char| !is_space(**c) && !marks.contains(c);
        let long = rest.iter().take_while(own).count();
        (long > 0).then_some(start + long)
    }

    /// The text from `from` to `to`; within a link's text (`linked`), nothing is a link again.
    fn read(&self, from: usize, to: usize, linked: bool, depth: usize) -> Vec<Inline> {
        let mut out = Vec::new();
        let mut failed = Failed::default();
        let mut plain = String::new();
        let flush = |plain: &mut String, out: &mut Vec<Inline>| {
            if !plain.is_empty() {
                out.push(Inline::Text(std::mem::take(plain)));
            }
        };
        let mut at = from;
        while let Some(c) = self.at(at).filter(|_| at < to) {
            let next = self.at(at + 1).filter(|_| at + 1 < to);
            match c {
                '\\' if next.is_some_and(|next| next.is_ascii_punctuation()) => {
                    plain.extend(next);
                    at += 2;
                    continue;
                }
                '\n' => {
                    // Every line of a paragraph keeps its own line: Jira shows them so, as GitHub does.
                    let kept = match plain.strip_suffix('\\') {
                        Some(before) => before.len(),
                        None => plain.trim_end_matches(is_space).len(),
                    };
                    plain.truncate(kept);
                    flush(&mut plain, &mut out);
                    out.push(Inline::Break);
                    at += 1;
                    continue;
                }
                '`' => {
                    let length = self.run(at);
                    let end = self.span_end(at + length, length);
                    if let Some(end) = end.filter(|end| end + length <= to) {
                        flush(&mut plain, &mut out);
                        out.push(Inline::Code(code_in(&self.slice(at + length, end))));
                        at = end + length;
                    } else {
                        plain.push_str(&"`".repeat(length));
                        at += length;
                    }
                    continue;
                }
                '[' | '<' | 'h' if !linked => {
                    if let Some((link, next)) = self.link(at, to, depth) {
                        flush(&mut plain, &mut out);
                        out.push(link);
                        at = next;
                        continue;
                    }
                }
                '*' | '_' | '~' if depth < DEEPEST => {
                    if let Some(found) = self.emphasis(at, to, &mut failed) {
                        flush(&mut plain, &mut out);
                        let within = self.read(found.from, found.to, linked, depth + 1);
                        out.push(Inline::Styled(found.style, within));
                        at = found.next;
                        continue;
                    }
                }
                _ => {}
            }
            plain.push(c);
            at += 1;
        }
        flush(&mut plain, &mut out);
        out
    }
}

/// A code span's code: one space off each end, where both have one and it isn't spaces alone.
fn code_in(code: &str) -> String {
    let code = code.replace('\n', " ");
    let within = code
        .strip_prefix(' ')
        .and_then(|code| code.strip_suffix(' '));
    let blank = althar_kit::js::trim(&code).is_empty();
    let within = within.filter(|within| !within.is_empty() && !blank);
    within.map(str::to_owned).unwrap_or(code)
}
