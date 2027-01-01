//! The tools a worker installs for a project, from makers that are the test's own.

#![cfg(target_os = "linux")]

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use althar_rt_host::worker::Out;
use althar_rt_host::worker::tools::{Gets, Got, Platform, install_tools, satisfies};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use flate2::Compression;
use flate2::write::GzEncoder;
use futures_util::future::BoxFuture;
use ring::digest::{SHA256, SHA512, digest};
use serde_json::json;
use tar::{Builder, EntryType, Header};

const HERE: Platform = Platform {
    is_arm: false,
    musl: false,
    avx2: true,
};

/// What each address holds.
#[derive(Default)]
struct Makers(HashMap<String, Vec<u8>>, Mutex<Vec<String>>);

impl Gets for Makers {
    fn get<'a>(
        &'a self,
        url: &'a str,
        _: Option<&'static str>,
        _: usize,
    ) -> BoxFuture<'a, Result<Got, String>> {
        self.1.lock().unwrap().push(url.to_owned());
        let held = self.0.get(url).cloned();
        Box::pin(async move {
            Ok(Got {
                status: if held.is_some() { 200 } else { 404 },
                length: None,
                body: held.unwrap_or_default(),
            })
        })
    }

    fn sent_on<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Result<Option<String>, String>> {
        let to = self.0.get(url);
        let to = to.map(|to| String::from_utf8(to.clone()).unwrap());
        Box::pin(async move { Ok(to) })
    }
}

enum Entry<'a> {
    Program(&'a str),
    Text(&'a str, &'a str),
    Link(&'a str, &'a str),
}

