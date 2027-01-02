"""Vendors GPUI and the crates our patches reach, as crates.io published them, pruned, with patches/ applied.

  python3 apps/native/vendor/vendor.py            writes each crate's tree here, from its published files and patches/
  python3 apps/native/vendor/vendor.py --check    writes them to a scratch folder and fails where they differ from here
  python3 apps/native/vendor/vendor.py --git DIR  writes them to DIR as a git repository: the published trees as one
                                                  commit, then a commit per patch; change a crate there, commit, and
                                                  `git format-patch -N --zero-commit --no-signature -o <here>/patches
                                                  ':/As published'` into an empty patches/

Every tree is built in a scratch folder outside any repository, so the patches apply with `git am` as they were made,
and its files are then moved here. README.md says what each patch does and what is pruned, and why.
"""

import hashlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
PATCHES = HERE / "patches"

# Each crate: its name, the version pinned, the published file's SHA-256 (crates.io's checksum, as Cargo.lock had it),
# and what is pruned from it beyond what every crate loses. A target whose file is pruned leaves the manifest too.
CRATES = [
    (
        "gpui",
        "0.3.0",
        "92c8921628e3982138048a3f759d156040a440ca299c99977a8472e4c311035c",
        # The examples include Zed's own fonts from outside the crate, so they never built from it; one unit test
        # reads a picture among them (src/platform.rs).
        ["examples"],
        ["examples/image/exif-orientation-rotate-180.jpg"],
    ),
    (
        "gpui_renderer_wgpu",
        "0.3.0",
        "4e18c61ed6fc8c58788a14d847138a601f80e35298c7a51c03e5063624ab1a60",
        [],
        [],
    ),
    (
        "cosmic-text",
        "0.19.0",
        "be17b688510d934ce13f48a2beba700e11583e281e0fda99c22bb256a14eda73",
        # Its test fonts, screenshots and reference pictures (4.5 MB) are tracked with Git LFS upstream; its tests and
        # benches read them. The patch to it is run by GPUI's tests and the type sheet.
        ["fonts", "screenshots", "sample", "tests", "benches", "deny.toml", "ci.sh", "editor-test.sh", "editor.sh",
         "multiview.sh", "redoxer.sh", "rich-text.sh", "terminal.sh", "test.sh"],
        [],
    ),
    (
        "gpui-base",
        "1.0.0",
        "4c7a05a747520b5773fdb405b8b22aec17148831864905274dae850125d58783",
        [],
        [],
    ),
    (
        "gpui-component",
        "1.0.0",
        "9f7120d6584a1008974c4cd47085dc7e3a418db22dc499fa2fac062961300339",
        [],
        [],
    ),
    # The platforms' own layers, which a patch to `Font` and to windows reaches: CoreText's text system is
    # `gpui_platform_apple`'s (shared with iOS), a Mac's windows `gpui_platform_macos`'s, DirectWrite and Windows'
    # windows `gpui_platform_windows`'s.
    (
        "gpui_platform_apple",
        "0.3.0",
        "40c66e5c761edd470af0006b280667165bc660767e4baf1f426eed6315ee7c52",
        [],
        [],
    ),
    (
        "gpui_platform_macos",
        "0.3.0",
        "c824aeadb7d718d6407c7cb61912844a89e948085419446b641af737657d3afd",
        [],
        [],
    ),
    # X11's and Wayland's windows and clipboards.
    (
        "gpui_platform_linux",
        "0.3.0",
        "661f1ddbc3dd778f083f4bdffc931dfc13ad02c6d4c1b6b434c4b85dbcf12f51",
        [],
        [],
    ),
    (
        "gpui_platform_windows",
        "0.3.0",
        "95287a8a84146797f782a341fabb59650cb433cb24c5b02711406c3a5b30b700",
        [],
        [],
    ),
    # What draws Windows' windows: its shaders read the scene's records as `gpui` lays them out.
    (
        "gpui_renderer_d3d11",
        "0.3.0",
        "45d177a9bb51b2ce8ec40209b89bee463d9571e4cb6844546ee8455512e07447",
        [],
        [],
    ),
    (
        "taffy",
        "0.16.1",
        "0540afe6467b1fe9ac55f748212d517f3ae349e77c00aaafb3e57095576c2c8b",
        ["examples"],
        [],
    ),
    # What reads Markdown (kit-reads).
    (
        "markdown",
        "1.0.0",
        "a5cab8f2cadc416a82d2e783a1946388b31654d391d1c7d92cc1f03e295b1deb",
        [],
        [],
    ),
    # What a screen reader is told on Linux and on a Mac, from GPUI's tree.
    (
        "accesskit_atspi_common",
        "0.19.1",
        "023da0e5097f46df7092d5280b02efb9bbf8d93298daeced42652463e357d636",
        [],
        [],
    ),
    (
        "accesskit_macos",
        "0.26.3",
        "ce02dc63b43f0c9296af9ac946312a2dc8814427d7a64d2d600971dac55b6076",
        [],
        [],
    ),
]

