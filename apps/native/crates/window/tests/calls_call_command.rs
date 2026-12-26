//! A permission's command on the board, the home and the glance: said once, short.

use althar_window::shared::calls::{Glance, command_of, title_of};

/// The kit's `commandGlance`, as far as these cases need it (the kit is no dependency of the view models yet): a
/// statement a line, `&&` and newlines ending one, two shown, the rest said in a summary.
fn glance(command: &str) -> Glance {
    let statements = command
        .split(['\n', ';'])
        .flat_map(|part| part.split("&&"))
        .filter(|part| !part.trim().is_empty())
        .count();
    Glance {
        lines: statements.min(2),
        has_summary: statements > 2 || command.split('\n').count() > 3,
    }
}

/// `call(title, command = title, label?)`.
fn call<'a>(
    title: &'a str,
    command: Option<&'a str>,
    label: Option<&'a str>,
) -> (&'a str, Option<&'a str>, Option<&'a str>) {
    (title, command, label)
}

fn titled(call: (&str, Option<&str>, Option<&str>)) -> String {
    title_of(call.0, call.1, &glance).to_string()
}

fn commanded(call: (&str, Option<&str>, Option<&str>)) -> Option<String> {
    command_of(call.0, call.1, call.2, &glance)
}

#[test]
fn keeps_a_short_one_command_title_as_it_is_with_no_preview() {
    let one = call("bun test", Some("bun test"), None);
    assert_eq!(titled(one), "bun test");
    assert_eq!(commanded(one), None);
}

#[test]
fn gives_a_command_chain_a_plain_heading_and_the_command_once() {
    let chain = call("a && b && c", Some("a && b && c"), None);
    assert_eq!(titled(chain), "Run commands");
    assert_eq!(commanded(chain).as_deref(), Some("a && b && c"));
}

#[test]
fn gives_a_long_script_a_plain_heading_and_shows_its_label_once() {
    let script = format!(
        "cd /x && python3 - <<'EOF'\n{}EOF\nls",
        "print(1)\n".repeat(30)
    );
    assert_eq!(titled(call(&script, Some(&script), None)), "Run a script");
    assert_eq!(
        commanded(call(&script, Some(&script), Some("short"))).as_deref(),
        Some("short")
    );
}

#[test]
fn leaves_a_written_title_alone_and_shows_the_command_under_it() {
    let written = call("Run the tests", Some("bun test"), None);
    assert_eq!(titled(written), "Run the tests");
    assert_eq!(commanded(written).as_deref(), Some("bun test"));
}
