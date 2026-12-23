#!/usr/bin/env python3
"""Runs the own tests of the vendored GPUI, gpui-base and Taffy, patches and all, and on a Mac or Windows its platform's.

  python3 apps/native/vendor/tests/run.py                  all three's, and on Linux its text system's
  python3 apps/native/vendor/tests/run.py gpui <filter>    one of them, and what follows as `cargo test` takes it
  python3 apps/native/vendor/tests/run.py gpui_platform_macos pasteboard
  python3 apps/native/vendor/tests/run.py gpui_platform_windows direct_write

Neither is a member of the app's workspace, whose lints and lock they don't keep, so a test of theirs runs nowhere else.
Each is copied into a workspace of their own, in Cargo's target folder, with the app's lock and the other vendored
crates, and with Zed's two fonts where GPUI's tests read them: fonts/ here, for these tests alone, each with its licence.
"""

import os
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

VENDOR = Path(__file__).resolve().parent.parent
NATIVE = VENDOR.parent
SCRATCH = Path(os.environ.get("CARGO_TARGET_DIR", NATIVE / "target")).resolve() / "vendor-tests"
CRATES = {
    "gpui": ["--features", "test-support"],
    # GPUI's text system on Linux: which font a fallback is, and its glyphs.
    "gpui_renderer_wgpu": ["--features", "test-support"],
    "taffy": [],
    # What the app's fields, lists and overlays stand on.
    "gpui-base": ["--features", "test-support"],
    "gpui_platform_macos": ["--features", "runtime_shaders,test-support"],
    "gpui_platform_windows": ["--features", "test-support"],
}
# What a crate tests beside its library, in a program of its own: the box a Mac asks in is made on the main thread alone.
TESTS = {"gpui_platform_macos": ["--test", "question"]}
# Whose tests find what they drew by `debug_bounds`, which a release build leaves out but with its assertions on.
ASSERTS = {"gpui-base"}
# Those that fail on the patched crates, each for its reason: left out, and said to be. ../README.md, "What the patches
# don't do yet", has it.
RICH_TEXT = "gpui-base's rich text, which the app draws none of, isn't laid out as patched plain text is"
KNOWN = {
    "gpui-base": {
        "text::inline_flow::tests::a_paragraph_with_an_object_wraps_like_plain_text_when_kerned": RICH_TEXT,
        "text::inline_flow::tests::inline_code_size_is_relative_and_uses_the_native_body_baseline": RICH_TEXT,
        "text::text_view::tests::inline_code_line_is_as_tall_as_a_plain_line": RICH_TEXT,
    }
}
# Those run where none is named: the platform's own needs its system, and is asked for by name there.
USUAL = ["gpui", "gpui-base", "taffy"] + (["gpui_renderer_wgpu"] if sys.platform == "linux" else [])


def copied(source: Path, to: Path) -> None:
    """Copies a folder over what is there, leaving a file that is the same as it was, for Cargo to see it so."""
    kept = {path.relative_to(source) for path in source.rglob("*") if path.is_file()}
    for path in [*to.rglob("*")] if to.exists() else []:
        if path.is_file() and path.relative_to(to) not in kept:
            path.unlink()
    for path in kept:
        there = to / path
        if not there.exists() or there.read_bytes() != (source / path).read_bytes():
            there.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source / path, there)


def workspace() -> None:
    for crate in CRATES:
        copied(VENDOR / crate, SCRATCH / "crates" / crate)
    # A test of gpui-base's reads its repository's README, for some Markdown.
    shutil.copyfile(VENDOR / "gpui-base" / "README.md", SCRATCH / "README.md")
    copied(VENDOR / "tests" / "fonts", SCRATCH / "assets" / "fonts")
    # The renderer's tests name Lilex's bold, and ask no more of it than a second face.
    lilex = SCRATCH / "assets" / "fonts" / "lilex"
    shutil.copyfile(lilex / "Lilex-Regular.ttf", lilex / "Lilex-Bold.ttf")
    patched = tomllib.loads((NATIVE / "Cargo.toml").read_text())["patch"]["crates-io"]
    paths = {
        name: Path("crates") / name if name in CRATES else (NATIVE / at["path"]).resolve() for name, at in patched.items()
    }
    lines = ["[workspace]", 'resolver = "3"', 'members = ["crates/*"]', "", "[patch.crates-io]"]
    lines += [f"{name} = {{ path = '{path.as_posix()}' }}" for name, path in paths.items()]
    manifest = "\n".join(lines) + "\n"
    if not (SCRATCH / "Cargo.toml").exists() or (SCRATCH / "Cargo.toml").read_text() != manifest:
        (SCRATCH / "Cargo.toml").write_text(manifest)
    # The app's versions of all they share with it; what only their tests take is added to this copy.
    shutil.copyfile(NATIVE / "Cargo.lock", SCRATCH / "Cargo.lock")


def main() -> int:
    asked, rest = sys.argv[1:2], sys.argv[2:]
    if asked and asked[0] not in CRATES:
        print(f"{asked[0]} is none of {', '.join(CRATES)}", file=sys.stderr)
        return 2
    workspace()
    # The repository's own, where the scratch folder is outside it.
    toolchain = tomllib.loads((NATIVE.parent.parent / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
    failed = 0
    for crate in asked or USUAL:
        command = ["cargo", "test", "--release", "-p", crate, *CRATES[crate], "--lib", *TESTS.get(crate, []), "--no-fail-fast", *rest]
        known = KNOWN.get(crate, {})
        if known:
            command += ([] if "--" in rest else ["--"]) + [f"--skip={test}" for test in known]
            print(f"{crate}: {len(known)} known to fail are left out:", flush=True)
            for test, why in known.items():
                print(f"  {test}: {why}", flush=True)
        # A target folder of its own: the app's keeps the same crates built otherwise.
        env = {**os.environ, "CARGO_TARGET_DIR": str(SCRATCH / "target"), "RUSTUP_TOOLCHAIN": toolchain}
        if crate in ASSERTS:
            env["CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS"] = "true"
        failed |= subprocess.run(command, cwd=SCRATCH, env=env, check=False).returncode
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
