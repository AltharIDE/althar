//! What a canvas may be, how a look reads what it was asked, and what the person is told of a save that didn't go, held to the
//! TypeScript's (packages/runtime/tests/coordinator/canvases/canvasVectors.test.ts); its copies on the disk; and its files as
//! they are served for a picture. What each tool and each save does is held by the harness
//! (packages/runtime-conformance/scenarios/canvases.ts).

use std::fs;
use std::sync::{Arc, Mutex};

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::Product;
use althar_git::{GitFailed, GitFailure};
use althar_record::json::Json;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

use super::boards::{Boards, read_boards};
use super::files::{
    CopyFile, aside_for, canvases_in, entry_among, holds_only, read_copy, write_copy,
};
use super::git::Fault;
use super::kinds::{
    Manifest, is_copy_path, is_file_entry, is_name, is_reserved, kind_of, media_type_of, title_from,
};
use super::look::{Asked, Drawn, Draws, Taken, drawn_of, file_at, look, path_asked};
use super::safe;
use super::saves::{empty_for_pull_request, unknown_start};

fn file(path: &str, text: &str) -> CopyFile {
    CopyFile {
        path: path.to_owned(),
        bytes: text.as_bytes().to_vec(),
    }
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn boards_said(boards: Result<Boards, String>) -> Value {
    let boards = match boards {
        Ok(boards) => boards,
        Err(why) => return json!({ "ok": false, "why": why }),
    };
    let pages = boards.pages.iter().map(|page| {
        let boards = page.boards.iter().map(|board| {
            json!({ "name": board.name, "file": board.file, "width": board.width as i64, "height": board.height as i64 })
        });
        json!({ "name": page.name, "boards": boards.collect::<Vec<_>>() })
    });
    json!({ "ok": true, "boards": { "pages": pages.collect::<Vec<_>>() } })
}

fn drawn_said(drawn: Result<Drawn, String>) -> Value {
    match drawn {
        Err(why) => why.into(),
        Ok(drawn) => json!({
            "file": drawn.file,
            "width": drawn.width as i64,
            "height": drawn.height as i64,
            "fullPage": drawn.full_page,
            "board": drawn.board.map(|(page, name)| json!({ "page": page, "name": name })),
            "others": drawn.others,
        }),
    }
}

fn looked(input: &Value) -> Value {
    let files = input[0].as_array().unwrap().iter();
    let files: Vec<CopyFile> = files
        .map(|one| file(one[0].as_str().unwrap(), one[1].as_str().unwrap()))
        .collect();
    let asked = &input[2];
    let asked = Asked {
        page: text(&asked["page"]),
        board: text(&asked["board"]),
        file: text(&asked["file"]),
        width: asked["width"].as_f64(),
        height: asked["height"].as_f64(),
        full_page: asked["fullPage"] == true,
    };
    drawn_said(drawn_of(&files, input[1].as_str(), &asked))
}

fn fault(input: &Value) -> Fault {
    if let Some(words) = input["refused"].as_str() {
        return Fault::Refused(words.to_owned());
    }
    if let Some(reason) = input["host"].as_str() {
        let reason = match reason {
            "unauthorized" => Reason::Unauthorized,
            _ => Reason::Forbidden,
        };
        return Fault::Host(ConnectorFailed::new(Product::GitHub, reason, "No."));
    }
    let timed_out = input["timedOut"] == true;
    Fault::Git(GitFailed::from(GitFailure {
        stderr: text(&input["stderr"]).unwrap(),
        reason: text(&input["reason"]),
        timed_out: timed_out.then_some(std::time::Duration::from_secs(1)),
        ..GitFailure::default()
    }))
}

fn answered(of: &str, input: &Value) -> Value {
    let one = input.as_str().unwrap_or_default();
    let paths = |paths: &Value| -> Vec<CopyFile> {
        let paths = paths.as_array().unwrap().iter();
        paths
            .map(|path| path.as_str().unwrap())
            .map(|path| file(path, path))
            .collect()
    };
    match of {
        "name" => is_name(one).into(),
        "copy" => is_copy_path(one).into(),
        "path" => json!([
            kind_of(one),
            media_type_of(one),
            is_file_entry(one),
            is_reserved(one)
        ]),
        "safe" => safe(one).into(),
        "title" => title_from(one).into(),
        "entry" => json!(entry_among(&paths(&input[0]), input[1].as_str())),
        "manifest" => {
            let bytes = Manifest::of("b.md", &paths(input)).bytes();
            String::from_utf8(bytes).unwrap().into()
        }
        "boards" => {
            let there = |path: &str| ["a.html", "b.PNG"].contains(&path);
            boards_said(read_boards(one, there))
        }
        "look" => looked(input),
        "asked" => json!(path_asked(one, "s")),
        "at" => {
            let there = |path: &str| ["a.html", "deep/index.html"].contains(&path);
            json!(file_at(
                there,
                input[0].as_str().unwrap(),
                input[1].as_str()
            ))
        }
        "fault" => (fault(input))
            .said("ledger", "main", input["step"].as_str().unwrap())
            .into(),
        "empty" => json!([empty_for_pull_request(one), unknown_start(one)]),
        other => panic!("what is asked by {other}?"),
    }
}

#[test]
fn answers_as_the_typescript_does() {
    let cases = include_str!("../../tests/vectors/canvases.json");
    let cases: Vec<Value> = serde_json::from_str(cases).unwrap();
    assert!(cases.len() > 200);
    for case in &cases {
        let name = case["name"].as_str().unwrap();
        let of = name.split(' ').next().unwrap();
        assert_eq!(answered(of, &case["input"]), case["output"], "{name}");
    }
}

#[test]
fn a_copy_is_put_whole_told_from_an_edited_one_and_never_put_over_it() {
    let home = tempfile::tempdir().unwrap();
    let root = canvases_in(home.path()).unwrap();
    assert_eq!(fs::read_to_string(root.join(".gitignore")).unwrap(), "*\n");
    let files = [file("a.md", "A"), file("deep/b.md", "B")];
    let manifest = Manifest::of("a.md", &files);
    let flow = root.join("flow");
    write_copy(&flow, &files).unwrap();
    assert_eq!(read_copy(&flow).unwrap().unwrap(), files);
    assert!(holds_only(&flow, &manifest).unwrap());
    // Another version in its place leaves nothing of the one before.
    write_copy(&flow, &files[..1]).unwrap();
    assert_eq!(read_copy(&flow).unwrap().unwrap(), files[..1]);
    assert!(!holds_only(&flow, &manifest).unwrap());
    fs::write(flow.join("a.md"), "Edited").unwrap();
    assert!(!holds_only(&flow, &Manifest::of("a.md", &files[..1])).unwrap());
    // Nothing is left aside.
    let names = fs::read_dir(&root).unwrap();
    assert_eq!(names.count(), 2);
    let aside = |same: bool| aside_for(&root, "flow", 2, |_| same);
    assert_eq!(aside(false), ("flow@2".to_owned(), false));
    fs::create_dir(root.join("flow@2")).unwrap();
    assert_eq!(aside(true), ("flow@2".to_owned(), true));
    assert_eq!(aside(false), ("flow@2-2".to_owned(), false));
}

#[test]
fn a_copy_that_cannot_be_published_says_why() {
    let home = tempfile::tempdir().unwrap();
    let refused = |name: &str| read_copy(&home.path().join(name)).unwrap().unwrap_err();
    assert_eq!(refused("gone"), "There is nothing there yet.");
    fs::write(home.path().join("file"), "x").unwrap();
    assert!(refused("file").starts_with("It is not a folder of its own"));
    fs::create_dir_all(home.path().join("empty/deep")).unwrap();
    assert_eq!(refused("empty"), "It has no files in it.");
    fs::create_dir_all(home.path().join("big")).unwrap();
    let big = fs::File::create(home.path().join("big/film.mp4")).unwrap();
    big.set_len(50 * 1024 * 1024 + 1).unwrap();
    assert_eq!(
        refused("big"),
        "film.mp4 is 51 MB; a file can be at most 50 MB."
    );
    fs::create_dir_all(home.path().join("many")).unwrap();
    for one in 0..=2000 {
        fs::write(home.path().join(format!("many/{one}")), "").unwrap();
    }
    assert_eq!(
        refused("many"),
        "It holds more than 2,000 files; a version can hold at most that many."
    );
}

/// The app's window, which asks for the page as a browser does and keeps what it was told.
#[derive(Default)]
struct Window {
    shots: Mutex<Vec<Value>>,
    heard: Mutex<Vec<String>>,
}

impl Draws for Window {
    fn draw(&self, shot: Json) -> BoxFuture<'_, Result<Taken, String>> {
        Box::pin(async move {
            let shot: Value = serde_json::from_str(&shot.text()).unwrap();
            let url = shot["url"].as_str().unwrap().to_owned();
            self.shots.lock().unwrap().push(shot);
            let rest = url.strip_prefix("http://").unwrap();
            let (host, path) = rest.split_once('/').unwrap();
            let secret = path.split('/').next().unwrap();
            let asks = [
                ("GET", format!("/{path}")),
                ("GET", format!("/{secret}/")),
                ("GET", format!("/{secret}/.althar/tokens.css")),
                ("HEAD", format!("/{secret}/style.css")),
                ("POST", format!("/{path}")),
                ("GET", "/style.css".to_owned()),
            ];
            for (method, path) in asks {
                let mut socket = TcpStream::connect(host).await.unwrap();
                let request = format!(
                    "{method} {path} HTTP/1.1\r\nhost: {host}\r\nconnection: close\r\n\r\n"
                );
                socket.write_all(request.as_bytes()).await.unwrap();
                let mut answer = String::new();
                socket.read_to_string(&mut answer).await.unwrap();
                self.heard.lock().unwrap().push(answer);
            }
            Ok(Taken {
                png: "cGl4ZWxz".to_owned(),
                width: 390.0,
                height: 844.0,
            })
        })
    }
}

