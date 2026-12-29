//! One event of the audit trail, with everything that was written down about it.

use maud::{Html, html};
use openrunic_api_platform::audit::AuditEventAnswer;
use openrunic_api_platform::path;
use openrunic_app_core::{Answer, Asked, Id, Visit, address, format};
use openrunic_i18n::{Language, say};
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Card, CardTone, Control, Drawer, DrawerWidth,
    HeadingLevel, Press, Tag,
};
use serde_json::Value;
use uuid::Uuid;

use crate::audit::{self, AUDIT, Beside, Shown};
use crate::trail::{self, PURPOSES, People};
use crate::{Line, details};

/// What stands somewhere else on the page already. Everything beside it is shown under the name that the trail has for it.
const ELSEWHERE: [&str; 2] = ["label", "requestId"];

/// The address of an event.
pub(crate) fn event(id: Uuid) -> String {
    format!("{AUDIT}/{id}")
}

pub(crate) async fn show(visit: Visit, Id(id): Id, Asked(shown): Asked<Shown>) -> Answer {
    let event = visit.get(&path::audit_event(id)).await;
    let event: AuditEventAnswer =
        event.map_err(|failure| failure.about(say!(visit.t, "admin.audit.one")))?;
    let beside = Beside {
        event: Some(&event),
        ..Beside::default()
    };
    audit::page(&visit, &shown, beside).await
}

pub(crate) fn drawer(
    t: Language,
    shown: &Shown,
    event: &AuditEventAnswer,
    people: &People,
) -> Html {
    let list = address(AUDIT, shown);
    let sequence = format!("#{}", event.seq);
    html! {
        (Drawer {
            title: trail::action(t, event),
            description: Some(html! { (format::moment(t, *event.occurred_at)) }),
            meta: Some(html! {
                span class="or-cell-chips" {
                    (Tag { label: &sequence, mono: true, ..Tag::default() })
                    @if event.breakglass { (trail::purpose(t, event)) }
                    @if trail::failed(event) {
                        (Badge {
                            label: say!(t, "admin.audit.failed"),
                            tone: BadgeTone::Danger,
                            ..Badge::default()
                        })
                    }
                    (Badge {
                        label: say!(t, "admin.audit.chip.readOnly"),
                        tone: BadgeTone::Success,
                        ..Badge::default()
                    })
                }
            }),
            width: DrawerWidth::Record,
            close: Some(Control { label: say!(t, "common.close"), press: Press::Open(&list) }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "admin.action.close"),
                    variant: ButtonVariant::Ghost,
                    press: Press::Open(&list),
                    closes: true,
                    ..Button::default()
                })
            }),
            body: html! {
                div class="or-stack" {
                    @if event.breakglass { (emergency(t, event)) }
                    (details(2, &facts(t, event, people)))
                    (chain(t, shown, event, &sequence))
                }
            },
            ..Drawer::default()
        })
    }
}

/// Somebody opened a chart that they do not look after, and said why.
fn emergency(t: Language, event: &AuditEventAnswer) -> Html {
    html! {
        (Card {
            class: "or-notice or-notice--critical",
            body: html! {
                p class="or-body" {
                    strong { (say!(t, "admin.audit.detail.breakglassTitle")) }
                    @if let Some(reason) = trail::said(event, "reason") {
                        " " (say!(t, "admin.audit.detail.breakglassReason", reason = reason))
                    }
                }
            },
            ..Card::default()
        })
    }
}

fn facts<'a>(t: Language, event: &'a AuditEventAnswer, people: &People) -> Vec<Line<'a>> {
    let absent = say!(t, "common.notRecorded");
    let purpose = event.purpose_of_use.as_deref();
    let purpose = purpose.map_or(absent, |code| trail::word(t, &PURPOSES, code));
    let outcome = if trail::failed(event) {
        say!(t, "admin.audit.failed")
    } else {
        say!(t, "admin.audit.detail.done")
    };
    let (patient, mrn) = match people.whose(t, event) {
        Ok(patient) => (patient.name.full(), format::mrn(&patient.mrn)),
        Err(why) => (why.to_owned(), why.to_owned()),
    };
    let text = |value: &str| html! { (value) };
    let mut facts = vec![
        Line::new(
            say!(t, "admin.audit.detail.actor"),
            text(&people.actor(event)),
        ),
        Line::new(
            say!(t, "admin.audit.detail.actorKind"),
            text(trail::actor_kind(t, event)),
        ),
        Line::new(
            say!(t, "admin.audit.detail.target"),
            text(trail::target(event)),
        ),
        Line::new(say!(t, "admin.audit.detail.type"), text(&event.target_type)),
        Line::code(
            say!(t, "admin.audit.detail.record"),
            event.target_id.as_deref().unwrap_or(absent),
        ),
        Line::new(say!(t, "admin.audit.detail.purpose"), text(purpose)),
        Line::new(say!(t, "admin.audit.detail.patient"), text(&patient)),
        Line::code(say!(t, "admin.audit.detail.mrn"), &mrn),
        Line::new(say!(t, "admin.audit.detail.outcome"), text(outcome)),
        Line::code(
            say!(t, "admin.audit.detail.sourceAddress"),
            event.source_ip.as_deref().unwrap_or(absent),
        ),
        Line::code(
            say!(t, "admin.audit.detail.requestId"),
            trail::said(event, "requestId").unwrap_or(absent),
        ),
    ];
    // The reason of an emergency stands above them, and any other reason only here.
    let is_above = |name: &str| event.breakglass && name == "reason";
    let others = event.metadata.iter().flatten();
    let others = others.filter(|(name, _)| !ELSEWHERE.contains(&name.as_str()) && !is_above(name));
    facts.extend(others.map(|(name, value)| match value {
        Value::String(value) => Line::new(name, text(value)),
        value => Line::code(name, &value.to_string()),
    }));
    facts
}

/// Where the event stands in the chain. Whether the chain is in order is a question about all of it, so it is asked on the
/// page of the trail and not claimed for one event.
fn chain(t: Language, shown: &Shown, event: &AuditEventAnswer, sequence: &str) -> Html {
    html! {
        (Card {
            tone: CardTone::Bone,
            level: HeadingLevel::H3,
            title: say!(t, "admin.audit.hash.title"),
            body: html! {
                div class="or-stack" {
                    p class="or-small" { (say!(t, "admin.audit.hash.explanation")) }
                    (details(1, &[
                        Line::code(say!(t, "admin.audit.hash.position"), sequence),
                        Line::code(say!(t, "admin.audit.hash.previous"), &event.prev_hash),
                        Line::code(say!(t, "admin.audit.hash.current"), &event.hash),
                    ]))
                    p class="or-small" {
                        a class="or-link" href=(audit::check(shown)) { (say!(t, "admin.audit.check")) }
                    }
                }
            },
            ..Card::default()
        })
    }
}
