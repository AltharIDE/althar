//! A repository's role to its project, as an agent's brief says it (packages/runtime/src/workspace/projects/roles.ts).

/// "meridian-web, the frontend". Other says nothing.
fn role_words(role: &str) -> Option<&'static str> {
    Some(match role {
        "service" => "a service",
        "frontend" => "the frontend",
        "infrastructure" => "infrastructure",
        "library" => "a library",
        "docs" => "docs",
        _ => return None,
    })
}

/// A repository by its name, with its role where it has one: `meridian-web, the frontend`.
pub fn with_role(name: &str, role: &str) -> String {
    match role_words(role) {
        None => name.to_owned(),
        Some(words) => format!("{name}, {words}"),
    }
}
