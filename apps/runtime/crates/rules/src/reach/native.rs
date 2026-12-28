//! The native tools that need macOS's services or their normal build caches, by the projects that use them.

use super::scripts::Repository;
use crate::js;

const GRADLE_FILES: [&str; 5] = [
    "gradlew",
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
];
const ANDROID_FILES: [&str; 2] = [
    "app/src/main/AndroidManifest.xml",
    "src/main/AndroidManifest.xml",
];
const DEPENDENCY_FOLDERS: [&str; 3] = ["node_modules", "Pods", "vendor"];

/// What a project's native side runs.
pub(super) struct Native {
    pub commands: Vec<String>,
    pub ios: bool,
    pub android: bool,
}

/// Whether a folder is an iOS project: it has a Podfile, or an Xcode project or workspace, which are folders.
fn is_ios_project(repository: &Repository<'_>, folder: &str) -> bool {
    let folders = repository.disk.folders(folder);
    let is_podfile = |name: &String| name == "Podfile" && !folders.contains(name);
    folders
        .iter()
        .any(|name| name.ends_with(".xcodeproj") || name.ends_with(".xcworkspace"))
        || repository.disk.names(folder).iter().any(is_podfile)
}

/// The folders in one that may hold a project of their own.
fn project_folders(repository: &Repository<'_>, folder: &str) -> Vec<String> {
    let mut folders = repository.disk.folders(folder);
    folders.retain(|name| !name.starts_with('.') && !DEPENDENCY_FOLDERS.contains(&name.as_str()));
    folders
}

/// A native checkout, a named app folder, or a project under ios/, such as ios/App.
fn has_ios_project(repository: &Repository<'_>, folder: &str) -> bool {
    is_ios_project(repository, folder)
        || project_folders(repository, folder).iter().any(|name| {
            let child = repository.paths.join(&[folder, name]);
            is_ios_project(repository, &child)
                || project_folders(repository, &child).iter().any(|inner| {
                    (name == "ios" || inner == "ios")
                        && is_ios_project(repository, &repository.paths.join(&[&child, inner]))
                })
        })
}

/// What a project's native side runs on a Mac, from its packages and its files.
pub(super) fn native_in(repository: &Repository<'_>, packages: &[String], runner: &str) -> Native {
    let folders = js::once([repository.folder, repository.root]);
    let uses = |package: &str| packages.iter().any(|name| name == package);
    let has = |folder: &str, files: &[&str]| {
        files.iter().any(|file| {
            let path = repository.paths.join(&[folder, file]);
            repository.disk.exists(&path)
        })
    };
    let expo = uses("expo");
    let react_native = uses("@react-native-community/cli") || (!expo && uses("react-native"));
    let capacitor_ios = uses("@capacitor/ios");
    let capacitor_android = uses("@capacitor/android");
    let ios = expo
        || react_native
        || capacitor_ios
        || uses("react-native-macos")
        || folders.iter().any(|at| has_ios_project(repository, at));
    let android = expo
        || react_native
        || capacitor_android
        || folders.iter().any(|at| has(at, &ANDROID_FILES))
        || folders.iter().any(|at| {
            let inner = repository.paths.join(&[at, "android"]);
            has(&inner, &GRADLE_FILES) || has(&inner, &ANDROID_FILES)
        });
    let gradle = android || folders.iter().any(|at| has(at, &GRADLE_FILES));

    let mut commands: Vec<String> = Vec::new();
    let mut add = |when: bool, more: &[&str]| {
        if when {
            commands.extend(more.iter().map(|&command| command.to_owned()));
        }
    };
    add(
        ios,
        &[
            "xcrun simctl",
            "xcodebuild",
            "pod install",
            "bundle exec pod install",
            "xcrun devicectl",
            "xcrun xctrace",
        ],
    );
    add(android, &["emulator"]);
    add(gradle, &["gradle", "./gradlew"]);
    add(android, &["./android/gradlew"]);
    let with_runners = |command: &str| {
        [
            command.to_owned(),
            format!("npx {command}"),
            format!("{runner} {command}"),
        ]
    };
    if expo {
        commands.extend(
            ["expo run:ios", "expo run:android"]
                .into_iter()
                .flat_map(with_runners),
        );
    }
    if react_native {
        let own = [
            "react-native run-ios",
            "react-native run-android",
            "rnc-cli run-ios",
            "rnc-cli run-android",
        ];
        commands.extend(own.into_iter().flat_map(with_runners));
        commands.extend(
            ["run-ios", "run-android"].map(|run| format!("npx @react-native-community/cli {run}")),
        );
    }
    let capacitor = [
        (capacitor_ios, "cap run ios"),
        (capacitor_android, "cap run android"),
        (capacitor_ios || capacitor_android, "cap sync"),
    ];
    commands.extend(
        capacitor
            .into_iter()
            .filter(|(when, _)| *when)
            .flat_map(|(_, command)| with_runners(command)),
    );
    Native {
        commands,
        ios,
        android,
    }
}
