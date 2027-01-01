//! How somebody gets from one place to another: [`SideNav`], [`Tabs`], [`NavBar`] and [`Footer`].

use crate::actions::{Button, ButtonVariant, Press, Size};
use crate::brand::BRAND;
use crate::icon::Icon;
use crate::markup::{given, words};
use maud::{Html, Output, ToHtml, html_lazy};

/// A place that somebody can go to.
#[derive(Clone, Copy, Debug, Default)]
pub struct Link<'a> {
    /// What it is called.
    pub label: &'a str,
    /// Its address.
    pub href: &'a str,
}

/// One area of the app, in a [`SideNav`].
#[derive(Clone, Copy, Debug)]
pub struct SideNavItem<'a> {
    /// The icon before its name.
    pub icon: Icon,
    /// What it is called.
    pub label: &'a str,
    /// Its address.
    pub href: &'a str,
    /// How many things wait there. None of them shows as nothing.
    pub count: u64,
}

impl<'a> SideNavItem<'a> {
    /// An area in which nothing is counted.
    pub fn new(icon: Icon, label: &'a str, href: &'a str) -> Self {
        Self {
            icon,
            label,
            href,
            count: 0,
        }
    }
}

/// The areas of the app: a column that is always there on a wide screen, and behind a button on one
/// that is narrower than 1024 pixels.
///
/// The browser opens and closes it by itself, also with Escape and with a click beside it. The browser
/// program adds the rest of what a dialog does while it is open: the focus moves in and stays in, and
/// goes back to the button afterwards. It also closes it when somebody follows a link in it.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Icon, SideNav, SideNavItem};
/// html! {
///     (SideNav {
///         items: &[
///             SideNavItem::new(Icon::Calendar, "Schedule", "/schedule"),
///             SideNavItem { count: 4, ..SideNavItem::new(Icon::FlaskConical, "Results", "/results") },
///         ],
///         active: "/results",
///         label: "Main navigation",
///         menu_label: "Menu",
///         close_label: "Close menu",
///         ..SideNav::default()
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Debug, Default)]
pub struct SideNav<'a> {
    /// The areas, from top to bottom.
    pub items: &'a [SideNavItem<'a>],
    /// The address of the area that is open.
    pub active: &'a str,
    /// What a screen reader calls it. A page has more than one navigation, and this is its main one.
    pub label: &'a str,
    /// What stands on the button that opens it.
    pub menu_label: &'a str,
    /// What stands on the button that closes it.
    pub close_label: &'a str,
    /// What stands at its lower end, such as who is signed in.
    pub footer: Option<Html>,
    /// Its id, which is `navigation` when there is none.
    pub id: &'a str,
    /// A class of the page, for its place.
    pub class: &'a str,
}

impl ToHtml for SideNav<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let id = given(self.id).unwrap_or("navigation");
        // This one stands on the page itself, so it has an outline.
        let toggle = Button {
            variant: ButtonVariant::Secondary,
            ..switch(Icon::Menu, self.menu_label, Press::Menu(id))
        };
        let close = switch(Icon::X, self.close_label, Press::CloseMenu(id));
        output.push(html_lazy! {
            div class={ "or-side-nav" @if !self.class.is_empty() { " " (self.class) } } {
                (toggle.placed(" or-side-nav__toggle"))
                nav class="or-side-nav__panel" id=(id) popover data-modal tabindex="-1"
                    aria-label=[given(self.label)] {
                    div class="or-side-nav__brand" {
                        span class="or-side-nav__logo" role="img" aria-label=(BRAND) {}
                        (close.placed(" or-side-nav__close"))
                    }
                    ul class="or-side-nav__list" {
                        @for item in self.items {
                            @let active = item.href == self.active;
                            li {
                                a .or-side-nav__link .or-side-nav__link--active[active] href=(item.href)
                                    aria-current=[active.then_some("page")] {
                                    (item.icon.drawn(17, "or-side-nav__icon"))
                                    span class="or-side-nav__label" { (item.label) }
                                    @if item.count > 0 {
                                        span class="or-side-nav__badge" { (item.count) }
                                    }
                                }
                            }
                        }
                    }
                    @if let Some(footer) = &self.footer {
                        div class="or-side-nav__footer" { (footer) }
                    }
                }
            }
        });
    }
}

