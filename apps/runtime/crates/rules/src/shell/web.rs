//! Which commands only read an address.

use super::{name_of, parse};
use crate::effort::Effort;
use crate::js::{self, pattern::patterns};

patterns! {
    /// Where a program named by its path is one installed, not a script of the task's: the system's, a package manager's.
    INSTALLED = new(r"^\/(usr\/(local\/)?s?bin|s?bin|opt\/homebrew\/s?bin|nix\/store)\/|(^|\/)node_modules\/\.bin\/|\/\.(bun|cargo|deno|local)\/bin\/");
    ADDRESS = any_case(r"^https?:\/\/");
    CURL_FLAGS = new(r"^-[qfsSIL]+$");
    NUMBER = new(r"^\d+$");
}

/// Whether a program named by its path is one installed.
pub fn is_installed(program: &str) -> bool {
    INSTALLED.test(program)
}

/// Whether a word is a whole web address that names no one to sign in as.
fn is_plain_address(word: &str) -> bool {
    url::Url::parse(word)
        .is_ok_and(|url| url.username().is_empty() && url.password().is_none_or(str::is_empty))
}

/// A plain HTTP read to stdout, with no config, upload, output file, extra command, substitution or arbitrary option.
/// Keep the network sandbox closed: domain allowlists cannot distinguish these from POSTs. More elaborate calls still
/// meet the existing rules.
pub fn reads_web(command: &str) -> bool {
    let effort = Effort::default();
    let parsed = parse(command, &effort);
    let [words] = parsed.commands.as_slice() else {
        return false;
    };
    if parsed.opaque || effort.is_over() {
        return false;
    }
    let program = js::word(words, 0);
    let args = js::rest(words, 1);
    if program.contains('/') && !is_installed(program) {
        return false;
    }
    let curl = match name_of(program) {
        "curl" => true,
        "wget" => false,
        _ => return false,
    };
    // The person's config could otherwise select a method or upload a file.
    let configured = if curl {
        !["-q", "--disable"].contains(&js::word(args, 0))
    } else {
        !["--no-config", "--no-netrc", "--no-hsts"]
            .iter()
            .all(|flag| args.iter().any(|arg| arg == flag))
    };
    if configured {
        return false;
    }
    let mut addresses = 0;
    let mut stdout = curl;
    let mut at = 0;
    while let Some(arg) = args.get(at) {
        at += 1;
        if ADDRESS.test(arg) {
            if !is_plain_address(arg) {
                return false;
            }
            addresses += 1;
            continue;
        }
        if curl {
            if CURL_FLAGS.test(arg)
                || [
                    "--disable",
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--location",
                    "--head",
                    "--get",
                    "--compressed",
                ]
                .contains(&arg.as_str())
            {
                continue;
            }
            if ["--max-time", "--connect-timeout", "--max-redirs"].contains(&arg.as_str())
                && NUMBER.test(js::word(args, at))
            {
                at += 1;
                continue;
            }
            return false;
        }
        match arg.as_str() {
            "-qO-" | "-O-" | "--output-document=-" => stdout = true,
            "--no-config" | "--no-netrc" | "--no-hsts" | "-q" | "--quiet" | "--https-only" => {}
            _ => return false,
        }
    }
    stdout && addresses > 0
}
