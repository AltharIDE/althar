//! Embeds the store's migrations: each `NNNN_name.sql` that `packages/persistence-sqlite/scripts/sql.ts` writes from the
//! TypeScript migrations, found by its name as the TypeScript store finds them, so nothing lists them here either.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let folder = manifest.join("../../../../packages/persistence-sqlite/sql");
    println!("cargo::rerun-if-changed={}", folder.display());
    println!("cargo::rerun-if-changed=build.rs");

    let folder = fs::canonicalize(&folder)
        .unwrap_or_else(|error| panic!("the migrations as SQL, {}: {error}", folder.display()));
    let mut names: Vec<String> = fs::read_dir(&folder)
        .unwrap_or_else(|error| panic!("reading {}: {error}", folder.display()))
        .map(|entry| {
            entry
                .expect("a migration's entry")
                .file_name()
                .into_string()
                .expect("a migration's name is UTF-8")
        })
        .filter(|name| name.ends_with(".sql"))
        .collect();
    names.sort();

    let mut out = String::from(
        "/// Each migration's key, `NNNN_name`, and its SQL, in the order of its number.\nstatic EMBEDDED: &[(&str, &str)] = &[\n",
    );
    for name in &names {
        let key = name.strip_suffix(".sql").expect("filtered by its suffix");
        let named = key.len() > 5
            && key.as_bytes()[..4].iter().all(u8::is_ascii_digit)
            && key.as_bytes()[4] == b'_'
            && key
                .bytes()
                .skip(5)
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
        assert!(
            named,
            "{name} in {} is not named as a migration: NNNN_name.sql",
            folder.display()
        );
        let path = folder.join(name);
        writeln!(
            out,
            "    ({key:?}, include_str!({:?})),",
            path.to_str().expect("the repository's path is UTF-8")
        )
        .expect("writing to a String");
    }
    out.push_str("];\n");
    let target =
        PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR")).join("migrations.rs");
    fs::write(&target, out).unwrap_or_else(|error| panic!("writing {}: {error}", target.display()));
}
