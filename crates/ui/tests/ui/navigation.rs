//! How somebody gets from one place to another.

use crate::support::{Shown, attributes, classes, shown};
use maud::{Html, html};
use openrunic_ui::{
    BandTone, Button, Footer, FooterColumn, Icon, Link, NavBar, Press, SideNav, SideNavItem, Tab,
    Tabs,
};

const AREAS: [SideNavItem; 3] = [
    SideNavItem {
        icon: Icon::Calendar,
        label: "Schedule",
        href: "/schedule",
        count: 0,
    },
    SideNavItem {
        icon: Icon::FlaskConical,
        label: "Results",
        href: "/results",
        count: 4,
    },
    SideNavItem {
        icon: Icon::Users,
        label: "Patients",
        href: "/patients",
        count: 0,
    },
];

const SIDE_NAV: SideNav = SideNav {
    items: &AREAS,
    active: "/results",
    label: "Main navigation",
    menu_label: "Menu",
    close_label: "Close menu",
    footer: None,
    id: "",
    class: "",
};

const LINKS: [Link; 2] = [
    Link {
        label: "Product",
        href: "/product",
    },
    Link {
        label: "Docs",
        href: "/docs",
    },
];

const NAV_BAR: NavBar = NavBar {
    links: &LINKS,
    active: "/docs",
    home: "/",
    home_label: "openrunic home",
    label: "Sections",
    menu_label: "Menu",
    tone: BandTone::Bone,
    actions: None,
    id: "",
};

fn sign_in() -> Html {
    html! { (Button { label: "Sign in", press: Press::Open("/sign-in"), ..Button::default() }) }
}

#[test]
fn a_navigation_leads_to_every_place_and_says_which_one_is_open() {
    // The two navigations, what they are called, and where they lead.
    for (navigation, label, places) in [
        (
            shown(SIDE_NAV),
            "Main navigation",
            &[
                ("Schedule", "/schedule"),
                ("Results4", "/results"),
                ("Patients", "/patients"),
            ][..],
        ),
        (
            shown(NAV_BAR),
            "Sections",
            &[("Product", "/product"), ("Docs", "/docs")],
        ),
    ] {
        assert_eq!(navigation.name("nav"), label);
        let links = navigation.all("nav ul > li > a");
        let links: Vec<_> = links
            .iter()
            .map(|link| (link.text().collect::<String>(), link.attr("href").unwrap()))
            .collect();
        let links: Vec<_> = links
            .iter()
            .map(|(label, href)| (&**label, *href))
            .collect();
        assert_eq!(links, places);
        let open = navigation.one("[aria-current=page]");
        assert_eq!(open.attr("href"), Some(places[1].1));
        assert!(classes(&open)[1].ends_with("__link--active"));
        assert_eq!(navigation.all("[class*='--active']").len(), 1);
    }
}

#[test]
fn on_a_place_that_is_not_in_the_navigation_none_of_them_is_open() {
    for navigation in [
        shown(SideNav {
            active: "/settings",
            ..SIDE_NAV
        }),
        shown(NavBar {
            active: "",
            ..NAV_BAR
        }),
    ] {
        assert!(!navigation.has("[aria-current], [class*='--active']"));
    }
}

#[test]
fn an_area_shows_how_much_waits_there_only_if_something_does() {
    let side_nav = shown(SIDE_NAV);
    assert_eq!(side_nav.texts(".or-side-nav__badge"), ["4"]);
    assert_eq!(
        side_nav.text("a[href='/results'] > .or-side-nav__badge"),
        "4"
    );
    assert_eq!(
        side_nav
            .all("a > svg.or-side-nav__icon[aria-hidden=true]")
            .len(),
        3
    );
    assert_eq!(
        SideNavItem::new(Icon::Users, "Patients", "/patients").count,
        0
    );
}

#[test]
fn a_menu_button_opens_what_it_says_it_opens() {
    // The navigation, the id of its panel, and that panel.
    for (navigation, id, panel) in [
        (shown(SIDE_NAV), "navigation", "nav.or-side-nav__panel"),
        (
            shown(SideNav {
                id: "areas",
                ..SIDE_NAV
            }),
            "areas",
            "nav.or-side-nav__panel",
        ),
        (shown(NAV_BAR), "menu", "div.or-nav-bar__panel"),
        (
            shown(NavBar {
                id: "sections",
                ..NAV_BAR
            }),
            "sections",
            "div.or-nav-bar__panel",
        ),
    ] {
        let toggle = "button[popovertarget]:not([popovertargetaction])";
        assert_eq!(navigation.name(toggle), "Menu");
        assert_eq!(navigation.attribute(toggle, "popovertarget"), Some(id));
        assert!(navigation.has("button > svg.lucide-menu[aria-hidden=true]"));
        assert_eq!(
            navigation.attribute(&format!("{panel}[popover]"), "id"),
            Some(id)
        );
    }
}

