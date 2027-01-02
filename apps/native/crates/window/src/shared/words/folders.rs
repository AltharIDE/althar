//! A folder as the person would recognise it (`shared/words/folders.ts`): under their home, from `~`.

/// `name` in `place`, with what that computer puts between folders, as the kit's panel says it (`repository_clone`).
pub fn under(place: &str, name: &str) -> String {
    let between = if place.contains('\\') { '\\' } else { '/' };
    format!("{place}{between}{name}")
}

/// `path.replace(/^\/(?:Users|home)\/[^/]+(?=\/)/, '~')`.
pub fn short_folder(path: &str) -> String {
    for home in ["/Users/", "/home/"] {
        if let Some(rest) = path.strip_prefix(home)
            && let Some(at) = rest.find('/')
            && at > 0
        {
            return format!("~{}", &rest[at..]);
        }
    }
    path.to_string()
}

#[cfg(test)]
mod tests {
    use super::short_folder;

    #[test]
    fn writes_what_is_under_the_home_from_a_tilde() {
        assert_eq!(short_folder("/Users/dana/code/kestrel"), "~/code/kestrel");
        assert_eq!(short_folder("/home/dana/code"), "~/code");
        assert_eq!(short_folder("/home/dana"), "/home/dana");
        assert_eq!(short_folder("/srv/code"), "/srv/code");
    }
}
