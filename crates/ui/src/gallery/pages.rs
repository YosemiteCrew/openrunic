//! The pages of the gallery: one that lists everything, and one for each story.

use crate::stories::{Component, Ground, Room, Story, components};
use maud::{DOCTYPE, Html, html};
use openrunic_ui::{FOLDER, Logo, files, stylesheet};
use std::borrow::Cow;

/// Something that can be opened.
pub struct Page {
    /// Its address, seen from the first page.
    pub address: String,
    pub content_type: &'static str,
    pub bytes: Cow<'static, [u8]>,
}

/// Every page and every file, the first page first. They name each other without saying where they all
/// are, so the gallery works at any address.
pub fn pages() -> Vec<Page> {
    let components = components();
    let styles = stylesheet(include_str!("gallery.css"));
    let folder = FOLDER.trim_start_matches('/');
    let href = format!("{folder}{}", styles.name);
    let page = |address, body: Html| {
        // The components write addresses for a server that has its files at the top. And what waits
        // for the browser program is hidden until that has loaded; here it is shown as it looks then.
        let body = body
            .into_string()
            .replace(FOLDER, folder)
            .replace(" hidden>", ">");
        Page {
            address,
            content_type: "text/html; charset=utf-8",
            bytes: Cow::Owned(body.into_bytes()),
        }
    };
    let mut pages = vec![page(
        "index.html".to_owned(),
        first_page(&components, &href),
    )];
    for component in &components {
        for story in &component.stories {
            pages.push(page(
                address(component, story),
                story_page(component, story, &href),
            ));
        }
    }
    pages.extend(files().cloned().chain([styles]).map(|file| Page {
        address: format!("{folder}{}", file.name),
        content_type: file.content_type,
        bytes: file.bytes,
    }));
    pages
}

/// Where a story is, such as `forms-checkbox--with-hint.html`.
fn address(component: &Component, story: &Story) -> String {
    let story = story.name.replace(' ', "-");
    format!("{}-{}--{story}.html", component.group, component.name).to_lowercase()
}

fn document(title: &str, styles: &str, class: &str, body: Html) -> Html {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (title) }
                link rel="stylesheet" href=(styles);
            }
            body class=(class) { (body) }
        }
    }
}

/// A story and nothing else.
fn story_page(component: &Component, story: &Story, styles: &str) -> Html {
    let ground = match story.ground {
        Ground::Bone => "gallery-ground",
        Ground::Espresso => "gallery-ground gallery-ground--espresso",
    };
    let room = match story.room {
        Room::Some => " gallery-ground--padded",
        Room::Middle => " gallery-ground--centred",
        Room::All | Room::Phone => "",
    };
    let title = format!("{}: {}", component.name, story.name);
    document(
        &title,
        styles,
        &format!("{ground}{room}"),
        story.body.clone(),
    )
}

/// The list of all stories, with room beside it for the one that somebody chooses.
///
/// A test finds every story here: each has one link, which says `Component: Story`.
fn first_page(components: &[Component], styles: &str) -> Html {
    let shown_first = components.iter().find_map(|component| {
        let story = component.stories.first()?;
        Some(address(component, story))
    });
    let list = html! {
        @for group in components.chunk_by(|one, next| one.group == next.group) {
            section class="gallery__group" {
                @if let Some(first) = group.first() {
                    h2 class="or-overline gallery-quiet" { (first.group) }
                }
                @for component in group {
                    details class="gallery__component" open {
                        summary class="or-h3" { (component.name) }
                        p class="or-small gallery-quiet" { (component.about) }
                        ul {
                            @for story in &component.stories { li { (link(component, story)) } }
                        }
                    }
                }
            }
        }
    };
    let body = html! {
        header class="gallery__header" {
            (Logo::default())
            h1 class="or-h2" { "The design system" }
            p class="or-small" {
                "Every component in every state. The browser program is not here, so what it does is \
                 missing: arrow keys in tabs, Escape in a dialog, closing a message. Pull the corner of \
                 the page on the right to see what somebody with a phone sees."
            }
        }
        nav class="gallery__list" aria-label="Components" { (list) }
        main class="gallery__stage" {
            iframe class="gallery__story" name="story" title="The chosen story" src=[shown_first] {}
        }
    };
    document("openrunic design system", styles, "gallery", body)
}

fn link(component: &Component, story: &Story) -> Html {
    html! {
        a href=(address(component, story)) target="story" { (component.name) ": " (story.name) }
        @if story.room == Room::Phone { span class="or-caption gallery-quiet" { " for a phone" } }
        @if !story.about.is_empty() {
            p class="or-caption gallery-quiet" { (story.about) }
        }
    }
}