/// The small button that opens or closes a menu, quiet where it stands inside the menu or a bar.
fn switch<'a>(icon: Icon, label: &'a str, press: Press<'a>) -> Button<'a> {
    Button {
        label,
        icon: Some(icon),
        variant: ButtonVariant::Ghost,
        size: Size::Small,
        press,
        ..Button::default()
    }
}

/// One of the sections that [`Tabs`] lead to.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tab<'a> {
    /// Its id among the others.
    pub id: &'a str,
    /// What it is called, in one or two words.
    pub label: &'a str,
    /// Its address: the page with this section open.
    pub href: &'a str,
    /// An icon before its name.
    pub icon: Option<Icon>,
    /// A count or a word after its name.
    pub hint: &'a str,
    /// Whether it cannot be opened.
    pub disabled: bool,
}

/// The sections of one thing, of which one is open.
///
/// Every tab is a link to the same page with another section, so it can be kept, sent to somebody and
/// opened in another window. The browser program makes one stop of the whole row for the Tab key and
/// moves through it with the arrow keys, Home and End. A row that is too long scrolls sideways, because
/// two rows of tabs do not read as one.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Tab, Tabs};
/// html! {
///     (Tabs {
///         label: "Record sections",
///         tabs: &[
///             Tab { id: "summary", label: "Summary", href: "/patients/12", ..Tab::default() },
///             Tab { id: "results", label: "Results", href: "/patients/12?tab=results", hint: "4", ..Tab::default() },
///         ],
///         selected: "results",
///         panel: html! { p { "7.4 mmol/L" } },
///         ..Tabs::default()
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Debug, Default)]
pub struct Tabs<'a> {
    /// What the sections belong to, for a screen reader.
    pub label: &'a str,
    /// The sections, in the order of the row.
    pub tabs: &'a [Tab<'a>],
    /// The id of the one that is open. Without one it is the first that can be opened.
    pub selected: &'a str,
    /// What is in it.
    pub panel: Html,
    /// Its id, which is `tabs` when there is none. The ids of tabs and panel begin with it.
    pub id: &'a str,
}

impl ToHtml for Tabs<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let id = given(self.id).unwrap_or("tabs");
        let named = self.tabs.iter().find(|tab| tab.id == self.selected);
        let selected = named.or_else(|| self.tabs.iter().find(|tab| !tab.disabled));
        let selected = selected.map(|tab| tab.id);
        output.push(html_lazy! {
            div class="or-tabs" id=(id) {
                div class="or-tabs__strip" {
                    div class="or-tabs__list" role="tablist" aria-label=[given(self.label)] {
                        @for tab in self.tabs {
                            @let active = selected == Some(tab.id);
                            a .or-tabs__tab .or-tabs__tab--active[active]
                                id={ (id) "-tab-" (tab.id) } role="tab" aria-selected=(active)
                                href=[(!tab.disabled).then_some(tab.href)]
                                aria-disabled=[tab.disabled.then_some("true")]
                                aria-controls=[active.then(|| format!("{id}-panel-{}", tab.id))] {
                                @if let Some(icon) = tab.icon { (icon.drawn(17, "or-tabs__icon")) }
                                span class="or-tabs__label" { (tab.label) }
                                @if let Some(hint) = given(tab.hint) {
                                    span class="or-tabs__hint" { (hint) }
                                }
                            }
                        }
                    }
                }
                @if let Some(selected) = selected {
                    div class="or-tabs__panel" id={ (id) "-panel-" (selected) } role="tabpanel"
                        aria-labelledby={ (id) "-tab-" (selected) } tabindex="0" {
                        (self.panel)
                    }
                }
            }
        });
    }
}

words! {
    /// The paper of a [`NavBar`].
    BandTone {
        /// The page itself.
        #[default]
        Bone "bone",
        /// A dark band.
        Espresso "espresso",
    }
}

