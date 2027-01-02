//! Files a tool made rather than someone wrote (`shared/tasks/generated.ts`): lockfiles, snapshots, minified and mapped
//! files, build output, and files named or kept as generated. They go last in a task's changes, their diffs folded
//! until asked for.

/// The file's name: what follows the last slash.
fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether `path` has a folder named one of `folders` anywhere before its file's name (`(^|/)(a|b)/`).
fn in_folder(path: &str, folders: &[&str]) -> bool {
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_some() && folders.contains(&part) {
            return true;
        }
    }
    false
}

/// `\.generated\.\w+$`.
fn named_generated(path: &str) -> bool {
    path.rsplit_once(".generated.").is_some_and(|(_, after)| {
        !after.is_empty()
            && after
                .chars()
                .all(|one| one.is_ascii_alphanumeric() || one == '_')
    })
}

const LOCKFILES: &[&str] = &[
    "bun.lockb",
    "bun.lock",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "deno.lock",
    "Cargo.lock",
    "go.sum",
    "Gemfile.lock",
    "composer.lock",
    "poetry.lock",
    "Pipfile.lock",
    "uv.lock",
    "flake.lock",
    "Podfile.lock",
    "Package.resolved",
    "mix.lock",
    "pubspec.lock",
    "packages.lock.json",
];

/// Whether a file at `path` was made by a tool.
pub fn is_generated(path: &str) -> bool {
    let name = name_of(path);
    LOCKFILES.contains(&name)
        || name.ends_with(".snap")
        || in_folder(path, &["__snapshots__"])
        || name.ends_with(".min.js")
        || name.ends_with(".min.css")
        || name.ends_with(".map")
        || in_folder(path, &["dist", "build", "out", ".next", "coverage"])
        || in_folder(path, &["__generated__", "generated"])
        || named_generated(path)
        || name.ends_with(".pb.go")
        || name.ends_with("_pb2.py")
        || name.ends_with("_pb2_grpc.py")
        || name.ends_with(".g.dart")
}

#[cfg(test)]
mod tests {
    use super::is_generated;

    #[test]
    fn says_what_a_tool_made() {
        for made in [
            "bun.lock",
            "web/Cargo.lock",
            "a/__snapshots__/x.ts",
            "x.test.snap",
            "app.min.js",
            "app.js.map",
            "dist/index.js",
            "packages/a/build/x.js",
            "src/generated/types.rs",
            "schema.generated.ts",
            "api.pb.go",
            "x_pb2_grpc.py",
            "x.g.dart",
        ] {
            assert!(is_generated(made), "{made}");
        }
        for written in [
            "src/main.rs",
            "docs/build.md",
            "buildings/a.ts",
            "generated.ts",
            "lock.rs",
        ] {
            assert!(!is_generated(written), "{written}");
        }
    }
}
