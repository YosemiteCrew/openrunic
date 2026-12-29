//! The first page: what needs somebody's attention, and nothing louder than it has to be.
//!
//! Nothing on it is red. A balance and a form that is not filled in yet are ordinary, and somebody who is alarmed by
//! them learns to be afraid of their own record. Red is for a value outside of its range, where it means something.

use maud::{Html, html};
use openrunic_api_portal::forms::FormAnswer;
use openrunic_api_portal::home::{ActionItem, BalanceAnswer, HomeAnswer};
use openrunic_api_portal::path;
use openrunic_app_core::{Answer, Page, Visit};
use openrunic_i18n::{Language, counted, say};
use openrunic_ui::{Badge, Button, ButtonVariant, Card, EmptyState, Icon, Press};

use crate::sections::{APPOINTMENTS, BILLS, FORMS, MESSAGES};
use crate::{appointments, words};

pub(crate) async fn show(visit: Visit) -> Answer {
    let t = visit.t;
    let mut home: HomeAnswer = visit.get(path::HOME).await?;
    // The API does not count a form that somebody has begun and not sent, and nobody else can send it.
    let forms: Vec<FormAnswer> = visit.get(path::FORMS).await?;
    let begun = forms.into_iter().filter(|form| form.editable);
    home.action_items
        .extend(begun.map(|form| to_go_on_with(t, form)));
    let is_empty = home.next_appointment.is_none()
        && home.balance.statement_count == 0
        && home.unread_messages == 0
        && home.action_items.is_empty();
    let body = if is_empty {
        html! {
            (EmptyState {
                title: say!(t, "portal.home.empty.title"),
                message: say!(t, "portal.home.empty.message"),
                icon: Some(Icon::CircleCheck),
                action: None,
            })
        }
    } else {
        html! {
            div class="portal-stack" {
                (next_appointment(t, &home))
                div class="portal-grid" {
                    (balance(t, &home.balance))
                    (unread(t, home.unread_messages))
                }
                (to_do(t, &home.action_items))
            }
        }
    };
    Ok(Page {
        description: say!(t, "portal.home.lede").into(),
        ..Page::new(say!(t, "portal.home.title"), body)
    })
}

fn next_appointment(t: Language, home: &HomeAnswer) -> Html {
    let overline = say!(t, "portal.home.appointment.overline");
    let card = match &home.next_appointment {
        Some(appointment) => Card {
            overline,
            title: &appointment.reason,
            body: html! {
                (appointments::facts(t, appointment))
                div class="portal-actions" {
                    @if let Some(ways) = appointments::ways_there(t, appointment) { (ways) }
                    (leads_to(APPOINTMENTS, say!(t, "portal.home.appointment.seeAll"), None))
                }
            },
            ..Card::default()
        },
        None => Card {
            overline,
            title: say!(t, "portal.home.appointment.none"),
            body: html! {
                p class="or-body" { (say!(t, "portal.home.appointment.noneMessage")) }
            },
            ..Card::default()
        },
    };
    html! { (card) }
}

fn balance(t: Language, balance: &BalanceAnswer) -> Html {
    let nothing = say!(t, "portal.home.balance.nothing").to_owned();
    let (figure, sentence) = match &balance.outstanding {
        _ if balance.statement_count == 0 => (None, nothing),
        None => (
            None,
            say!(t, "portal.home.balance.multipleCurrencies").to_owned(),
        ),
        // Below zero the practice owes something to the patient, and that is not due on any day.
        Some(money) if money.amount_minor <= 0 => (Some(money), nothing),
        Some(money) => {
            let sentence = match balance.due_on {
                Some(day) => say!(t, "portal.home.balance.dueBy", date = t.long_date(*day)),
                None => say!(t, "portal.home.balance.dueUnknown").to_owned(),
            };
            (Some(money), sentence)
        }
    };
    html! {
        (Card {
            overline: say!(t, "portal.home.balance.overline"),
            title: say!(t, "portal.home.balance.title"),
            body: html! {
                @if let Some(money) = figure {
                    p class="portal-figure" { (words::amount_with_code(t, money)) }
                }
                p class="or-body" { (sentence) }
                div class="portal-actions" {
                    (leads_to(BILLS, say!(t, "portal.home.balance.seeBills"), Some(Icon::CreditCard)))
                }
            },
            ..Card::default()
        })
    }
}

fn unread(t: Language, count: usize) -> Html {
    let sentence = counted!(
        t,
        "portal.home.unread.one",
        "portal.home.unread.other",
        count
    );
    html! {
        (Card {
            overline: say!(t, "portal.home.messages.overline"),
            title: say!(t, "portal.home.messages.title"),
            body: html! {
                p class="portal-figure" { (t.number(count)) }
                p class="or-body" { (sentence) }
                div class="portal-actions" {
                    (leads_to(MESSAGES, say!(t, "portal.home.messages.open"), Some(Icon::MessageSquare)))
                }
            },
            ..Card::default()
        })
    }
}

fn to_go_on_with(t: Language, form: FormAnswer) -> ActionItem {
    ActionItem {
        id: form.id.to_string(),
        title: form.title,
        detail: form.purpose,
        href: format!("{FORMS}/{}", form.id),
        action_label: say!(t, "portal.forms.continue").to_owned(),
    }
}

fn to_do(t: Language, items: &[ActionItem]) -> Html {
    html! {
        (Card {
            overline: say!(t, "portal.home.actions.overline"),
            title: say!(t, "portal.home.actions.title"),
            body: html! {
                @if items.is_empty() {
                    p class="or-body" { (say!(t, "portal.home.actions.none")) }
                } @else {
                    ul class="portal-inline-list" {
                        @for item in items {
                            li {
                                p class="portal-record__head" {
                                    span class="portal-term__clinical" { (item.title) }
                                    " "
                                    (Badge { label: say!(t, "portal.home.actions.badge"), ..Badge::default() })
                                }
                                p class="portal-record__meta" { (item.detail) }
                                div class="portal-actions" {
                                    (leads_to(&item.href, &item.action_label, Some(Icon::ClipboardList)))
                                }
                            }
                        }
                    }
                }
            },
            ..Card::default()
        })
    }
}

fn leads_to(address: &str, label: &str, icon: Option<Icon>) -> Html {
    html! {
        (Button {
            label,
            icon,
            variant: ButtonVariant::Secondary,
            press: Press::Open(address),
            ..Button::default()
        })
    }
}
