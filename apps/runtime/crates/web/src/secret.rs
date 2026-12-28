//! A token of an account's, held for as long as a call needs it.

use std::fmt;

/// A text that is a secret: a token, a sign-in's code, a header made of one, or a file's text with one in it. Printed, it says only that there is one, and it is
/// handed on by nothing but `told`, so where one goes is found by that name.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a secret")
    }
}

impl Secret {
    /// A secret.
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// What it is, for the one place it is sent to.
    pub fn told(&self) -> &str {
        &self.0
    }
}
