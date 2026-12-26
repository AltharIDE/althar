//! Where a path gives way (`lib/code/shortPath.ts`). A path is its folders then what it ends with (a file's name, or
//! the last folder of a folder); a narrow room takes whole folders off its start, "…/tests/Coordinator.test.ts", and
//! never a part of a name. The widths are what the text system measured, so this holds for any font.

/// The mark a path is shown with where folders were dropped, with the separator its own folders use: "…/", or "…\"
/// on Windows.
pub fn ellipsis_of(folders: &[String]) -> String {
    let separator = folders
        .first()
        .and_then(|first| first.chars().last())
        .unwrap_or('/');
    format!("…{separator}")
}

/// A path in its folders and what it ends with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PathParts {
    /// The folders in front, each with its slash: ["packages/", "runtime/"].
    pub folders: Vec<String>,
    /// What the path ends with: "Coordinator.ts", or for a folder "src/".
    pub end: String,
}

/// A Windows path: by its drive or share, by having backslashes and no forward slash, or, mixed, by having several
/// backslashes ("packages/ui\src\a.ts"); one backslash among forward slashes is taken as part of a name, as a POSIX
/// name may hold one.
fn is_windows(path: &str) -> bool {
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    drive
        || path.starts_with("\\\\")
        || (path.contains('\\') && !path.contains('/'))
        || path.matches('\\').count() > 1
}

/// A path in its folders and its end: a trailing separator makes the last folder the end. A Windows path parts at its
/// backslashes as well as its slashes.
pub fn parts_of(path: &str) -> PathParts {
    let windows = is_windows(path);
    let separator = |b: u8| b == b'/' || (windows && b == b'\\');
    let bytes = path.as_bytes();
    let body = match bytes.last() {
        Some(last) if bytes.len() > 1 && separator(*last) => &path[..path.len() - 1],
        _ => path,
    };
    let at = body
        .bytes()
        .rposition(separator)
        .map(|at| at + 1)
        .unwrap_or(0);
    let mut folders = Vec::new();
    let mut start = 0;
    for (i, b) in body.bytes().enumerate().take(at) {
        if separator(b) {
            folders.push(body[start..=i].to_owned());
            start = i + 1;
        }
    }
    PathParts {
        folders,
        end: path[at..].to_owned(),
    }
}

/// How many folders to drop from the start so the path fits the room: none where it all fits, else the fewest that
/// do, and at most all of them (the end alone, kept with its "…/", is as narrow as a path gets). `folders` are the
/// widths of the folders in front, `end` the width of what it ends with, `ellipsis` the width of "…/".
pub fn folders_to_drop(folders: &[f32], end: f32, ellipsis: f32, room: f32) -> usize {
    let slack = 0.5;
    let mut width = end + folders.iter().sum::<f32>();
    if width <= room + slack {
        return 0;
    }
    for (dropped, folder) in folders.iter().enumerate() {
        width -= folder;
        if width + ellipsis <= room + slack {
            return dropped + 1;
        }
    }
    folders.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(folders: &[&str], end: &str) -> PathParts {
        PathParts {
            folders: folders.iter().map(|one| (*one).to_owned()).collect(),
            end: end.to_owned(),
        }
    }

    #[test]
    fn splits_a_path_in_its_folders_and_its_end() {
        assert_eq!(
            parts_of("packages/runtime/src/Coordinator.ts"),
            parts(&["packages/", "runtime/", "src/"], "Coordinator.ts")
        );
        assert_eq!(parts_of("README.md"), parts(&[], "README.md"));
    }

    #[test]
    fn parts_a_windows_path_at_its_backslashes_and_a_mixed_one_at_both() {
        assert_eq!(
            parts_of("C:\\Users\\alice\\project"),
            parts(&["C:\\", "Users\\", "alice\\"], "project")
        );
        assert_eq!(
            parts_of("C:\\Users/alice\\src\\"),
            parts(&["C:\\", "Users/", "alice\\"], "src\\")
        );
        assert_eq!(parts_of("\\\\server\\share\\a.ts").end, "a.ts");
        assert_eq!(
            parts_of("packages\\ui\\a.ts"),
            parts(&["packages\\", "ui\\"], "a.ts")
        );
        assert_eq!(
            parts_of("packages/ui\\src\\Coordinator.ts"),
            parts(&["packages/", "ui\\", "src\\"], "Coordinator.ts")
        );
    }

    #[test]
    fn leaves_a_backslash_in_a_name_where_the_path_is_not_a_windows_one() {
        assert_eq!(parts_of("src/we\\ird.ts"), parts(&["src/"], "we\\ird.ts"));
        assert_eq!(parts_of("we\\ird"), parts(&["we\\"], "ird"));
    }

    #[test]
    fn ends_a_folder_with_its_last_folder() {
        assert_eq!(
            parts_of("packages/runtime/"),
            parts(&["packages/"], "runtime/")
        );
        assert_eq!(
            parts_of("packages/runtime"),
            parts(&["packages/"], "runtime")
        );
        assert_eq!(ellipsis_of(&parts_of("a\\b\\c").folders), "…\\");
        assert_eq!(ellipsis_of(&[]), "…/");
    }

    #[test]
    fn drops_the_fewest_folders_that_make_room() {
        let folders = [9., 8., 4.];
        assert_eq!(folders_to_drop(&folders, 10., 2., 31.), 0);
        assert_eq!(folders_to_drop(&folders, 10., 2., 30.), 1);
        assert_eq!(folders_to_drop(&folders, 10., 2., 16.), 2);
        assert_eq!(folders_to_drop(&folders, 10., 2., 12.), 3);
        // The end stays whole, with its "…/", however narrow the room.
        assert_eq!(folders_to_drop(&folders, 10., 2., 3.), 3);
        assert_eq!(folders_to_drop(&[], 10., 2., 3.), 0);
    }
}
