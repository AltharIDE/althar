//! The editors on this computer that a task's files open in (apps/desktop/src/runtime/editors.ts): found, opened on the
//! task's folder and, where the editor can be told, at a file and line. On a Mac by their app; on Windows and Linux by the
//! command each puts on the PATH (`code`, `cursor`, `zed`). The system's file manager is always there, to show the file.
//! Nothing is installed or configured; an editor not found isn't offered.

use std::path::Path;
use std::sync::Arc;

use althar_agents::programs::installs::{Copies, Looking, is_executable, locate};
use althar_agents::system::{Computer, System};
use althar_kit::js::encode_uri_component;
use althar_kit::machine::left;
use althar_kit::machine::spawner::{Command, Spawner};
use althar_record::json::Json;
use althar_rt_api::{Editor, Editors, OpenAt};
use althar_rt_place::agents::installs::OnDevice as _;
use futures_util::future::BoxFuture;

use crate::agents::took;
use crate::on_device::{Device, SPAWN};

/// How an editor's command is told a file and a line.
#[derive(Clone, Copy)]
enum Line {
    /// `-g file:12`.
    Goto,
    /// `file:12`.
    Colon,
    /// `--line 12 file`.
    Flag,
}

struct Known {
    id: &'static str,
    /// Its name, which its app on a Mac is called too, unless said.
    name: &'static str,
    app: Option<&'static str>,
    /// The scheme of a link that opens a file at a line on a Mac, for an editor that takes one.
    scheme: Option<&'static str>,
    /// Its command on Windows and Linux.
    cli: Option<(&'static str, Line)>,
}

const fn known(
    id: &'static str,
    name: &'static str,
    scheme: Option<&'static str>,
    cli: Option<(&'static str, Line)>,
) -> Known {
    Known {
        id,
        name,
        app: None,
        scheme,
        cli,
    }
}

const KNOWN: [Known; 13] = [
    known(
        "cursor",
        "Cursor",
        Some("cursor"),
        Some(("cursor", Line::Goto)),
    ),
    Known {
        app: Some("Visual Studio Code"),
        ..known(
            "vscode",
            "VS Code",
            Some("vscode"),
            Some(("code", Line::Goto)),
        )
    },
    known(
        "windsurf",
        "Windsurf",
        Some("windsurf"),
        Some(("windsurf", Line::Goto)),
    ),
    known("zed", "Zed", Some("zed"), Some(("zed", Line::Colon))),
    known("sublime", "Sublime Text", None, Some(("subl", Line::Colon))),
    known("idea", "IntelliJ IDEA", None, Some(("idea", Line::Flag))),
    known("webstorm", "WebStorm", None, Some(("webstorm", Line::Flag))),
    known("pycharm", "PyCharm", None, Some(("pycharm", Line::Flag))),
    known("goland", "GoLand", None, Some(("goland", Line::Flag))),
    known(
        "rustrover",
        "RustRover",
        None,
        Some(("rustrover", Line::Flag)),
    ),
    known("xcode", "Xcode", None, None),
    known("nova", "Nova", None, None),
    known("bbedit", "BBEdit", None, None),
];

impl Known {
    fn app(&self) -> &'static str {
        self.app.unwrap_or(self.name)
    }
}

/// The file managers, by the id each system's is offered by.
const MANAGERS: [&str; 3] = ["finder", "explorer", "files"];

/// The app the system opens a file of its kind with: not an editor offered, but how the viewer hands a file on.
const OWN_APP: &str = "app";

/// What opens in an app of its own: documents, pictures, films and sounds alone, since opening another may run it. An SVG
/// isn't among them: its app is a browser, which runs the scripts in one.
const OWN_APP_OPENS: [&str; 26] = [
    "pdf", "docx", "xlsx", "pptx", "ipynb", "csv", "tsv", "png", "jpg", "jpeg", "gif", "webp",
    "avif", "bmp", "ico", "heic", "heif", "mp4", "m4v", "mov", "webm", "mp3", "m4a", "wav", "ogg",
    "flac",
];

fn opens_in_own_app(file: &str) -> bool {
    let kind = file.rsplit_once('.').map_or("", |(_, kind)| kind);
    !kind.is_empty() && (OWN_APP_OPENS.iter()).any(|opens| kind.eq_ignore_ascii_case(opens))
}

/// A link to a file at a line: each part of its path encoded, so a `#` or `?` in a name stays part of it.
fn file_link(scheme: &str, path: &str, line: f64) -> String {
    let parts: Vec<String> = path.split('/').map(encode_uri_component).collect();
    format!("{scheme}://file{}:{}", parts.join("/"), said(line))
}

/// A line's number, as JavaScript writes one.
fn said(line: f64) -> String {
    Json::Number(line).text()
}

/// How an editor's command is told to open a file at a line.
fn args_at(line: Line, file: &str, at: f64) -> Vec<String> {
    let at = said(at);
    match line {
        Line::Goto => vec!["-g".to_owned(), format!("{file}:{at}")],
        Line::Colon => vec![format!("{file}:{at}")],
        Line::Flag => vec!["--line".to_owned(), at, file.to_owned()],
    }
}

/// One command of opening something, and whether it is waited for: one that hands on what it is given ends at once with
/// whether it could, and an editor's own command is left running.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Ends(&'static str, Vec<String>),
    Stays(String, Vec<String>),
}

