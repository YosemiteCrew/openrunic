//! The band at the end of every page.

use std::fs;
use std::path::Path;

use openrunic_app_core::testing::Role;

use crate::support::{EVERY_PAGE, at};

const PROJECT: &str = "https://github.com/YosemiteCrew/openrunic";

#[tokio::test]
async fn every_page_ends_with_what_the_software_is_not() {
    for address in EVERY_PAGE {
        let visitor = at(address).await;
        let closing = visitor.find(Role::ContentInfo);
        let (not_a_device, licence) = if address.starts_with("/es") {
            (
                "openrunic es software de código abierto, no un dispositivo médico certificado.",
                "Con licencia AGPL-3.0-only.",
            )
        } else {
            (
                "openrunic is open-source software, not a certified medical device.",
                "Licensed under AGPL-3.0-only.",
            )
        };
        closing.says(not_a_device);
        closing.says(licence);
    }
}

#[tokio::test]
async fn it_has_three_groups_of_links_with_a_name_each() {
    let visitor = at("/en").await;
    let closing = visitor.find(Role::ContentInfo);
    let groups: Vec<_> = closing
        .all(Role::Navigation)
        .iter()
        .map(|group| {
            let links: Vec<_> = group
                .all(Role::Link)
                .iter()
                .map(|link| {
                    let address = link.attribute("href").unwrap();
                    (
                        link.name(),
                        address.strip_prefix(PROJECT).unwrap().to_owned(),
                    )
                })
                .collect();
            (group.name(), links)
        })
        .collect();
    let expected = [
        (
            "Project",
            [
                ("Source", ""),
                ("Documentation", "/wiki"),
                ("Architecture", "/wiki/Architecture-Overview"),
                ("Roadmap", "/wiki/Roadmap"),
            ],
        ),
        (
            "Contribute",
            [
                ("Contributing guide", "/blob/dev/CONTRIBUTING.md"),
                (
                    "Good first issues",
                    "/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22",
                ),
                ("Discussions", "/discussions"),
                ("Code of conduct", "/blob/dev/CODE_OF_CONDUCT.md"),
            ],
        ),
        (
            "Governance",
            [
                ("Licence: AGPL-3.0-only", "/blob/dev/LICENSE"),
                ("Regulatory posture", "/blob/dev/docs/compliance.md"),
                ("Security policy", "/blob/dev/SECURITY.md"),
                ("Architecture decisions", "/tree/dev/docs/adr"),
            ],
        ),
    ]
    .map(|(name, links)| {
        let links: Vec<_> = links
            .into_iter()
            .map(|(name, path)| (name.to_owned(), path.to_owned()))
            .collect();
        (name.to_owned(), links)
    });
    assert_eq!(groups, expected);
}

/// The headings of a file as GitHub writes them in an address: small letters, no punctuation, a hyphen for a space.
fn headings(file: &Path) -> Vec<String> {
    let text = fs::read_to_string(file).unwrap();
    let headings = text.lines().filter(|line| line.starts_with('#'));
    headings
        .map(|line| {
            let heading = line.trim_start_matches('#').trim().to_lowercase();
            let is_left_out = |sign: char| !sign.is_alphanumeric() && !" -".contains(sign);
            heading.replace(is_left_out, "").replace(' ', "-")
        })
        .collect()
}

#[tokio::test]
async fn whatever_leads_away_leads_to_the_project_and_to_files_that_it_has() {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for address in EVERY_PAGE {
        let visitor = at(address).await;
        for link in visitor.all(Role::Link) {
            let href = link.attribute("href").unwrap();
            if href.starts_with('/') || href.starts_with('#') {
                continue;
            }
            let path = href.strip_prefix(PROJECT);
            let path = path.filter(|path| path.is_empty() || path.starts_with('/'));
            let path = path.unwrap_or_else(|| panic!("{address}: {href}"));
            let file = path.strip_prefix("/blob/dev/");
            if let Some(file) = file.or(path.strip_prefix("/tree/dev/")) {
                let (file, heading) = file.split_once('#').unwrap_or((file, ""));
                let file = repository.join(file);
                assert!(file.exists(), "{address}: {href}");
                // Under another name the link would open the file at its top.
                let is_there = heading.is_empty() || headings(&file).iter().any(|it| it == heading);
                assert!(is_there, "{address}: {href}");
            }
        }
    }
}
