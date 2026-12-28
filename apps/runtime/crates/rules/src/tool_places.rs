//! Where the tools a project installs with keep what they download, and the hosts they download it from: one list, so a
//! lead's sandbox lets each through (`reach`) and a tool to come is one entry more. What fails in a lead's sandbox is
//! rarely the install itself: it is a tool that downloads outside the task's folder or writes to a cache outside it.
//!
//! A cache is a folder of downloads, from the home folder, and never where the person keeps keys and sign-ins:
//! `~/.npm`, not `~/.npmrc`; `~/.cargo/registry`, not `~/.cargo/credentials`. It is shared with the person's own
//! installs, so a lead could leave something in it that a later install picks up: the trade made so that a task's folder
//! gets ready without anyone (ADR-023).

use serde::Serialize;

use crate::system::Platform;

/// What one tool downloads, and where to.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct ToolPlaces {
    /// What it is, for the reader of this list.
    pub name: &'static str,
    /// Files that say a project uses it, at the root of its repository or of the folder it is in: a lockfile, a manifest.
    pub files: &'static [&'static str],
    /// Packages that bring it, as a package.json names them.
    pub packages: &'static [&'static str],
    /// Where it keeps what it downloads on a Mac, from the home folder.
    pub mac_caches: &'static [&'static str],
    /// The same on Linux. The sandbox doesn't run on Windows.
    pub linux_caches: &'static [&'static str],
    /// The hosts it downloads from.
    pub hosts: &'static [&'static str],
}

/// The tools: package managers by the files that say a project is one of theirs, then those that download more as they
/// install, by the packages that bring them.
pub const TOOL_PLACES: [ToolPlaces; 13] = [
    ToolPlaces {
        name: "npm",
        files: &["package.json"],
        packages: &[],
        mac_caches: &[".npm"],
        linux_caches: &[".npm"],
        hosts: &["registry.npmjs.org"],
    },
    ToolPlaces {
        name: "Bun",
        files: &["bun.lock", "bun.lockb"],
        packages: &[],
        mac_caches: &[".bun/install/cache"],
        linux_caches: &[".bun/install/cache"],
        hosts: &[],
    },
    ToolPlaces {
        name: "pnpm",
        files: &["pnpm-lock.yaml"],
        packages: &[],
        mac_caches: &["Library/pnpm/store", "Library/Caches/pnpm"],
        linux_caches: &[".local/share/pnpm/store", ".cache/pnpm"],
        hosts: &[],
    },
    ToolPlaces {
        name: "Yarn",
        files: &["yarn.lock", ".yarnrc.yml"],
        packages: &[],
        mac_caches: &["Library/Caches/Yarn", ".yarn/berry/cache"],
        linux_caches: &[".cache/yarn", ".yarn/berry/cache"],
        hosts: &["registry.yarnpkg.com", "repo.yarnpkg.com"],
    },
    ToolPlaces {
        name: "pip and uv",
        files: &[
            "pyproject.toml",
            "requirements.txt",
            "uv.lock",
            "poetry.lock",
            "Pipfile",
            "setup.py",
        ],
        packages: &[],
        mac_caches: &["Library/Caches/pip", ".cache/uv", "Library/Caches/pypoetry"],
        linux_caches: &[".cache/pip", ".cache/uv", ".cache/pypoetry"],
        hosts: &["pypi.org", "files.pythonhosted.org"],
    },
    ToolPlaces {
        name: "Cargo",
        files: &["Cargo.toml"],
        packages: &[],
        mac_caches: &[".cargo/registry", ".cargo/git"],
        linux_caches: &[".cargo/registry", ".cargo/git"],
        hosts: &["crates.io", "index.crates.io", "static.crates.io"],
    },
    ToolPlaces {
        name: "Go",
        files: &["go.mod"],
        packages: &[],
        mac_caches: &["go/pkg/mod", "Library/Caches/go-build"],
        linux_caches: &["go/pkg/mod", ".cache/go-build"],
        hosts: &["proxy.golang.org", "sum.golang.org"],
    },
    ToolPlaces {
        name: "Ruby",
        files: &["Gemfile"],
        packages: &[],
        mac_caches: &[],
        linux_caches: &[],
        hosts: &["rubygems.org", "index.rubygems.org"],
    },
    ToolPlaces {
        name: "Playwright",
        files: &[],
        packages: &["@playwright/test", "playwright", "playwright-core"],
        mac_caches: &["Library/Caches/ms-playwright"],
        linux_caches: &[".cache/ms-playwright"],
        hosts: &[
            "cdn.playwright.dev",
            "playwright.download.prss.microsoft.com",
            "playwright.azureedge.net",
        ],
    },
    ToolPlaces {
        name: "Electron",
        files: &[],
        packages: &["electron"],
        mac_caches: &["Library/Caches/electron"],
        linux_caches: &[".cache/electron"],
        hosts: &[
            "github.com",
            "objects.githubusercontent.com",
            "release-assets.githubusercontent.com",
        ],
    },
    ToolPlaces {
        name: "Puppeteer",
        files: &[],
        packages: &["puppeteer"],
        mac_caches: &[".cache/puppeteer"],
        linux_caches: &[".cache/puppeteer"],
        hosts: &["storage.googleapis.com"],
    },
    ToolPlaces {
        name: "Cypress",
        files: &[],
        packages: &["cypress"],
        mac_caches: &["Library/Caches/Cypress"],
        linux_caches: &[".cache/Cypress"],
        hosts: &["download.cypress.io", "cdn.cypress.io"],
    },
    // Native addons build against Node's headers, which node-gyp downloads.
    ToolPlaces {
        name: "node-gyp",
        files: &[],
        packages: &[
            "node-gyp",
            "node-gyp-build",
            "node-addon-api",
            "better-sqlite3",
        ],
        mac_caches: &["Library/Caches/node-gyp"],
        linux_caches: &[".cache/node-gyp"],
        hosts: &["nodejs.org"],
    },
];

/// Where a tool keeps its downloads on a system, from the home folder as `~/…`; none where the sandbox doesn't run.
pub fn caches_of(tool: &ToolPlaces, platform: Platform) -> Vec<String> {
    let caches = match platform {
        Platform::MacOs => tool.mac_caches,
        Platform::Linux => tool.linux_caches,
        Platform::Windows => &[],
    };
    caches.iter().map(|folder| format!("~/{folder}")).collect()
}
