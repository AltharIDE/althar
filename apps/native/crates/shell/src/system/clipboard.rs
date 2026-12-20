//! A token on the clipboard, for connecting a code host or tracker (apps/desktop/src/main/system/clipboard.ts): the
//! window asks while a step waits for one. Only text that looks like a token goes back, a line of one word starting as
//! some service's tokens do; whatever else the person copied never reaches the screen. The window reads the clipboard
//! (GPUI's), and only on this computer's workspace; this says what of it is a token.

/// What the services' tokens start with: GitHub's fine-grained and classic, GitLab's, Atlassian's, Trello's, Linear's
/// and ClickUp's keys.
pub const TOKEN_PREFIXES: [&str; 7] = [
    "github_pat_",
    "ghp_",
    "glpat-",
    "ATATT",
    "ATTA",
    "lin_api_",
    "pk_",
];

/// The text, where it is a token; none for anything else.
pub fn token_in(text: &str) -> Option<String> {
    let token = text.trim();
    let length = token.encode_utf16().count();
    ((20..=400).contains(&length)
        && !token.chars().any(char::is_whitespace)
        && TOKEN_PREFIXES
            .iter()
            .any(|prefix| token.starts_with(prefix)))
    .then(|| token.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_back_only_a_token() {
        assert_eq!(
            token_in("  ghp_abcdefghijklmnopqrstuvwxyz\n"),
            Some("ghp_abcdefghijklmnopqrstuvwxyz".into())
        );
        assert_eq!(token_in("ghp_short"), None);
        assert_eq!(
            token_in("my password is ghp_abcdefghijklmnopqrstuvwxyz"),
            None
        );
        assert_eq!(token_in("ghp_abcdefghij klmnopqrstuvwxyz"), None);
        assert_eq!(token_in("hello world, a long piece of text"), None);
    }
}