/// The commands that open a folder, then a file in it, in an editor, one after another while each opens; none for an editor
/// that isn't known, or not here.
fn steps(
    system: System,
    editor: &str,
    at: &OpenAt,
    command_of: impl Fn(&str) -> Option<String>,
) -> Vec<Step> {
    let (folder, file) = (at.folder.as_str(), at.file.as_deref());
    let line = at.line.unwrap_or(1.0);
    if editor == OWN_APP {
        let Some(file) = file.filter(|file| opens_in_own_app(file)) else {
            return Vec::new();
        };
        let file = vec![file.to_owned()];
        return vec![match system {
            System::MacOs => Step::Ends("open", file),
            System::Windows => Step::Stays("explorer.exe".to_owned(), file),
            System::Linux => Step::Ends("xdg-open", file),
        }];
    }
    if MANAGERS.contains(&editor) {
        return vec![revealed(system, folder, file)];
    }
    let Some(known) = KNOWN.iter().find(|known| known.id == editor) else {
        return Vec::new();
    };
    if system == System::MacOs {
        let app = |path: &str| vec!["-a".to_owned(), known.app().to_owned(), path.to_owned()];
        let mut steps = vec![Step::Ends("open", app(folder))];
        steps.extend(file.map(|file| {
            let at = known.scheme.map(|scheme| file_link(scheme, file, line));
            Step::Ends("open", at.map_or_else(|| app(file), |link| vec![link]))
        }));
        return steps;
    }
    let Some((cli, how)) = known.cli else {
        return Vec::new();
    };
    let Some(command) = command_of(cli) else {
        return Vec::new();
    };
    let mut steps = vec![Step::Stays(command.clone(), vec![folder.to_owned()])];
    steps.extend(file.map(|file| Step::Stays(command, args_at(how, file, line))));
    steps
}

/// Shows a file, or the folder, in the system's file manager.
fn revealed(system: System, folder: &str, file: Option<&str>) -> Step {
    match system {
        System::MacOs => {
            let shown = vec!["-R".to_owned(), file.unwrap_or(folder).to_owned()];
            Step::Ends("open", shown)
        }
        System::Windows => {
            let shown = file.map_or_else(|| folder.to_owned(), |file| format!("/select,{file}"));
            Step::Stays("explorer.exe".to_owned(), vec![shown])
        }
        System::Linux => {
            let around = file.and_then(|file| Path::new(file).parent());
            let shown = around.map_or_else(
                || folder.to_owned(),
                |around| around.to_string_lossy().into_owned(),
            );
            Step::Ends("xdg-open", vec![shown])
        }
    }
}

/// A script's command line for Windows' shell, each part quoted; none for one with a quote or a `%` in it, as no quoting
/// makes it safe there.
fn shell_line(command: &str, args: &[String]) -> Option<String> {
    let parts = || std::iter::once(command).chain(args.iter().map(String::as_str));
    if parts().any(|part| part.contains(['"', '%'])) {
        return None;
    }
    let quoted: Vec<String> = parts().map(|part| format!("\"{part}\"")).collect();
    Some(quoted.join(" "))
}

/// Whether a command is a script only Windows' shell runs.
fn is_script(system: System, command: &str) -> bool {
    let ending = command.rsplit_once('.').map_or("", |(_, ending)| ending);
    system == System::Windows
        && ["cmd", "bat"]
            .iter()
            .any(|script| ending.eq_ignore_ascii_case(script))
}

