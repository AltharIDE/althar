//! The person's MCP servers as the window marks them (`shared/calls/mcpServers.ts`): the brand of the host or tracker a
//! server is for, by the name its config gives it, where the name says (github, github-mcp, linear-server). Any other
//! server gets the plug.

use crate::shared::words::Brand;

const BRANDS: [(&str, Brand); 7] = [
    ("github", Brand::GitHub),
    ("gitlab", Brand::GitLab),
    ("linear", Brand::Linear),
    ("jira", Brand::Jira),
    ("confluence", Brand::Confluence),
    ("atlassian", Brand::Atlassian),
    ("bitbucket", Brand::Bitbucket),
];

pub fn server_brand(server: &str) -> Option<Brand> {
    let lowered = server.to_lowercase();
    BRANDS
        .iter()
        .find(|(name, _)| lowered.contains(name))
        .map(|(_, brand)| *brand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_a_server_by_the_host_or_tracker_its_name_says() {
        assert_eq!(server_brand("github"), Some(Brand::GitHub));
        assert_eq!(server_brand("Linear-Server"), Some(Brand::Linear));
        assert_eq!(server_brand("my-bitbucket-mcp"), Some(Brand::Bitbucket));
        assert_eq!(server_brand("filesystem"), None);
    }
}
