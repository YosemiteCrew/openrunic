//! The audit trail as a file for a spreadsheet: every event that the filters find, and not only those on the page.

use openrunic_api_core::{Page as Rows, Paging};
use openrunic_api_platform::audit::AuditEventAnswer;
use openrunic_api_platform::path;
use openrunic_app_core::{Answer, Asked, Failure, FailureKind, Reply, Visit, format};
use openrunic_i18n::{Language, say};

use crate::audit::Shown;
use crate::trail::{self, PURPOSES, People};

/// The address of the file.
pub(crate) const FILE: &str = "/admin/audit/export";

/// How many events fit into one file. It is asked for in pages of a hundred, and somebody waits for it.
pub(crate) const MOST: u64 = 10_000;

/// Why there is no file. One in which something is missing, without a word about it, would be worse than none.
pub(crate) fn too_many(t: Language, count: u64) -> String {
    say!(
        t,
        "admin.audit.tooMany.message",
        most = t.number(MOST),
        count = t.number(count),
    )
}

pub(crate) async fn file(visit: Visit, Asked(shown): Asked<Shown>) -> Answer<Reply> {
    let t = visit.t;
    let query = shown.query(&visit, Paging::default());
    let (some, me) = tokio::join!(
        visit.find::<Rows<AuditEventAnswer>>(path::AUDIT, &query),
        visit.get(path::ME),
    );
    let (some, me) = (some?, me?);
    let total = some.page.total;
    if total > MOST {
        let mut failure = Failure::new(FailureKind::Refused);
        failure.detail = too_many(t, total);
        return Err(failure);
    }
    let query = shown.as_of(&some).query(&visit, Paging::default());
    let events: Vec<AuditEventAnswer> = visit.all(path::AUDIT, &query).await?;
    let people = People::of(&visit, &me, &events, None).await?;
    let (from, to) = shown.period(&visit);
    let rows = std::iter::once(head(t)).chain(events.iter().map(|event| row(t, &people, event)));
    let name = format!("audit-{from}-to-{to}.csv");
    Ok(Reply::file(
        &name,
        "text/csv; charset=utf-8",
        format::csv(rows),
    ))
}

fn head(t: Language) -> Vec<String> {
    let names = [
        say!(t, "admin.audit.csv.sequence"),
        say!(t, "admin.audit.csv.when"),
        say!(t, "admin.audit.csv.actor"),
        say!(t, "admin.audit.detail.actorKind"),
        say!(t, "admin.audit.csv.action"),
        say!(t, "admin.audit.detail.outcome"),
        say!(t, "admin.audit.csv.target"),
        say!(t, "admin.audit.csv.patientMrn"),
        say!(t, "admin.audit.csv.purpose"),
        say!(t, "admin.audit.csv.breakglass"),
        say!(t, "admin.audit.csv.reason"),
        say!(t, "admin.audit.csv.sourceAddress"),
        say!(t, "admin.audit.csv.hash"),
    ];
    names.map(str::to_owned).to_vec()
}

fn row(t: Language, people: &People, event: &AuditEventAnswer) -> Vec<String> {
    let outcome = if trail::failed(event) {
        say!(t, "admin.audit.failed")
    } else {
        say!(t, "admin.audit.detail.done")
    };
    let mrn = match people.whose(t, event) {
        Ok(patient) => format::mrn(&patient.mrn),
        // The cell is empty only when there was no chart, and not when somebody may not know whose it was.
        Err(why) if trail::has_chart(event) => why.to_owned(),
        Err(_) => String::new(),
    };
    let purpose = event.purpose_of_use.as_deref();
    let breakglass = if event.breakglass {
        say!(t, "admin.audit.csv.yes")
    } else {
        say!(t, "admin.audit.csv.no")
    };
    vec![
        event.seq.clone(),
        event.occurred_at.to_string(),
        people.actor(event),
        trail::actor_kind(t, event).to_owned(),
        trail::action(t, event).to_owned(),
        outcome.to_owned(),
        format!("{}: {}", event.target_type, trail::target(event)),
        mrn,
        purpose
            .map_or("", |code| trail::word(t, &PURPOSES, code))
            .to_owned(),
        breakglass.to_owned(),
        trail::said(event, "reason").unwrap_or_default().to_owned(),
        event.source_ip.clone().unwrap_or_default(),
        event.hash.clone(),
    ]
}