/// The bar at the top of a public page. Below 768 pixels its sections and its buttons wait behind a
/// menu button, which the browser opens and closes by itself.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Button, Link, NavBar, Press, Size};
/// html! {
///     (NavBar {
///         home: "/",
///         home_label: "openrunic home",
///         links: &[
///             Link { label: "Product", href: "/product" },
///             Link { label: "Docs", href: "/docs" },
///         ],
///         active: "/docs",
///         label: "Sections",
///         menu_label: "Menu",
///         actions: Some(html! {
///             (Button { label: "Sign in", size: Size::Small, press: Press::Open("/sign-in"), ..Button::default() })
///         }),
///         ..NavBar::default()
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Debug, Default)]
pub struct NavBar<'a> {
    /// The sections, from left to right.
    pub links: &'a [Link<'a>],
    /// The address of the section that is open.
    pub active: &'a str,
    /// Where the logo leads. Without an address it is only a picture.
    pub home: &'a str,
    /// What a screen reader calls that link.
    pub home_label: &'a str,
    /// What a screen reader calls the sections.
    pub label: &'a str,
    /// What stands on the button that opens the menu.
    pub menu_label: &'a str,
    /// Its paper.
    pub tone: BandTone,
    /// The buttons at its end, one of them primary, or inverse on espresso.
    pub actions: Option<Html>,
    /// The id of the menu, which is `menu` when there is none.
    pub id: &'a str,
}

impl ToHtml for NavBar<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let id = given(self.id).unwrap_or("menu");
        output.push(html_lazy! {
            header class={ "or-nav-bar or-nav-bar--" (self.tone.word()) } {
                @if let Some(home) = given(self.home) {
                    a class="or-nav-bar__home" href=(home) aria-label=[given(self.home_label)] {
                        span class="or-nav-bar__logo" aria-hidden="true" {}
                    }
                } @else {
                    span class="or-nav-bar__home" aria-hidden="true" {
                        span class="or-nav-bar__logo" {}
                    }
                }
                (Button {
                    // The stylesheet shows this one while the menu is open, and the other one while not.
                    icon_after: Some(Icon::X),
                    ..switch(Icon::Menu, self.menu_label, Press::Menu(id))
                }.placed(" or-nav-bar__toggle"))
                div class="or-nav-bar__panel" id=(id) popover {
                    @if !self.links.is_empty() {
                        nav class="or-nav-bar__nav" aria-label=[given(self.label)] {
                            ul class="or-nav-bar__list" {
                                @for link in self.links {
                                    @let active = link.href == self.active;
                                    li {
                                        a .or-nav-bar__link .or-nav-bar__link--active[active]
                                            href=(link.href) aria-current=[active.then_some("page")] {
                                            span class="or-nav-bar__link-label" { (link.label) }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    @if let Some(actions) = &self.actions {
                        div class="or-nav-bar__actions" { (actions) }
                    }
                }
            }
        });
    }
}

/// One of the columns of a [`Footer`].
#[derive(Clone, Copy, Debug, Default)]
pub struct FooterColumn<'a> {
    /// What its links have in common.
    pub title: &'a str,
    /// The links, from top to bottom.
    pub links: &'a [Link<'a>],
}

/// The dark band at the end of a public page.
///
/// It is the one place where Yosemite Crew, the sibling project, may be named: next to openrunic, and
/// never as one mark with it.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Footer, FooterColumn, Link};
/// html! {
///     (Footer {
///         note: "The open-source operating system for human health.",
///         columns: &[FooterColumn {
///             title: "Docs",
///             links: &[Link { label: "Quick start", href: "/docs/quick-start" }],
///         }],
///         sibling_note: Some(html! { "AGPL-3.0" }),
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Debug, Default)]
pub struct Footer<'a> {
    /// The columns, from left to right.
    pub columns: &'a [FooterColumn<'a>],
    /// One line below the logo.
    pub note: &'a str,
    /// The last line: the licence, the sibling project.
    pub sibling_note: Option<Html>,
}

impl ToHtml for Footer<'_> {
    fn append_html_to(&self, output: &mut Output) {
        output.push(html_lazy! {
            footer class="or-footer" {
                div class="or-footer__inner" {
                    div class="or-footer__brand" {
                        span class="or-footer__logo" role="img" aria-label=(BRAND) {}
                        @if let Some(note) = given(self.note) {
                            p class="or-small or-footer__note" { (note) }
                        }
                    }
                    div class="or-footer__columns" {
                        @for column in self.columns {
                            nav class="or-footer__column" aria-label=(column.title) {
                                p class="or-overline or-footer__column-title" { (column.title) }
                                ul class="or-footer__links" {
                                    @for link in column.links {
                                        li {
                                            a class="or-footer__link" href=(link.href) { (link.label) }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                @if let Some(note) = &self.sibling_note {
                    div class="or-footer__sibling" { (note) }
                }
            }
        });
    }
}