# What crates.io adds to a published crate, and upstream's own tooling, which nothing here reads.
EVERY_CRATE = [".cargo-ok", ".cargo_vcs_info.json", "Cargo.lock", "Cargo.toml.orig", ".github", ".gitignore",
               ".gitattributes"]


def published(name: str, version: str, sha256: str) -> bytes:
    """The published `.crate`, from Cargo's cache if it's there, else from crates.io; checked against its checksum."""
    cached = sorted(Path.home().glob(f".cargo/registry/cache/*/{name}-{version}.crate"))
    if cached:
        data = cached[0].read_bytes()
    else:
        url = f"https://static.crates.io/crates/{name}/{name}-{version}.crate"
        with urllib.request.urlopen(url) as response:
            data = response.read()
    if hashlib.sha256(data).hexdigest() != sha256:
        sys.exit(f"{name} {version}: the published file isn't the one pinned")
    return data


def prune(tree: Path, drop: list[str], keep: list[str]) -> None:
    kept = {path: (tree / path).read_bytes() for path in keep}
    for path in EVERY_CRATE + drop:
        target = tree / path
        if target.is_dir():
            shutil.rmtree(target)
        elif target.exists():
            target.unlink()
    for path, data in kept.items():
        (tree / path).parent.mkdir(parents=True, exist_ok=True)
        (tree / path).write_bytes(data)
    # Targets whose files were pruned: `[[example]]`, `[[test]]` and `[[bench]]` tables, each up to the next table.
    manifest = tree / "Cargo.toml"
    lines = manifest.read_text().splitlines(keepends=True)
    out, table = [], []

    def flush() -> None:
        path = next((line.split("=", 1)[1].strip().strip('"') for line in table if line.startswith("path =")), None)
        if not (path and not (tree / path).exists()):
            out.extend(table)

    for line in lines:
        if line.startswith("["):
            flush()
            table = []
            if line.strip() in ("[[example]]", "[[test]]", "[[bench]]"):
                table = [line]
                continue
        (table if table else out).append(line)
    flush()
    manifest.write_text("".join(out))


def git(args: list[str], cwd: Path) -> None:
    subprocess.run(["git", *args], cwd=cwd, check=True, stdout=subprocess.DEVNULL)


def build(into: Path) -> None:
    """The published trees, pruned, as one commit in a repository at `into`, then each patch as a commit."""
    into.mkdir(parents=True, exist_ok=True)
    for name, version, sha256, drop, keep in CRATES:
        with tempfile.TemporaryDirectory() as scratch:
            crate = Path(scratch) / "crate.tar.gz"
            crate.write_bytes(published(name, version, sha256))
            with tarfile.open(crate) as archive:
                archive.extractall(scratch, filter="data")
            tree = Path(scratch) / f"{name}-{version}"
            prune(tree, drop, keep)
            shutil.move(tree, into / name)
    identity = ["-c", "user.name=vendor", "-c", "user.email=vendor@localhost", "-c", "commit.gpgsign=false"]
    git(["init", "-q"], into)
    git(["add", "-A"], into)
    git([*identity, "commit", "-q", "-m", "As published, pruned"], into)
    patches = sorted(PATCHES.glob("*.patch"))
    if patches:
        git([*identity, "am", "-q", "--keep-cr", *map(str, patches)], into)


def main() -> None:
    args = sys.argv[1:]
    if args[:1] == ["--git"] and len(args) == 2:
        build(Path(args[1]).resolve())
        return
    with tempfile.TemporaryDirectory() as scratch:
        built = Path(scratch) / "vendor"
        build(built)
        names = [name for name, *_ in CRATES]
        if args == ["--check"]:
            differ = [
                name for name in names
                if subprocess.run(["diff", "-rq", str(built / name), str(HERE / name)], stdout=sys.stderr).returncode
            ]
            if differ:
                sys.exit(f"Not what the published crates and patches/ make: {', '.join(differ)}. Run vendor.py.")
            print(f"{len(names)} crates are what the published crates and {len(list(PATCHES.glob('*.patch')))} "
                  "patches make")
            return
        if args:
            sys.exit(__doc__)
        for name in names:
            if (HERE / name).exists():
                shutil.rmtree(HERE / name)
            shutil.move(built / name, HERE / name)
            print(f"vendor/{name}")


if __name__ == "__main__":
    main()
