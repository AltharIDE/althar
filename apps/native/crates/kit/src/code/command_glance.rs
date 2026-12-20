//! A command as a card shows it at a glance (`lib/code/commandGlance.ts`): its first command or two, and a line
//! saying what is left out. The command itself is never changed; the thread's permission card keeps every line, to
//! read before allowing.

use althar_words::{types::GlanceWords, words};

use super::js;

/// The commands to show, and what they leave out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandGlance {
    /// The commands to show, one per line, each cut short where it is long.
    pub lines: Vec<String>,
    /// What the lines leave out, where they leave anything: "and 2 more · 41 lines in all".
    pub summary: Option<String>,
}

/// What a glance says of what it leaves out: the kit's words ([`GlanceWords`]), or a caller's own.
pub trait GlanceSays {
    /// How many more commands there are.
    fn more(&self, n: usize) -> String;
    /// How many lines the whole script is; said only of more than three.
    fn lines(&self, n: usize) -> String;
    /// How long the whole command is, where a line of it was cut.
    fn characters(&self, n: usize) -> String;
}

impl GlanceSays for GlanceWords {
    fn more(&self, n: usize) -> String {
        GlanceWords::more(self, n as f64)
    }
    fn lines(&self, n: usize) -> String {
        GlanceWords::lines(self, n as f64)
    }
    fn characters(&self, n: usize) -> String {
        GlanceWords::characters(self, n as f64)
    }
}

const SHOWN: usize = 2;
const WIDTH: usize = 96;

/// One statement of a script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    pub text: String,
    /// Lines of a heredoc's body, left out.
    pub body: usize,
}

/// Where a line opens a heredoc, its end word: `<<-?\s*(?:'([^']+)'|"([^"]+)"|\\?([A-Za-z_][\w]*))`, first found.
fn heredoc(line: &str) -> Option<&str> {
    let bytes = line.as_bytes();
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    // Every place it could start, as a regex tries them: `<<<` holds two.
    let starts = (0..bytes.len().saturating_sub(1)).filter(|at| &bytes[*at..*at + 2] == b"<<");
    for start in starts {
        let mut at = start + 2;
        if bytes.get(at) == Some(&b'-') {
            at += 1;
        }
        let rest = js::trim_start(&line[at..]);
        let quoted = |quote: char| {
            let inner = rest.strip_prefix(quote)?;
            let end = inner.find(quote)?;
            (end > 0).then(|| &inner[..end])
        };
        if let Some(end) = quoted('\'').or_else(|| quoted('"')) {
            return Some(end);
        }
        let bare = rest.strip_prefix('\\').unwrap_or(rest);
        if bare
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        {
            let len = bare.bytes().take_while(|b| word(*b)).count();
            return Some(&bare[..len]);
        }
    }
    None
}

/// The statements of a script: a line each, a heredoc's body folded into the line that opens it, and `&&`, `||` and
/// `;` outside quotes ending one.
pub fn statements_of(script: &str) -> Vec<Statement> {
    let mut out = Vec::new();
    let script = script.replace("\r\n", "\n");
    let rows: Vec<&str> = script.split('\n').collect();
    let mut row = 0;
    while row < rows.len() {
        let line = rows[row];
        let mut body = 0;
        if let Some(end) = heredoc(line) {
            let mut next = row + 1;
            while next < rows.len() && js::trim(rows[next]) != end {
                next += 1;
            }
            body = next - row - 1;
            row = next.min(rows.len() - 1);
        }
        let parts = split_line(line);
        let last = parts.len().saturating_sub(1);
        for (index, text) in parts.into_iter().enumerate() {
            if !text.is_empty() {
                out.push(Statement {
                    text,
                    body: if index == last { body } else { 0 },
                });
            }
        }
        row += 1;
    }
    out
}

/// One line cut at `&&`, `||` and `;` that are not quoted.
fn split_line(line: &str) -> Vec<String> {
    let bytes = line.as_bytes();
    let mut parts = Vec::new();
    let mut quote = 0u8;
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if quote != 0 {
            if c == b'\\' && quote == b'"' {
                i += 1;
            } else if c == quote {
                quote = 0;
            }
        } else if c == b'\\' {
            i += 1;
        } else if c == b'\'' || c == b'"' {
            quote = c;
        } else if c == b';' || ((c == b'&' || c == b'|') && bytes.get(i + 1) == Some(&c)) {
            parts.push(js::trim(&line[start..i]).to_owned());
            if c != b';' {
                i += 1;
            }
            start = i + 1;
        }
        i += 1;
    }
    parts.push(js::trim(line.get(start..).unwrap_or_default()).to_owned());
    parts.retain(|part| !part.is_empty());
    parts
}