#[cfg(windows)]
fn through_shell(line: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt as _;

    let shell = std::env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into());
    let mut command = std::process::Command::new(shell);
    // The line as it is: cmd.exe takes off the outer quotes (/s).
    command
        .args(["/d", "/s", "/c"])
        .raw_arg(format!("\"{line}\""));
    command
}

/// Nowhere but on Windows is a command a script of its shell's.
#[cfg(not(windows))]
fn through_shell(line: &str) -> std::process::Command {
    let mut command = std::process::Command::new("cmd.exe");
    command.args(["/d", "/s", "/c", line]);
    command
}

/// Starts an editor's command and leaves it running; whether it started.
fn start(system: System, command: &str, args: &[String]) -> bool {
    let started = if is_script(system, command) {
        let Some(line) = shell_line(command, args) else {
            return false;
        };
        left::start(through_shell(&line))
    } else {
        let mut starting = std::process::Command::new(command);
        starting.args(args);
        left::start(starting)
    };
    if let Err(error) = &started {
        tracing::warn!(%error, "An editor couldn't be started");
    }
    started.is_ok()
}

/// The editors found, in the order they are offered.
fn found(
    computer: &Computer,
    exists: impl Fn(&Path) -> bool,
    command_of: impl Fn(&str) -> Option<String>,
) -> Vec<Editor> {
    let home = Path::new(&computer.home).join("Applications");
    let apps = [Path::new("/Applications"), &home];
    let here = |known: &&Known| match computer.system {
        System::MacOs => {
            let app = format!("{}.app", known.app());
            apps.iter().any(|folder| exists(&folder.join(&app)))
        }
        System::Windows | System::Linux => {
            known.cli.is_some_and(|(cli, _)| command_of(cli).is_some())
        }
    };
    let said = |known: &Known| Editor {
        id: known.id,
        name: known.name,
    };
    KNOWN.iter().filter(here).map(said).collect()
}

/// The commands editors go by on Linux.
pub(crate) fn commands() -> impl Iterator<Item = &'static str> {
    KNOWN.iter().filter_map(|known| Some(known.cli?.0))
}

/// The same command run out on the device, outside a Flatpak's sandbox, and left running there: an editor of the person's
/// needs their display and their session, so it has all of the device's environment.
fn out_there(step: Step, path: impl Fn(&str) -> String) -> Step {
    let (command, args) = match step {
        Step::Ends(command, args) => (command.to_owned(), args),
        Step::Stays(command, args) => (command, args),
    };
    let args = args.iter().map(|arg| path(arg));
    let args = ["--host".to_owned(), command].into_iter().chain(args);
    Step::Stays(SPAWN.to_owned(), args.collect())
}

/// This computer's editors.
pub struct EditorsHere {
    computer: Arc<Computer>,
    spawner: Arc<dyn Spawner>,
    /// The device outside a Flatpak's sandbox, where the person's own are.
    device: Option<Arc<Device>>,
}

impl EditorsHere {
    pub fn new(
        computer: Arc<Computer>,
        spawner: Arc<dyn Spawner>,
        device: Option<Arc<Device>>,
    ) -> Self {
        Self {
            computer,
            spawner,
            device,
        }
    }
}

/// Where an editor's command is: the person's, on the PATH or where installers put it; in a Flatpak, out on the device.
fn command_on(computer: &Computer, device: Option<&Device>, cli: &str) -> Option<String> {
    if let Some(device) = device {
        return device.place_of(cli);
    }
    let none = Copies {
        bundled: None,
        kept: None,
    };
    let looking = Looking {
        computer,
        dirs: None,
        is_executable: &is_executable,
        fits: &|_| true,
        scripts: true,
    };
    locate(cli, none, &looking).map(|located| located.command)
}

/// What looks on the disk, off the threads that answer the person; nothing where it broke.
async fn off<T: Default + Send + 'static>(look: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(look).await.unwrap_or_default()
}