#[tokio::test]
async fn a_canvas_is_served_for_its_picture_alone_under_a_path_nobody_can_guess() {
    let window = Arc::new(Window::default());
    let files = vec![
        file("phone one.html", "<p>Pay</p>"),
        file("style.css", "p {}"),
    ];
    let drawn = Drawn {
        file: "phone one.html".to_owned(),
        width: 390.0,
        height: 844.0,
        full_page: false,
        board: None,
        others: None,
    };
    let entry = Some("phone one.html".to_owned());
    let taken = look(window.as_ref(), files, entry, &drawn).await.unwrap();
    assert_eq!(taken.png, "cGl4ZWxz");
    let shot = window.shots.lock().unwrap().remove(0);
    let url = shot["url"].as_str().unwrap().to_owned();
    assert!(url.ends_with("/phone%20one.html"), "{url}");
    assert_eq!(shot["canvas"], true);
    assert_eq!(shot["fit"], json!({ "width": 3840, "height": 8000 }));
    let heard = std::mem::take(&mut *window.heard.lock().unwrap());
    let [page, root, tokens, head, post, outside] = heard.as_slice() else {
        panic!("six were asked");
    };
    for page in [page, root] {
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        assert!(page.contains("content-type: text/html; charset=utf-8"));
        assert!(page.contains("cache-control: no-store"));
        assert!(page.ends_with("<p>Pay</p>"));
    }
    assert!(tokens.contains("prefers-color-scheme: dark"));
    assert!(head.contains("content-length: 4") && !head.contains("p {}"));
    for refused in [post, outside] {
        assert!(refused.starts_with("HTTP/1.1 404"), "{refused}");
    }
    // Nothing listens once it is taken.
    let host = url.strip_prefix("http://").unwrap().split('/').next();
    assert!(TcpStream::connect(host.unwrap()).await.is_err());
}