/// A leading `cd dir &&` is left out, as it only says where; any `cd` joined with `||`, or after another command,
/// stays.
fn drop_leading_cd(all: Vec<Statement>, whole: &str) -> Vec<Statement> {
    let Some(first) = all.first() else {
        return all;
    };
    let cd = ["cd", "pushd"].iter().any(|word| {
        first
            .text
            .strip_prefix(word)
            .and_then(|rest| rest.chars().next())
            .is_some_and(js::is_space)
    });
    if all.len() < 2 || !cd {
        return all;
    }
    let after = whole
        .find(&first.text)
        .map(|at| js::trim_start(&whole[at + first.text.len()..]))
        .unwrap_or(whole);
    if after.starts_with("||") {
        all
    } else {
        all.into_iter().skip(1).collect()
    }
}

fn cut(text: &str) -> String {
    if js::length(text) > WIDTH {
        format!("{}…", js::trim_end(js::slice_to(text, WIDTH - 1)))
    } else {
        text.to_owned()
    }
}

/// A command as a card shows it at a glance, in the kit's words; `command` is the shortened form (`label`) where the
/// runtime gave one.
pub fn command_glance(command: &str) -> CommandGlance {
    command_glance_saying(command, &words().kit.lib.command_glance)
}

/// A command at a glance, saying what it leaves out in `says`' words.
pub fn command_glance_saying(command: &str, says: &dyn GlanceSays) -> CommandGlance {
    let whole = js::trim(command);
    let statements = drop_leading_cd(statements_of(whole), whole);
    if statements.is_empty() {
        return CommandGlance {
            lines: vec![cut(whole)],
            summary: None,
        };
    }
    let shown = &statements[..statements.len().min(SHOWN)];
    let lines = shown
        .iter()
        .map(|one| match one.body {
            0 => cut(&one.text),
            _ => cut(&format!("{} …", one.text)),
        })
        .collect();
    let clipped = shown.iter().any(|one| js::length(&one.text) > WIDTH);
    let rest = statements.len() - shown.len();
    let rows = whole.split('\n').count();
    let mut parts = Vec::new();
    if rest > 0 {
        parts.push(says.more(rest));
    }
    if rows > 3 {
        parts.push(says.lines(rows));
    } else if clipped {
        parts.push(says.characters(js::length(whole)));
    }
    CommandGlance {
        lines,
        summary: (!parts.is_empty()).then(|| parts.join(" · ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glance(command: &str) -> (Vec<&'static str>, Option<String>) {
        let glance = command_glance(command);
        (
            glance
                .lines
                .into_iter()
                .map(|line| &*Box::leak(line.into_boxed_str()))
                .collect(),
            glance.summary,
        )
    }

    fn script() -> String {
        let mut rows = vec!["cd /Users/me/work/althar && python3 - <<'EOF'".to_owned()];
        rows.extend((0..30).map(|i| format!("print(\"<h1>page {i}</h1>\")  # && ; not a split")));
        rows.push("EOF".into());
        rows.push("cat > peek.mjs <<'EOF'".into());
        rows.extend((0..6).map(|i| format!("console.log({i})")));
        rows.extend(["EOF", "ls", "lsof -iTCP:5374 -sTCP:LISTEN"].map(String::from));
        rows.join("\n")
    }

    #[test]
    fn shows_a_one_liner_as_it_is() {
        assert_eq!(glance("bun test"), (vec!["bun test"], None));
    }

    #[test]
    fn cuts_a_long_one_liner_and_says_how_long_it_is() {
        let long = format!("curl {}", "https://example.com/a/very/long/path/".repeat(8));
        let glance = command_glance(&long);
        assert_eq!(glance.lines.len(), 1);
        assert!(glance.lines[0].ends_with('…'));
        assert!(js::length(&glance.lines[0]) <= 96);
        assert_eq!(
            glance.summary,
            Some(format!("{} characters in all", long.len()))
        );
    }

    #[test]
    fn shows_the_first_two_commands_of_a_chain_and_counts_the_rest() {
        assert_eq!(
            glance("a && b && c"),
            (vec!["a", "b"], Some("and 1 more".into()))
        );
        assert_eq!(
            glance("git add . && git commit -m \"x; y\" && git push && bun test").0,
            vec!["git add .", "git commit -m \"x; y\""]
        );
    }

    #[test]
    fn leaves_out_a_leading_cd() {
        assert_eq!(glance("cd /some/dir && bun test").0, vec!["bun test"]);
    }

    #[test]
    fn folds_a_heredoc_body_into_the_command_that_opens_it() {
        let script = script();
        let glance = command_glance(&script);
        assert_eq!(
            glance.lines,
            vec!["python3 - <<'EOF' …", "cat > peek.mjs <<'EOF' …"]
        );
        assert_eq!(
            glance.summary,
            Some(format!(
                "and 2 more · {} lines in all",
                script.split('\n').count()
            ))
        );
    }

    #[test]
    fn keeps_the_whole_of_a_short_multi_line_script() {
        assert_eq!(
            glance("mkdir out\nls out"),
            (vec!["mkdir out", "ls out"], None)
        );
    }

    #[test]
    fn keeps_a_cd_joined_with_or_or_after_another_command() {
        assert_eq!(
            glance("cd /missing || exit 1").0,
            vec!["cd /missing", "exit 1"]
        );
        assert_eq!(
            glance("echo start; cd /target; run").0,
            vec!["echo start", "cd /target"]
        );
    }

    fn statement(text: &str, body: usize) -> Statement {
        Statement {
            text: text.into(),
            body,
        }
    }

    #[test]
    fn folds_a_body_whichever_way_its_end_word_is_written() {
        let script = [
            "cat > a.txt <<\"END\"",
            "one",
            "END",
            "cat > b.txt <<-TABS",
            "\ttwo",
            "\tTABS",
            "cat > c.txt << \\RAW",
            "three",
            "RAW",
        ]
        .join("\n");
        assert_eq!(
            statements_of(&script),
            vec![
                statement("cat > a.txt <<\"END\"", 1),
                statement("cat > b.txt <<-TABS", 1),
                statement("cat > c.txt << \\RAW", 1),
            ]
        );
        assert_eq!(
            glance(&script),
            (
                vec!["cat > a.txt <<\"END\" …", "cat > b.txt <<-TABS …"],
                Some("and 1 more · 9 lines in all".into())
            )
        );
    }

    #[test]
    fn folds_every_line_after_a_body_whose_end_never_comes() {
        assert_eq!(
            statements_of("cat <<EOF\nline one\nline two && not a command"),
            vec![statement("cat <<EOF", 2)]
        );
    }

    #[test]
    fn gives_the_body_to_the_last_command_on_the_line_that_opens_it() {
        assert_eq!(
            statements_of("cd out && cat > x <<'EOF'\nbody\nEOF"),
            vec![statement("cd out", 0), statement("cat > x <<'EOF'", 1)]
        );
    }

    #[test]
    fn reads_quotes_and_escapes_as_a_shell_does() {
        // An escaped quote inside double quotes doesn't end it.
        assert_eq!(
            glance("echo \"a \\\" && b\" && ls").0,
            vec!["echo \"a \\\" && b\"", "ls"]
        );
        // A backslash in single quotes is itself.
        assert_eq!(glance("echo 'a\\' && ls").0, vec!["echo 'a\\'", "ls"]);
        // An escaped separator doesn't end a command.
        assert_eq!(
            glance("find . -exec rm {} \\; && ls").0,
            vec!["find . -exec rm {} \\;", "ls"]
        );
        // A single & or | is part of the command.
        assert_eq!(
            glance("sleep 1 & wait | cat").0,
            vec!["sleep 1 & wait | cat"]
        );
        // A command of nothing but separators shows as it is.
        assert_eq!(glance(" ; ; "), (vec!["; ;"], None));
    }

    struct Short;

    impl GlanceSays for Short {
        fn more(&self, n: usize) -> String {
            format!("+{n}")
        }
        fn lines(&self, n: usize) -> String {
            format!("{n} rows")
        }
        fn characters(&self, n: usize) -> String {
            format!("{n} chars")
        }
    }

    #[test]
    fn says_what_is_left_out_in_the_words_given() {
        let glance = command_glance_saying("a && b && c && d\ne\nf\ng", &Short);
        assert_eq!(glance.lines, vec!["a", "b"]);
        assert_eq!(glance.summary.as_deref(), Some("+5 · 4 rows"));
        let long = format!("echo {}", "x".repeat(120));
        assert_eq!(
            command_glance_saying(&long, &Short).summary.as_deref(),
            Some("125 chars")
        );
    }
}