impl Editors for EditorsHere {
    fn found(&self) -> BoxFuture<'static, Vec<Editor>> {
        let (computer, device) = (self.computer.clone(), self.device.clone());
        Box::pin(off(move || {
            found(&computer, Path::exists, |cli| {
                command_on(&computer, device.as_deref(), cli)
            })
        }))
    }

    fn open(&self, editor: String, at: OpenAt) -> BoxFuture<'static, bool> {
        let (computer, spawner) = (self.computer.clone(), self.spawner.clone());
        let device = self.device.clone();
        Box::pin(async move {
            let system = computer.system;
            let steps = off(move || {
                let device = device.as_deref();
                let steps = steps(system, &editor, &at, |cli| {
                    command_on(&computer, device, cli)
                });
                let there = |step| match device {
                    Some(device) => out_there(step, |arg| device.path(arg)),
                    None => step,
                };
                steps.into_iter().map(there).collect::<Vec<_>>()
            })
            .await;
            let mut opened = false;
            for step in steps {
                opened = match step {
                    Step::Ends(command, args) => {
                        took(spawner.as_ref(), Command::new(command).args(args)).await
                    }
                    Step::Stays(command, args) => off(move || start(system, &command, &args)).await,
                };
                if !opened {
                    break;
                }
            }
            opened
        })
    }
}

#[cfg(test)]
mod tests {
    use althar_agents::system::Variables;
    use serde_json::{Value, json};

    use super::*;

    const VECTORS: &str = include_str!("../tests/vectors/editors.json");

    fn on(system: System) -> Computer {
        Computer {
            system,
            arch: "arm64".to_owned(),
            musl: false,
            env: Variables::default(),
            home: "/Users/me".to_owned(),
        }
    }

    fn system_of(name: &Value) -> System {
        match name.as_str() {
            Some("darwin") => System::MacOs,
            Some("win32") => System::Windows,
            _ => System::Linux,
        }
    }

    fn at(folder: &str, file: Option<&str>, line: Option<f64>) -> OpenAt {
        OpenAt {
            folder: folder.to_owned(),
            file: file.map(str::to_owned),
            line,
        }
    }

    /// What the TypeScript says of each case (apps/runtime/compare/editorVectors.test.ts).
    #[test]
    fn are_found_and_told_a_file_as_the_typescript_does() {
        let vectors: Value = serde_json::from_str(VECTORS).expect("the vectors");
        let mut seen = 0;
        for vector in vectors.as_array().expect("a list") {
            let input = &vector["input"];
            let text = |key: &str| input[key].as_str().unwrap_or_default().to_owned();
            let answer = match input["kind"].as_str().unwrap_or_default() {
                "found" => {
                    let has = |name: &str| {
                        let all = input["has"].as_array().expect("what is there");
                        all.iter().any(|there| there.as_str() == Some(name))
                    };
                    let computer = on(system_of(&input["system"]));
                    let found = found(
                        &computer,
                        // A Mac's paths, joined on Windows with its own slash.
                        |path| has(&path.to_string_lossy().replace('\\', "/")),
                        |cli| has(cli).then(|| cli.to_owned()),
                    );
                    let said = |editor: Editor| json!({ "id": editor.id, "name": editor.name });
                    Value::from_iter(found.into_iter().map(said))
                }
                "opened" => {
                    let line = input["line"].as_f64();
                    let place = at(&text("folder"), input["file"].as_str(), line);
                    let steps = steps(System::Linux, &text("editor"), &place, |cli| {
                        Some(format!("/usr/bin/{cli}"))
                    });
                    let said = |step: Step| match step {
                        Step::Ends(command, args) => json!([command, args]),
                        Step::Stays(command, args) => json!([command, args]),
                    };
                    Value::from_iter(steps.into_iter().map(said))
                }
                "link" => {
                    let line = input["line"].as_f64().expect("a line");
                    json!(file_link(&text("scheme"), &text("path"), line))
                }
                other => panic!("no case {other}"),
            };
            assert_eq!(answer, vector["output"], "{vector}");
            seen += 1;
        }
        assert!(seen > 30, "{seen} cases");
    }

    fn ends(command: &'static str, args: &[&str]) -> Step {
        Step::Ends(command, args.iter().map(|arg| (*arg).to_owned()).collect())
    }

    fn stays(command: &str, args: &[&str]) -> Step {
        let args = args.iter().map(|arg| (*arg).to_owned()).collect();
        Step::Stays(command.to_owned(), args)
    }

