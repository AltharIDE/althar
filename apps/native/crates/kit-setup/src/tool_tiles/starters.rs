//! `starters.ts`: the servers people add most, offered where there are none yet; each fills the Add form in.

use althar_kit::foundations::Brand;

use super::tools::{ServerStarter, StarterWay};

/// The servers often added, in the order they are offered.
pub fn server_starters() -> Vec<ServerStarter> {
    let one = |name: &'static str, way, runs: &'static str, brand| ServerStarter {
        name: name.into(),
        way,
        runs: runs.into(),
        brand,
    };
    vec![
        one(
            "github",
            StarterWay::Address,
            "https://api.githubcopilot.com/mcp/",
            Some(Brand::GitHub),
        ),
        one(
            "linear",
            StarterWay::Address,
            "https://mcp.linear.app/mcp",
            Some(Brand::Linear),
        ),
        one(
            "figma",
            StarterWay::Address,
            "https://mcp.figma.com/mcp",
            None,
        ),
        one(
            "notion",
            StarterWay::Address,
            "https://mcp.notion.com/mcp",
            None,
        ),
        one(
            "playwright",
            StarterWay::Command,
            "npx @playwright/mcp@latest",
            None,
        ),
    ]
}
