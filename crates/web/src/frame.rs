//! What stands around every screen: the rail with the areas, the top bar, the breadcrumb and the heading, and the
//! command palette.

use maud::{Html, html};
use openrunic_api_core::DEMO_FACILITY;
use openrunic_app_core::{Form, Link, Page, PostForm, SIGN_OUT, Visit};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Badge, Button, ButtonVariant, Icon, SideNav, SideNavItem, Size, Tag};
use openrunic_web_assistant::beside;

use crate::navigation::{AREAS, Place, area, screen};
use crate::palette;

/// The id of the element with the screen in it.
pub(crate) const MAIN: &str = "main-content";

pub(crate) async fn around(visit: &Visit, page: Page) -> Page {
    let t = visit.t;
    let assistant = beside(visit, &screen(&visit.path)).await;
    let commands: Vec<_> = page.commands.iter().chain(&assistant.command).collect();
    let commands = (!commands.is_empty()).then(|| html! { @for some in commands { (some) } });
    let here = area(&visit.path);
    let areas = AREAS.each_ref();
    let areas = areas.map(|area| SideNavItem::new(area.icon, t.text(area.label), area.address));
    let body = html! {
        div class="or-app" {
            (SideNav {
                items: &areas,
                active: here.map_or("", |area| area.address),
                label: say!(t, "shell.mainNavigation"),
                menu_label: say!(t, "shell.menu"),
                close_label: say!(t, "shell.closeMenu"),
                class: "or-app__nav",
                ..SideNav::default()
            })
            div class="or-app__body" {
                (top_bar(visit, here, page.controls.as_ref(), &assistant.opener))
                main class="or-app__main" id=(MAIN) tabindex="-1" {
                    div class="or-app__page" {
                        (breadcrumb(t, &page.breadcrumb))
                        div class="or-app__header" {
                            div class="or-app__heading" {
                                h1 class="or-h2" { (page.title) }
                                @if !page.description.is_empty() {
                                    p class="or-body or-app__description" { (page.description) }
                                }
                            }
                            @if let Some(actions) = &page.actions {
                                div class="or-app__actions" { (actions) }
                            }
                        }
                        div class="or-app__content" { (page.body) }
                    }
                    @if let Some(rail) = &page.rail {
                        aside class="or-app__rail" aria-label=(say!(t, "shell.pageContext")) { (rail) }
                    }
                }
                (assistant.place)
            }
        }
        (palette::dialog(visit, commands.as_ref()))
    };
    let voice = visit
        .settings()
        .voice
        .iter()
        .map(|voice| voice.endpoint.clone());
    Page {
        body,
        connects: voice.chain(assistant.connects).collect(),
        ..page
    }
}

fn top_bar(visit: &Visit, here: Option<&Place>, controls: Option<&Html>, assistant: &Html) -> Html {
    let t = visit.t;
    let name = &visit.person.display_name;
    html! {
        header class="or-topbar" {
            div class="or-topbar__context" {
                @if let Some(area) = here { span class="or-topbar__area" { (t.text(area.label)) } }
                // Every page of a demonstration says that nobody on it is real, and says it in the same place. The
                // practice of an installation that is not one has a name of its own, which nobody makes up here.
                @if visit.settings().demonstration {
                    (Tag { label: DEMO_FACILITY, class: "or-topbar__facility", ..Tag::default() })
                    (Badge {
                        label: say!(t, "shell.demoData"),
                        icon: Some(Icon::FlaskConical),
                        ..Badge::default()
                    })
                }
            }
            div class="or-topbar__actions" {
                @if let Some(controls) = controls { (controls) }
                (assistant)
                (palette::button(visit))
                // A name by itself says nothing to somebody who cannot see where it stands.
                span class="or-topbar__user" {
                    span class="or-visually-hidden" { (say!(t, "shell.signedInAs", name = name)) }
                    span aria-hidden="true" { (name) }
                }
                (PostForm {
                    plain: true,
                    ..PostForm::new(t, &Form::new(&()).named("sign-out"), SIGN_OUT, html! {
                        (Button {
                            label: say!(t, "shell.signOut"),
                            variant: ButtonVariant::Ghost,
                            size: Size::Small,
                            ..Button::default()
                        })
                    })
                })
            }
        }
    }
}

/// Where the page belongs, from the area down. Its last entry is the page itself and leads nowhere.
fn breadcrumb(t: Language, links: &[Link]) -> Html {
    let Some((here, above)) = links.split_last() else {
        return Html::default();
    };
    html! {
        nav class="or-breadcrumb" aria-label=(say!(t, "shell.breadcrumb")) {
            ol class="or-breadcrumb__list" {
                @for link in above {
                    li class="or-breadcrumb__item" {
                        @if link.address.is_empty() {
                            span { (link.label) }
                        } @else {
                            a class="or-breadcrumb__link" href=(link.address) { (link.label) }
                        }
                        span class="or-breadcrumb__separator" aria-hidden="true" { "/" }
                    }
                }
                li class="or-breadcrumb__item" { span aria-current="page" { (here.label) } }
            }
        }
    }
}
