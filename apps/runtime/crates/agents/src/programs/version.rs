//! An agent's own version, as its CLI says it (`claude --version`: "2.1.263 (Claude Code)"), for Settings to show under
//! its name.

/// The first version number in what a CLI printed: where a run of digits starts, with a dot and digits after it.
pub fn version_in(output: &str) -> Option<&str> {
    let digits = |from: usize| {
        let rest = output.get(from..).unwrap_or_default();
        rest.bytes().take_while(u8::is_ascii_digit).count()
    };
    let mut at = 0;
    while at < output.len() {
        let run = digits(at);
        if run == 0 {
            at += output.get(at..)?.chars().next()?.len_utf8();
            continue;
        }
        // Each `.` with digits after it, twice at most.
        let mut end = at + run;
        let mut parts = 1;
        while parts < 3 && output.as_bytes().get(end) == Some(&b'.') && digits(end + 1) > 0 {
            end += 1 + digits(end + 1);
            parts += 1;
        }
        if parts > 1 {
            return output.get(at..end);
        }
        at = end;
    }
    None
}

/// A version's major number: 2 for `2.0.29`; none where it isn't a version.
pub fn major_of(version: &str) -> Option<u64> {
    let (major, _) = version.split_once('.')?;
    let whole = !major.is_empty() && major.bytes().all(|b| b.is_ascii_digit());
    whole.then(|| major.parse().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_first_version_said() {
        let cases = [
            ("2.1.263 (Claude Code)", Some("2.1.263")),
            ("codex-cli 0.155.0", Some("0.155.0")),
            ("v1.2.3.4", Some("1.2.3")),
            ("7 of 12.5", Some("12.5")),
            ("é1.", None),
            ("", None),
        ];
        for (output, version) in cases {
            assert_eq!(version_in(output), version, "{output}");
        }
        assert_eq!((major_of("2.0.29"), major_of("v2.0")), (Some(2), None));
    }
}
