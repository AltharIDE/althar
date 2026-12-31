//! A run's folder reached from the workspace (files.test.ts, runs.test.ts, taskFolders.test.ts): its files, refs brought into it, its
//! changes since a commit, and its branch pushed.

use tonic::Code;

use super::*;
use crate::runs::files::{Bundle, Ref, contents_of};
use crate::runs::process::{Asks, Push};

async fn open() -> (Home, Call, Process) {
    let home = Home::new();
    let mut call = home.connected().await;
    let process = home.opened(&mut call).await;
    (home, call, process)
}

#[tokio::test(start_paused = true)]
async fn files_are_read_whole_or_in_part_one_after_another() {
    let (_home, mut call, process) = open().await;
    let whole = process.read_file("src/a.rs", "");
    let part = process.read_part("big.bin", 10, 4, "");
    let answers = async {
        for data in [b"whole".as_slice(), b"part"] {
            let asked = hears!(call, FileRequest);
            let is_part = asked.part.is_some();
            call.send(says::Payload::FileResult(wire::AgentFileResult {
                file: asked.file.clone(),
                size: u32::try_from(data.len()).unwrap(),
                sha256: sha(data),
                total: if is_part { 100 } else { 0 },
                version: if is_part {
                    "v1".to_owned()
                } else {
                    String::new()
                },
                ..Default::default()
            }));
            let file = asked.file;
            let data = data.to_vec();
            call.send(says::Payload::FileChunk(wire::AgentFileChunk {
                file,
                data,
            }));
        }
        let asked = hears!(call, FileRequest);
        call.send(says::Payload::FileResult(wire::AgentFileResult {
            file: asked.file,
            unavailable: true,
            ..Default::default()
        }));
    };
    let gone = async {
        settles().await;
        process.read_part("none", 0, 4, "").await
    };
    let (whole, part, gone, ()) = tokio::join!(whole, part, gone, answers);
    assert_eq!(whole.unwrap().bytes, b"whole");
    let part = part.unwrap().unwrap();
    assert_eq!(
        (part.bytes.as_slice(), part.total, part.version.as_str()),
        (b"part".as_slice(), 100, "v1")
    );
    assert_eq!(gone.unwrap(), None);
    assert!(process.read_file("../a", "").await.is_err());
    assert!(process.read_file("a", &folder()).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn a_read_let_go_of_is_answered_all_the_same_and_a_wrong_checksum_ends_the_stream() {
    let (_home, mut call, process) = open().await;
    let asked = tokio::select! {
        biased;
        _ = process.read_file("a", "") => unreachable!(),
        asked = call.until(|frame| matches!(frame, said::Payload::FileRequest(_))) => asked,
    };
    let said::Payload::FileRequest(asked) = asked else {
        unreachable!()
    };
    let answer = |file, sha256| {
        says::Payload::FileResult(wire::AgentFileResult {
            file,
            sha256,
            ..Default::default()
        })
    };
    call.send(answer(asked.file, sha(b"")));
    let reads = process.read_file("b", "");
    let answers = async {
        let asked = hears!(call, FileRequest);
        call.send(answer(asked.file, sha(b"other")));
    };
    let (read, ()) = tokio::join!(reads, answers);
    assert!(read.is_err());
    call.fails(
        Code::InvalidArgument,
        "The worker returned the wrong file checksum.",
    )
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_folder_is_listed_a_file_put_and_refs_brought() {
    let (_home, mut call, process) = open().await;
    let lists = process.list_files("canvases", "");
    let answers = async {
        let file = hears!(call, FileList).file;
        call.send(says::Payload::FileListing(wire::AgentFileListing {
            file,
            files: vec![wire::AgentListedFile {
                path: "a/b.json".to_owned(),
                size: 3,
            }],
            ..Default::default()
        }));
    };
    let (listed, ()) = tokio::join!(lists, answers);
    assert_eq!(listed.unwrap()[0].path, "a/b.json");
    assert!(
        process
            .write_file("src/a.rs", Bytes::new(), "")
            .await
            .is_err()
    );
    // As large as one may be: more frames than wait at once, each in its turn.
    let puts = process.write_file(".althar/a.json", vec![1; 4 * 1024 * 1024].into(), "");
    let answers = async {
        let asked = hears!(call, FilePut);
        let mut came = 0;
        while came < asked.size as usize {
            came += hears!(call, FilePutChunk).data.len();
        }
        call.send(says::Payload::FilePutResult(wire::AgentFileResult {
            file: asked.file,
            ..Default::default()
        }));
    };
    let (put, ()) = tokio::join!(puts, answers);
    put.unwrap();
    let refs = || {
        vec![Ref {
            name: "refs/remotes/origin/main".to_owned(),
            commit: commit('a'),
        }]
    };
    let bundle = |size| Bundle {
        size,
        sha256: sha(b"bundle").try_into().unwrap(),
        contents: contents_of(Bytes::from_static(b"bundle")),
    };
    let brings = process.bring_refs(refs(), bundle(6), "");
    let answers = async {
        let asked = hears!(call, RefsPut);
        assert_eq!(hears!(call, RefsChunk).data, b"bundle");
        call.send(says::Payload::RefsResult(wire::AgentRefsResult {
            file: asked.file,
            unavailable: true,
            problem: "It has no such commit.".to_owned(),
        }));
    };
    let (brought, ()) = tokio::join!(brings, answers);
    assert_eq!(brought.unwrap_err().message, "It has no such commit.");
    let short = process.bring_refs(refs(), bundle(7), "").await;
    assert_eq!(
        short.unwrap_err().message,
        "The worker couldn’t take the refs."
    );
}

fn asks() -> Asks {
    Asks {
        base_tree: commit('b'),
        base_head: commit('a'),
        ..Default::default()
    }
}

#[tokio::test(start_paused = true)]
async fn its_changes_come_as_a_patch_new_commits_and_what_is_staged() {
    let (_home, mut call, process) = open().await;
    let asked = Asks {
        index: true,
        holds: vec![commit('9'), "no".to_owned()],
        ..asks()
    };
    let reads = process.read_patch(asked);
    let answers = async {
        let asked = hears!(call, Snapshot);
        assert!(asked.capture_index && asked.patch_from_head && asked.holds == [commit('9')]);
        let run_id = asked.run_id;
        call.send(says::Payload::Snapshot(wire::AgentSnapshotResult {
            run_id: run_id.clone(),
            tree: commit('c'),
            head: commit('d'),
            size: 5,
            sha256: sha(b"patch"),
            commits_size: 7,
            commits_sha256: sha(b"commits"),
            patch_from_head: true,
            index: Some(wire::AgentSnapshotIndex {
                tree: commit('e'),
                size: 6,
                sha256: sha(b"staged"),
            }),
            ..Default::default()
        }));
        let bytes = |data: &[u8]| wire::AgentRunBytes {
            run_id: run_id.clone(),
            data: data.to_vec(),
        };
        call.send(says::Payload::Patch(bytes(b"patch")));
        call.send(says::Payload::Commits(bytes(b"commits")));
        call.send(says::Payload::IndexPatch(bytes(b"staged")));
    };
    let (patch, ()) = tokio::join!(reads, answers);
    let patch = patch.unwrap();
    assert_eq!((patch.head, patch.from_head), (commit('d'), true));
    assert_eq!(patch.patch.read().unwrap(), b"patch");
    assert_eq!(patch.commits.read().unwrap(), b"commits");
    let (tree, staged) = patch.index.unwrap();
    assert_eq!(
        (tree, staged.read().unwrap()),
        (commit('e'), b"staged".to_vec())
    );
}

#[tokio::test(start_paused = true)]
async fn changes_it_cant_read_are_said_and_ones_not_as_said_end_the_stream() {
    let (_home, mut call, process) = open().await;
    let answers = |call: &Call, run_id: String, change: fn(&mut wire::AgentSnapshotResult)| {
        let mut result = wire::AgentSnapshotResult {
            run_id,
            tree: commit('c'),
            head: commit('a'),
            size: 5,
            sha256: sha(b"patch"),
            commits_sha256: sha(b""),
            ..Default::default()
        };
        change(&mut result);
        call.send(says::Payload::Snapshot(result));
    };
    let refuses = async {
        let run_id = hears!(call, Snapshot).run_id;
        answers(&call, run_id, |result| {
            result.unavailable = true;
            result.problem = "Its disk is full.".to_owned();
        });
    };
    let (patch, ()) = tokio::join!(process.read_patch(asks()), refuses);
    assert_eq!(patch.unwrap_err().message, "Its disk is full.");
    let damaged = async {
        let run_id = hears!(call, Snapshot).run_id;
        answers(&call, run_id.clone(), |_| {});
        let data = b"other".to_vec();
        call.send(says::Payload::Patch(wire::AgentRunBytes { run_id, data }));
    };
    let (patch, ()) = tokio::join!(process.read_patch(asks()), damaged);
    let why = "The worker returned the wrong folder transfer digest.";
    assert_eq!(patch.unwrap_err().message, why);
    call.fails(Code::InvalidArgument, why).await;
    let (_home, mut call, process) = open().await;
    let commits = async {
        let run_id = hears!(call, Snapshot).run_id;
        answers(&call, run_id, |result| result.commits_size = 1);
    };
    let (patch, ()) = tokio::join!(process.read_patch(asks()), commits);
    assert!(patch.is_err());
    let why = "The worker sent invalid folder transfer metadata.";
    call.fails(Code::InvalidArgument, why).await;
    let (_home, call, process) = open().await;
    let why = "The worker did not return its folder changes.";
    let late = async {
        for sequence in 1..1_000 {
            tokio::time::sleep(Duration::from_secs(5)).await;
            call.beats(sequence);
        }
    };
    tokio::select! {
        patch = process.read_patch(asks()) => assert_eq!(patch.unwrap_err().message, why),
        () = late => {}
    }
}

#[tokio::test(start_paused = true)]
async fn its_branch_is_pushed_from_it_or_gits_words_say_why_not() {
    let (_home, mut call, process) = open().await;
    let push = || Push {
        folder_id: String::new(),
        url: "https://host/a.git".to_owned(),
        header: None,
        commit: commit('a'),
        branch: "althar/a".to_owned(),
        lease: Some(String::new()),
    };
    for (pushed, problem) in [(true, ""), (false, "! [rejected] stale info")] {
        let answers = async {
            let asked = hears!(call, BranchPush);
            assert!(asked.leased && asked.lease.is_empty());
            call.send(says::Payload::BranchPushed(wire::AgentBranchPushed {
                run_id: asked.run_id,
                push_id: asked.push_id,
                pushed,
                problem: problem.to_owned(),
            }));
        };
        let (went, ()) = tokio::join!(process.push_branch(push()), answers);
        assert_eq!(
            went.err().map(|refused| refused.message),
            (!pushed).then(|| problem.to_owned())
        );
    }
    let with_sign_in = Push {
        url: "https://me:it@host/a.git".to_owned(),
        ..push()
    };
    assert!(process.push_branch(with_sign_in).await.is_err());
    let option = Push {
        branch: "--mirror".to_owned(),
        ..push()
    };
    assert!(process.push_branch(option).await.is_err());
}