    #[test]
    fn open_on_a_mac_by_their_app_and_at_a_line_by_a_link() {
        let steps = |editor: &str, file, line| {
            steps(System::MacOs, editor, &at("/w", file, line), |_| None)
        };
        let folder = ends("open", &["-a", "Visual Studio Code", "/w"]);
        assert_eq!(steps("vscode", None, None), [folder]);
        assert_eq!(
            steps("zed", Some("/w/a b.ts"), Some(12.0)),
            [
                ends("open", &["-a", "Zed", "/w"]),
                ends("open", &["zed://file/w/a%20b.ts:12"]),
            ]
        );
        assert_eq!(
            steps("xcode", Some("/w/a.swift"), Some(12.0)),
            [
                ends("open", &["-a", "Xcode", "/w"]),
                ends("open", &["-a", "Xcode", "/w/a.swift"]),
            ]
        );
        assert_eq!(
            steps("finder", Some("/w/a.ts"), None),
            [ends("open", &["-R", "/w/a.ts"])]
        );
        assert_eq!(
            steps("app", Some("/w/a.pdf"), None),
            [ends("open", &["/w/a.pdf"])]
        );
        assert_eq!(steps("emacs", None, None), []);
    }

    #[test]
    fn open_out_on_the_device_where_a_flatpak_can_not_see_them() {
        let path = |path: &str| path.replace("/run/flatpak/doc", "/run/user/1000/doc");
        let place = at(
            "/run/flatpak/doc/w",
            Some("/run/flatpak/doc/w/a.ts"),
            Some(3.0),
        );
        let steps = |editor: &str| {
            let steps = steps(System::Linux, editor, &place, |cli| {
                Some(format!("/usr/bin/{cli}"))
            });
            (steps.into_iter().map(|step| out_there(step, path))).collect::<Vec<_>>()
        };
        let there = |args: &[&str]| stays("flatpak-spawn", args);
        let folder = "/run/user/1000/doc/w";
        assert_eq!(
            steps("vscode"),
            [
                there(&["--host", "/usr/bin/code", folder]),
                there(&["--host", "/usr/bin/code", "-g", &format!("{folder}/a.ts:3")]),
            ]
        );
        assert_eq!(steps("files"), [there(&["--host", "xdg-open", folder])]);
        assert!(commands().any(|command| command == "code"));
    }

    #[test]
    fn open_on_windows_by_their_command_and_in_explorer() {
        let code = r"C:\VS Code\bin\code.cmd";
        let steps = |editor: &str, file| {
            let place = at(r"C:\w", file, Some(12.0));
            steps(System::Windows, editor, &place, |cli| {
                (cli == "code").then(|| code.to_owned())
            })
        };
        assert_eq!(
            steps("vscode", Some(r"C:\w\a.ts")),
            [
                stays(code, &[r"C:\w"]),
                stays(code, &["-g", r"C:\w\a.ts:12"]),
            ]
        );
        assert_eq!(steps("zed", None), []);
        assert_eq!(steps("xcode", None), []);
        assert_eq!(steps("explorer", None), [stays("explorer.exe", &[r"C:\w"])]);
        assert_eq!(
            steps("explorer", Some(r"C:\w\a.ts")),
            [stays("explorer.exe", &[r"/select,C:\w\a.ts"])]
        );
    }

    #[test]
    fn are_run_through_windows_shell_only_with_what_quotes_hold() {
        let line = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
            shell_line(r"C:\x y\code.cmd", &args)
        };
        assert_eq!(
            line(&["-g", r"C:\a&b\c.ts:1"]).as_deref(),
            Some(r#""C:\x y\code.cmd" "-g" "C:\a&b\c.ts:1""#)
        );
        assert_eq!(line(&[r#"C:\a "b""#]), None);
        assert_eq!(line(&["%PATH%"]), None);
        assert!(is_script(System::Windows, r"C:\x\code.CMD"));
        assert!(!is_script(System::Windows, r"C:\x\zed.exe"));
        assert!(!is_script(System::Linux, "/usr/bin/code.cmd"));
        assert!(!start(
            System::Windows,
            r"C:\x\code.cmd",
            &["%PATH%".to_owned()]
        ));
    }

    #[test]
    fn say_a_command_that_will_not_start() {
        let nowhere = "/nowhere/althar-no-such-editor";
        assert!(!start(System::Linux, nowhere, &["/w".to_owned()]));
    }
}
