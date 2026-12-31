//! The codes that can be put on a fee sheet: those that the practice has charged lately, and any other one by hand.

use maud::{Html, html};
use openrunic_api_claims::charges::{ChargeAnswer, ChargeQuery, ChargeSort};
use openrunic_api_claims::path::CHARGES;
use openrunic_api_core::{Direction, Flag, Page as Rows, Paging};
use openrunic_app_core::{Answer, Form, Visit, field};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Button, ButtonVariant, Card, Icon, Input, Press, Size};

use crate::charges::Sheet;
use crate::fee_sheet::is_removed;
use crate::shared::dollars;

/// How many charges it looks back. That is one question to the API, and covers what a practice does every week.
const LATELY: u32 = 100;

/// How many codes the search shows. Whoever sees more of them types another letter.
const RESULTS: usize = 6;

/// Something that can be charged.
pub(crate) struct Code {
    pub(crate) code: String,
    pub(crate) system: String,
    pub(crate) display: String,
    pub(crate) cents: i32,
}

/// The codes that were charged last, each once and with its latest price. A charge that was removed is not one of them,
/// because its price may be the reason why.
pub(crate) async fn codes(visit: &Visit) -> Answer<Vec<Code>> {
    let query = ChargeQuery {
        paging: Paging {
            page_size: LATELY,
            // The codes of the others are enough to choose from.
            leave_out_closed: Some(Flag::True),
            ..Paging::default()
        },
        sort: ChargeSort::CreatedAt,
        order: Direction::Desc,
        ..ChargeQuery::default()
    };
    let lately: Rows<ChargeAnswer> = visit.find(CHARGES, &query).await?;
    let mut codes: Vec<Code> = Vec::new();
    for charge in lately.data.into_iter().filter(|one| !is_removed(one)) {
        if codes.iter().all(|code| code.code != charge.code) {
            codes.push(Code {
                code: charge.code,
                system: charge.code_system,
                display: charge.display,
                cents: charge.unit_price_cents,
            });
        }
    }
    codes.sort_by(|one, other| one.code.cmp(&other.code));
    Ok(codes)
}

pub(crate) fn card(t: Language, form: &Form<'_, Sheet>, codes: &[Code]) -> Html {
    let words = form.values.q.trim();
    html! {
        (Card {
            overline: say!(t, "billing.chargePicker.overline"),
            title: say!(t, "billing.chargePicker.title"),
            body: html! {
                div class="or-code-picker" {
                    (Input {
                        placeholder: say!(t, "billing.chargePicker.searchPlaceholder"),
                        icon: Some(Icon::Search),
                        autocomplete: "off",
                        ..field!(form.q).input(say!(t, "billing.chargePicker.searchLabel"))
                    })
                    @if !words.is_empty() {
                        div class="or-code-picker__results" { (results(t, words, codes)) }
                    }
                    @if !codes.is_empty() { (recent(t, codes)) }
                    (by_hand(t, form))
                }
            },
            ..Card::default()
        })
    }
}

fn results(t: Language, words: &str, codes: &[Code]) -> Html {
    let needle = words.to_lowercase();
    let fits = |code: &&Code| {
        let text = format!("{} {}", code.code, code.display).to_lowercase();
        text.contains(&needle)
    };
    let found: Vec<_> = codes.iter().filter(fits).take(RESULTS).collect();
    html! {
        @if found.is_empty() {
            p class="or-small or-billing__hint" {
                (say!(t, "billing.chargePicker.noMatch", query = words))
            }
        } @else {
            ul class="or-code-picker__list" {
                @for code in found {
                    li {
                        (Button {
                            label: &code.code,
                            content: Some(html! {
                                span class="or-mono" { (code.code) } " "
                                span class="or-code-picker__display" { (code.display) } " "
                                span class="or-mono or-code-picker__fee" {
                                    (dollars(t, code.cents).text())
                                }
                            }),
                            icon: Some(Icon::Plus),
                            variant: ButtonVariant::Ghost,
                            size: Size::Small,
                            full_width: true,
                            press: Press::SubmitAs { name: "step", value: &add(code) },
                            ..Button::default()
                        })
                    }
                }
            }
        }
    }
}

fn recent(t: Language, codes: &[Code]) -> Html {
    html! {
        div class="or-code-picker__panel" {
            p class="or-overline" { (say!(t, "billing.chargePicker.recent")) }
            div class="or-code-picker__chips" {
                @for code in codes {
                    (Button {
                        label: &code.code,
                        name: &say!(
                            t,
                            "billing.chargePicker.add",
                            code = code.code,
                            display = code.display,
                        ),
                        content: Some(html! { span class="or-mono" { (code.code) } }),
                        variant: ButtonVariant::Secondary,
                        size: Size::Small,
                        press: Press::SubmitAs { name: "step", value: &add(code) },
                        ..Button::default()
                    })
                }
            }
        }
    }
}

fn by_hand(t: Language, form: &Form<'_, Sheet>) -> Html {
    html! {
        div class="or-code-picker__panel" {
            p class="or-overline" { (say!(t, "billing.chargePicker.written")) }
            div class="or-field-row" {
                (Input {
                    mono: true,
                    autocomplete: "off",
                    ..field!(form.code).input(say!(t, "billing.chargePicker.code"))
                })
                (Input {
                    autocomplete: "off",
                    ..field!(form.display).input(say!(t, "billing.chargePicker.display"))
                })
                (Input {
                    suffix: "USD",
                    autocomplete: "off",
                    ..field!(form.price).input(say!(t, "billing.chargePicker.price"))
                })
                (Button {
                    label: say!(t, "billing.chargePicker.addWritten"),
                    variant: ButtonVariant::Secondary,
                    press: Press::SubmitAs { name: "step", value: "write" },
                    ..Button::default()
                })
            }
        }
    }
}

fn add(code: &Code) -> String {
    format!("add {}", code.code)
}