#[test]
fn the_side_navigation_can_be_closed_from_the_inside() {
    let side_nav = shown(SIDE_NAV);
    let close = "nav button[popovertarget=navigation][popovertargetaction=hide]";
    assert_eq!(side_nav.name(close), "Close menu");
    // The browser program keeps the focus in it while it lies over the page. It has to be able to take
    // the focus itself for that.
    assert!(side_nav.has("nav[data-modal][tabindex='-1']"));
    // The menu of the bar opens below its own button, which closes it again and shows a cross meanwhile.
    let nav_bar = shown(NAV_BAR);
    assert!(!nav_bar.has("[data-modal], [popovertargetaction]"));
    assert!(nav_bar.has(".or-nav-bar__toggle > svg.lucide-menu ~ svg.lucide-x[aria-hidden=true]"));
}

#[test]
fn a_navigation_ends_with_what_the_page_puts_there() {
    let side_nav = shown(SideNav {
        footer: Some(sign_in()),
        class: "shell__navigation",
        ..SIDE_NAV
    });
    assert!(side_nav.has(".or-side-nav.shell__navigation"));
    assert!(side_nav.has("nav > ul + .or-side-nav__footer > a[href='/sign-in']"));
    let nav_bar = shown(NavBar {
        actions: Some(sign_in()),
        ..NAV_BAR
    });
    assert!(nav_bar.has("[popover] > nav + .or-nav-bar__actions > a[href='/sign-in']"));
    assert!(!shown(SIDE_NAV).has(".or-side-nav__footer"));
    assert!(!shown(NAV_BAR).has(".or-nav-bar__actions"));
}

#[test]
fn a_bar_without_sections_has_no_navigation() {
    let nav_bar = shown(NavBar {
        links: &[],
        actions: Some(sign_in()),
        ..NAV_BAR
    });
    assert!(!nav_bar.has("nav"));
    assert!(nav_bar.has(".or-nav-bar__actions"));
}

#[test]
fn a_bar_can_be_dark() {
    let nav_bar = shown(NavBar {
        tone: BandTone::Espresso,
        ..NAV_BAR
    });
    assert_eq!(
        classes(&nav_bar.one("header")),
        ["or-nav-bar", "or-nav-bar--espresso"]
    );
    assert!(shown(NAV_BAR).has("header.or-nav-bar--bone"));
}

#[test]
fn the_logo_of_a_bar_leads_home() {
    let nav_bar = shown(NAV_BAR);
    assert_eq!(nav_bar.name("header > a[href='/']"), "openrunic home");
    // The link has the name already, so the picture in it is not said.
    assert!(nav_bar.has("a > .or-nav-bar__logo[aria-hidden=true]"));
    let nowhere = shown(NavBar {
        home: "",
        ..NAV_BAR
    });
    assert!(nowhere.has("header > span[aria-hidden=true] > .or-nav-bar__logo"));
    assert!(!nowhere.has("header > a"));
    // The one of the side navigation leads nowhere, so it is a picture with a name of its own.
    assert_eq!(shown(SIDE_NAV).name("nav > div > [role=img]"), "openrunic");
}

const TABS: [Tab; 3] = [
    Tab {
        id: "summary",
        label: "Summary",
        href: "/patients/12",
        icon: Some(Icon::FileText),
        hint: "",
        disabled: false,
    },
    Tab {
        id: "results",
        label: "Results",
        href: "/patients/12?tab=results",
        icon: None,
        hint: "4",
        disabled: false,
    },
    Tab {
        id: "billing",
        label: "Billing",
        href: "/patients/12?tab=billing",
        icon: None,
        hint: "",
        disabled: true,
    },
];

fn tabs(selected: &str, id: &str) -> Html {
    html! {
        (Tabs {
            label: "Record sections",
            tabs: &TABS,
            selected,
            panel: html! { p { "7.4 mmol/L" } },
            id,
        })
    }
}