fn packed(entries: &[Entry<'_>]) -> Vec<u8> {
    let mut tar = Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for entry in entries {
        let mut header = Header::new_ustar();
        header.set_mode(0o755);
        // Written as it is: the makers' own tools would refuse some of these.
        let mut add = |name: &str, kind, text: &str| {
            header.set_entry_type(kind);
            header.set_size(text.len() as u64);
            header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
            header.set_cksum();
            tar.append(&header, text.as_bytes()).unwrap();
        };
        match entry {
            Entry::Program(name) => add(name, EntryType::Regular, "#!/bin/sh\n"),
            Entry::Text(name, text) => add(name, EntryType::Regular, text),
            Entry::Link(name, to) => {
                header.as_old_mut().linkname[..to.len()].copy_from_slice(to.as_bytes());
                header.set_entry_type(EntryType::Symlink);
                header.set_size(0);
                header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
                header.set_cksum();
                tar.append(&header, &[][..]).unwrap();
            }
        }
    }
    tar.into_inner().unwrap().finish().unwrap()
}

fn sum(bytes: &[u8]) -> String {
    let sum = digest(&SHA256, bytes);
    sum.as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Installs these from `makers`: what was said, and why one wasn't.
async fn installed(root: &Path, makers: &Makers, specs: &[&str]) -> (String, Option<String>) {
    let said = Arc::new(Mutex::new(String::new()));
    let hears = Arc::clone(&said);
    let out = Out::new(move |text| hears.lock().unwrap().push_str(text));
    let specs: Vec<String> = specs.iter().map(|spec| (*spec).to_owned()).collect();
    let done = install_tools(root, &specs, HERE, makers, &out).await;
    let said = said.lock().unwrap().replace(root.to_str().unwrap(), "");
    (said, done.err().map(|error| error.message))
}

fn npm(makers: &mut Makers, name: &str, versions: &[(&str, &[u8])]) {
    let versions: serde_json::Map<String, serde_json::Value> = versions
        .iter()
        .map(|(version, bytes)| {
            let url = format!("https://registry.example/{name}-{version}.tgz");
            makers.0.insert(url.clone(), bytes.to_vec());
            let sum = STANDARD.encode(digest(&SHA512, bytes));
            let dist = json!({ "tarball": url, "integrity": format!("sha512-{sum}") });
            ((*version).to_owned(), json!({ "dist": dist }))
        })
        .collect();
    let document = json!({ "dist-tags": { "latest": "1.0.0" }, "versions": versions });
    let url = format!("https://registry.npmjs.org/{name}");
    makers.0.insert(url, document.to_string().into_bytes());
}

#[tokio::test]
async fn each_comes_from_its_maker_and_is_used_again_without_it() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    let mut makers = Makers::default();
    let bun = packed(&[
        Entry::Text("package/package.json", "{}"),
        Entry::Program("package/bin/bun"),
    ]);
    let versions = [
        ("1.0.0", &bun[..]),
        ("1.3.9", &bun),
        ("1.3.10", &bun),
        ("1.4.0-beta.1", &bun),
    ];
    npm(&mut makers, "@oven/bun-linux-x64", &versions);
    let manifest =
        r#"{"bin":{"pnpm":"bin/pnpm.cjs","pnpx":"./bin/pnpx.cjs","Bad":"x","out":"../x"}}"#;
    let pnpm = packed(&[
        Entry::Text("package/package.json", manifest),
        Entry::Program("package/bin/pnpm.cjs"),
    ]);
    npm(&mut makers, "pnpm", &[("1.0.0", &pnpm)]);
    let index = json!([
        { "version": "v25.1.0", "lts": false },
        { "version": "v24.9.0", "lts": "Krypton" },
        { "version": "v24.10.0", "lts": "Krypton" },
    ]);
    let dist = "https://nodejs.org/dist";
    makers
        .0
        .insert(format!("{dist}/index.json"), index.to_string().into_bytes());
    let node = packed(&[
        Entry::Program("node-v24.10.0-linux-x64/bin/node"),
        Entry::Program("node-v24.10.0-linux-x64/lib/npm-cli.js"),
        Entry::Link("node-v24.10.0-linux-x64/bin/npm", "../lib/npm-cli.js"),
        Entry::Link("node-v24.10.0-linux-x64/bin/out", "../../../../etc/passwd"),
        Entry::Link("node-v24.10.0-linux-x64/bin/passwd", "/etc/passwd"),
        Entry::Program("node-v24.10.0-linux-x64/../../escaped"),
    ]);
    let file = "node-v24.10.0-linux-x64.tar.gz";
    makers.0.insert(
        format!("{dist}/v24.10.0/SHASUMS256.txt"),
        format!("{}  other.tar.gz\n{}  {file}\n", "0".repeat(64), sum(&node)).into_bytes(),
    );
    makers.0.insert(format!("{dist}/v24.10.0/{file}"), node);
    let uv = packed(&[
        Entry::Program("uv-x86_64-unknown-linux-gnu/uv"),
        Entry::Program("uv-x86_64-unknown-linux-gnu/uvx"),
    ]);
    let releases = "https://github.com/astral-sh/uv/releases";
    makers.0.insert(
        format!("{releases}/latest"),
        format!("{releases}/tag/0.10.2").into_bytes(),
    );
    let at = format!("{releases}/download/0.10.2/uv-x86_64-unknown-linux-gnu.tar.gz");
    makers.0.insert(
        format!("{at}.sha256"),
        format!("{} *uv", sum(&uv)).into_bytes(),
    );
    makers.0.insert(at, uv);

    let (said, failed) = installed(
        &root,
        &makers,
        &["bun@1.3", "pnpm@latest", "node@24", "uv@latest"],
    )
    .await;
    assert_eq!(failed, None);
    assert_eq!(
        said,
        "Installed Bun 1.3.10.\npath\t/bun/1.3.10/bin\nInstalled pnpm 1.0.0.\npath\t/pnpm/1.0.0/bin\nInstalled Node 24.10.0.\npath\t/node/24.10.0/bin\nInstalled uv 0.10.2.\npath\t/uv/0.10.2/bin\n"
    );
    let bun = root.join("bun/1.3.10");
    assert_eq!(
        fs::read_link(bun.join("bin/bunx")).unwrap(),
        Path::new("bun")
    );
    assert!(!bun.join("package.json").exists());
    let pnpm = root.join("pnpm/1.0.0");
    for (program, file) in [("pnpm", "pnpm.cjs"), ("pnpx", "pnpx.cjs")] {
        let script = fs::read_to_string(pnpm.join("bin").join(program)).unwrap();
        let runs = pnpm.join("package/bin").join(file);
        let expected = format!("#!/bin/sh\nexec node '{}' \"$@\"\n", runs.display());
        assert_eq!(script, expected);
    }
    assert_eq!(fs::read_dir(pnpm.join("bin")).unwrap().count(), 2);
    let node = root.join("node/24.10.0");
    assert!(node.join("bin/npm").exists());
    // Nothing leads, or goes, out of its folder.
    for gone in [
        "node/24.10.0/bin/out",
        "node/24.10.0/bin/passwd",
        "node/escaped",
        "escaped",
    ] {
        assert!(fs::symlink_metadata(root.join(gone)).is_err(), "{gone}");
    }
    assert!(root.join("uv/0.10.2/bin/uvx").exists());

    // Again, with no network.
    let none = Makers::default();
    let (said, failed) = installed(&root, &none, &["bun@1", "node@v24.10.0", "uv@0.10"]).await;
    assert_eq!(failed, None);
    assert_eq!(
        said,
        "path\t/bun/1.3.10/bin\npath\t/node/24.10.0/bin\npath\t/uv/0.10.2/bin\n"
    );
    assert!(none.1.lock().unwrap().is_empty());
}

#[tokio::test]
async fn one_that_isnt_what_its_maker_says_stops_the_rest_and_leaves_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    let mut makers = Makers::default();
    npm(&mut makers, "pnpm", &[("1.0.0", b"as its maker has it")]);
    makers.0.insert(
        "https://registry.example/pnpm-1.0.0.tgz".to_owned(),
        b"another".to_vec(),
    );
    let (said, failed) = installed(&root, &makers, &["pnpm@1", "uv@1.0.0"]).await;
    assert_eq!(said, "");
    assert_eq!(
        failed.unwrap(),
        "Couldn’t install pnpm 1: The download of pnpm 1.0.0 didn’t match its digest."
    );
    assert_eq!(fs::read_dir(root.join("pnpm")).unwrap().count(), 0);
    let (_, failed) = installed(&root, &makers, &["pnpm@2"]).await;
    assert_eq!(
        failed.unwrap(),
        "Couldn’t install pnpm 2: No 2 of pnpm on npm."
    );
    let (_, failed) = installed(&root, &makers, &["uv@1.0.0"]).await;
    assert_eq!(
        failed.unwrap(),
        "Couldn’t install uv 1.0.0: github.com answered with HTTP 404."
    );
    for spec in ["deno@1", "@1", "bun", "bun@", "bun@-1", "bun@1 2"] {
        let (_, failed) = installed(&root, &makers, &[spec]).await;
        assert_eq!(
            failed.unwrap(),
            format!("{spec} isn’t a tool a worker installs.")
        );
    }
}

#[test]
fn a_version_is_what_was_asked_by_its_whole_parts() {
    assert!(
        satisfies("24", "24.1.0") && satisfies("v24.1.0", "24.1.0") && satisfies("1.3", "1.3.5")
    );
    assert!(!satisfies("2", "24.1.0") && !satisfies("24.1.0", "24.1") && !satisfies("", "24.1.0"));
}