#[test]
fn a_tab_and_what_it_opens_refer_to_each_other() {
    let shown = shown(tabs("results", ""));
    assert_eq!(shown.name("[role=tablist]"), "Record sections");
    assert_eq!(
        shown.texts("[role=tablist] > [role=tab]"),
        ["Summary", "Results4", "Billing"]
    );
    let open = "a.or-tabs__tab--active[role=tab][aria-selected=true]";
    let panel = shown.attribute(open, "aria-controls").unwrap();
    assert_eq!(
        shown.text(&format!("[role=tabpanel][id={panel}]")),
        "7.4 mmol/L"
    );
    assert_eq!(shown.name("[role=tabpanel]"), "Results4");
    // Somebody who uses the keyboard gets from the tab into a panel that has nothing to press in it.
    assert_eq!(shown.attribute("[role=tabpanel]", "tabindex"), Some("0"));
    // The sections that are not open are not on this page, so the other tabs refer to nothing.
    assert_eq!(
        shown
            .all("[aria-selected=false]:not([aria-controls])")
            .len(),
        2
    );
    assert_eq!(shown.all("[role=tabpanel]").len(), 1);
}

#[test]
fn a_tab_is_a_link_to_the_page_with_its_section_open() {
    let shown = shown(tabs("results", ""));
    let addresses: Vec<_> = shown.all("a").iter().map(|tab| tab.attr("href")).collect();
    assert_eq!(
        addresses,
        [Some("/patients/12"), Some("/patients/12?tab=results"), None]
    );
    assert_eq!(shown.text("[aria-disabled=true]"), "Billing");
    assert!(shown.has("a:first-child > svg.or-tabs__icon.lucide-file-text[aria-hidden=true]"));
    assert_eq!(shown.texts(".or-tabs__label + .or-tabs__hint"), ["4"]);
}

#[test]
fn without_a_choice_the_first_section_that_can_be_opened_is_open() {
    let open = |tabs: &[Tab], selected| {
        let shown = shown(Tabs {
            tabs,
            selected,
            ..Tabs::default()
        });
        shown.texts("[aria-selected=true]")
    };
    assert_eq!(open(&TABS, ""), ["Summary"]);
    assert_eq!(open(&TABS, "imaging"), ["Summary"]);
    let [first, second, third] = TABS;
    let first_disabled = Tab {
        disabled: true,
        ..first
    };
    assert_eq!(open(&[first_disabled, second, third], ""), ["Results4"]);
    // Whoever is not allowed to open any of them sees them, and no empty panel.
    let none = shown(Tabs {
        tabs: &[first_disabled, third],
        ..Tabs::default()
    });
    assert_eq!(none.all("[role=tab][aria-selected=false]").len(), 2);
    assert!(!none.has("[role=tabpanel], [aria-controls]"));
}

#[test]
fn two_rows_of_tabs_on_one_page_do_not_share_an_id() {
    let page: Shown = shown(html! { (tabs("", "")) (tabs("", "history")) });
    let ids: Vec<_> = page
        .all("[id]")
        .iter()
        .map(|one| one.attr("id").unwrap())
        .collect();
    let mut distinct = ids.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(ids.len(), 10);
    assert_eq!(distinct.len(), 10);
    assert!(page.has("[id=history] [id=history-tab-summary][aria-controls=history-panel-summary]"));
    assert!(page.has("[id=tabs] [id=tabs-tab-summary][aria-controls=tabs-panel-summary]"));
}

#[test]
fn every_column_of_a_footer_is_called_by_what_stands_above_it() {
    let footer = shown(Footer {
        note: "The open-source operating system for human health.",
        columns: &[
            FooterColumn {
                title: "Product",
                links: &LINKS,
            },
            FooterColumn {
                title: "Company",
                links: &[Link {
                    label: "Contact",
                    href: "https://example.org/contact",
                }],
            },
        ],
        sibling_note: Some(html! { "AGPL-3.0. " a href="https://example.org" { "Yosemite Crew" } }),
    });
    assert_eq!(footer.name("footer [role=img]"), "openrunic");
    assert_eq!(
        footer.text(".or-footer__note"),
        "The open-source operating system for human health."
    );
    let names: Vec<_> = footer
        .all("nav")
        .iter()
        .map(|nav| nav.attr("aria-label"))
        .collect();
    assert_eq!(names, [Some("Product"), Some("Company")]);
    assert_eq!(footer.texts("nav > p"), ["Product", "Company"]);
    assert_eq!(
        footer.texts("nav[aria-label=Product] a"),
        ["Product", "Docs"]
    );
    assert_eq!(
        footer.text("a[href='https://example.org/contact']"),
        "Contact"
    );
    assert_eq!(
        footer.text(".or-footer__sibling"),
        "AGPL-3.0. Yosemite Crew"
    );
    let least = shown(Footer::default());
    assert!(!least.has("nav, .or-footer__note, .or-footer__sibling"));
    assert_eq!(attributes(&least.one("footer")), ["class"]);
}
