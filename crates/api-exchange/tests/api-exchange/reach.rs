//! Who gets to what: the same rules on every route, also on those that change something.

use openrunic_api_core::{
    Principal,
    testing::{Answered, Demo, Person},
};
use openrunic_api_exchange::{path, routes};
use openrunic_database::{
    Filter,
    tables::{
        orders::Referral,
        scheduling::{Appointment, TelehealthVisit},
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    Service, clinician_at, connected, demo, detail, entries, in_days, newcomer, site, takes_care,
    testberg,
};

/// A patient with something of everything, in a state in which every route has something to do.
struct Chart {
    patient: Uuid,
    /// An appointment that has no room.
    appointment: Uuid,
    /// A visit whose room is open, for another appointment.
    visit: Uuid,
    /// A draft. It can take the whole way to the report.
    referral: Uuid,
    /// Two more, to decline and to cancel.
    others: [Uuid; 2],
    referrer: Uuid,
}

/// One request, and what is said to be not there when it is out of reach.
struct Ask {
    address: String,
    body: Option<Value>,
    what: &'static str,
}

impl Ask {
    async fn by(&self, person: &Person<'_>) -> Answered {
        match &self.body {
            Some(body) => person.post(&self.address, body).await,
            None => person.get(&self.address).await,
        }
    }
}

impl Chart {
    /// It was long ago and somebody else saw to it, so it is no reason for anybody to open the chart.
    async fn at(demo: &Demo, site: Uuid) -> Self {
        let patient = newcomer(demo, json!({})).await.id;
        let referrer = testberg(demo).await;
        let appointment = json!({
            "facilityId": site,
            "patientId": patient,
            "providerId": referrer,
            "typeCode": "video",
            "typeDisplay": "Video visit",
            "status": "FULFILLED",
            "start": in_days(-800),
            "end": in_days(-799),
            "durationMinutes": 30,
        });
        let another = demo.insert::<Appointment>(&appointment).await.unwrap().id;
        let visit = json!({
            "appointmentId": another,
            "vendorId": "rooms-of-a-test",
            "roomRef": "room-of-old",
            "joinUrl": "https://video.example.org/room-of-old",
            "scheduledStart": in_days(-800),
            "expiresAt": in_days(-799),
        });
        let referral = async |status: &str| {
            let referral = json!({
                "patientId": patient,
                "referredById": referrer,
                "specialtyCode": "394579002",
                "specialtyDisplay": "Cardiology",
                "receivingPractice": "Example Cardiology Associates",
                "status": status,
            });
            demo.insert::<Referral>(&referral).await.unwrap().id
        };
        Self {
            patient,
            appointment: demo.insert::<Appointment>(&appointment).await.unwrap().id,
            visit: demo.insert::<TelehealthVisit>(&visit).await.unwrap().id,
            referral: referral("DRAFT").await,
            others: [referral("SENT").await, referral("DRAFT").await],
            referrer,
        }
    }

    /// Everything about this patient that asks for a look into the chart. Whoever may do so can ask all of it,
    /// one after another.
    fn all(&self) -> Vec<Ask> {
        let Self {
            patient,
            visit,
            referral,
            others: [declined, cancelled],
            ..
        } = self;
        let ask = |what, address: String, body| Ask {
            address,
            body,
            what,
        };
        let question = json!({
            "hook": "patient-view",
            "hookInstance": Uuid::now_v7(),
            "context": { "patientId": patient },
        });
        let guest = json!({ "participantId": patient, "role": "guest" });
        let step = |address, body| ask("referral", address, Some(body));
        vec![
            ask("patient", path::chart_summary(patient), None),
            ask("patient", path::service("allergy-summary"), Some(question)),
            ask(
                "patient",
                format!("{}?patientId={patient}", path::REFERRALS),
                None,
            ),
            ask("referral", path::referral(referral), None),
            step(path::send_referral(referral), json!({})),
            step(path::accept_referral(referral), json!({})),
            step(
                path::schedule_referral(referral),
                json!({ "scheduledFor": "2026-10-01T09:00:00.000Z" }),
            ),
            step(
                path::see_referral(referral),
                json!({ "seenAt": "2026-10-01T09:30:00.000Z" }),
            ),
            step(
                path::report_referral(referral),
                json!({ "reportReceivedAt": "2026-10-02T09:00:00.000Z" }),
            ),
            step(
                path::decline_referral(declined),
                json!({ "reason": "Closed list" }),
            ),
            step(path::cancel_referral(cancelled), json!({})),
            ask(
                "appointment",
                path::open_visit(self.appointment),
                Some(json!({})),
            ),
            ask("telehealth visit", path::visit(visit), None),
            ask("telehealth visit", path::join_visit(visit), Some(guest)),
            ask("telehealth visit", path::end_visit(visit), Some(json!({}))),
        ]
    }

    /// Whatever these requests could have changed.
    async fn contents(&self, demo: &Demo) -> Value {
        let theirs = Filter::default().is("patientId", self.patient);
        let everything = Filter::default();
        json!({
            "referrals": demo.rows::<Referral>(&theirs).await.unwrap(),
            "visits": demo.rows::<TelehealthVisit>(&everything).await.unwrap(),
        })
    }

    fn new_referral(&self) -> Value {
        json!({
            "patientId": self.patient,
            "referredById": self.referrer,
            "specialtyCode": "394579002",
            "specialtyDisplay": "Cardiology",
            "receivingPractice": "Example Cardiology Associates",
        })
    }
}

#[tokio::test]
async fn nobody_gets_past_a_route_who_should_not() {
    // The check asks with every role at once, and that of a patient is one of them. A visit is for staff
    // whatever else somebody is, so it is asked for here.
    let mut checked = routes();
    checked.retain(|route| route.path() != path::visit("{id}"));
    let checked = Demo::new(checked).await.unwrap();
    checked.check_gates().await.unwrap();

    let demo = demo().await;
    let address = path::visit(Uuid::now_v7());
    assert_eq!(demo.stranger().get(&address).await.status, 401);
    let refused = demo.signed_in_as("stock-keeper").get(&address).await;
    assert_eq!(refused.status, 403, "{refused}");
    let clinician = demo.signed_in_as("clinician");
    let answer = clinician.get(&path::visit("not-an-identifier")).await;
    assert_eq!(answer.status, 400, "{answer}");
    let answer = clinician.get(&address).await;
    assert_eq!(
        (answer.status, detail(&answer).as_str()),
        (404, "No such telehealth visit.")
    );
}

#[tokio::test]
async fn whoever_does_not_look_after_a_patient_finds_nothing_about_them() {
    let service = Service::new();
    let demo = connected(&service).await;
    let clinician = demo.signed_in_as("clinician");
    let chart = Chart::at(&demo, site(&demo, "SPR").await).await;
    let before = chart.contents(&demo).await;
    for ask in chart.all() {
        let answer = ask.by(&clinician).await;
        assert_eq!(answer.status, 404, "{}: {answer}", ask.address);
        assert_eq!(
            detail(&answer),
            format!("No such {}.", ask.what),
            "{}",
            ask.address
        );
        let last = demo.trail().await.unwrap().pop().unwrap();
        assert_eq!(last.action, "chart.access.denied", "{}", ask.address);
        assert_eq!(last.patient_id, Some(chart.patient), "{}", ask.address);
    }
    assert!(service.asked().is_empty());
    assert_eq!(chart.contents(&demo).await, before);

    takes_care(&demo, clinician.user, chart.patient).await;
    for ask in chart.all() {
        let answer = ask.by(&clinician).await;
        assert!(
            [200, 201].contains(&answer.status),
            "{}: {answer}",
            ask.address
        );
    }
}

/// Whoever types in what came by telephone does not look after the patient, and it must not be lost. It
/// does not open the chart to them.
#[tokio::test]
async fn a_referral_can_be_written_for_somebody_one_does_not_know() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let chart = Chart::at(&demo, site(&demo, "SPR").await).await;
    let answer = clinician.post(path::REFERRALS, &chart.new_referral()).await;
    assert_eq!(answer.status, 201, "{answer}");
    let written = answer.json::<Value>().unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(clinician.get(&path::referral(written)).await.status, 404);
}

/// With a patient left out, a list would look complete and somebody would be forgotten. So a page is shown
/// to whoever looks after everybody on it, and to nobody else.
#[tokio::test]
async fn a_page_with_the_patient_of_somebody_else_on_it_is_not_shown() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let springfield = site(&demo, "SPR").await;
    let theirs = Chart::at(&demo, springfield).await;
    let of_somebody_else = Chart::at(&demo, springfield).await;
    takes_care(&demo, clinician.user, theirs.patient).await;
    let of_both = format!("{}?specialtyCode=394579002", path::REFERRALS);
    let answer = clinician.get(&of_both).await;
    assert_eq!(
        (answer.status, detail(&answer).as_str()),
        (404, "No such patient.")
    );
    let refused = entries(&demo, "chart.access.denied").await.pop().unwrap();
    assert_eq!(refused.patient_id, Some(of_somebody_else.patient));

    let listed = async |address: &str| {
        let answer = clinician.get(address).await;
        assert_eq!(answer.status, 200, "{answer}");
        let page: Value = answer.json().unwrap();
        page["items"].as_array().unwrap().len()
    };
    assert_eq!(
        listed(&format!("{of_both}&patientId={}", theirs.patient)).await,
        3
    );
    takes_care(&demo, clinician.user, of_somebody_else.patient).await;
    assert_eq!(listed(&of_both).await, 6);
}

/// The diary is for everybody who works there, whoever is in it.
#[tokio::test]
async fn the_list_of_visits_is_part_of_the_diary() {
    let demo = demo().await;
    Chart::at(&demo, site(&demo, "SPR").await).await;
    let answer = demo.signed_in_as("clinician").get(path::VISITS).await;
    assert_eq!(answer.status, 200, "{answer}");
    let visits: Value = answer.json().unwrap();
    assert_eq!(visits["data"].as_array().unwrap().len(), 1);
}

/// Rooms are at the site of the appointment, for whoever works there.
#[tokio::test]
async fn a_visit_at_another_site_is_out_of_reach() {
    let service = Service::new();
    let demo = connected(&service).await;
    let (springfield, riverbend) = (site(&demo, "SPR").await, site(&demo, "RIV").await);
    let there = Chart::at(&demo, riverbend).await;
    let here = Chart::at(&demo, springfield).await;
    let clinician = clinician_at(&demo, springfield);
    for chart in [&there, &here] {
        takes_care(&demo, clinician.user, chart.patient).await;
    }
    let before = there.contents(&demo).await;
    let rooms = |ask: &Ask| ask.what == "appointment" || ask.what == "telehealth visit";
    for ask in there.all().into_iter().filter(rooms) {
        let answer = ask.by(&clinician).await;
        assert_eq!(answer.status, 403, "{}: {answer}", ask.address);
        let said = "This principal has no grant for that facility.";
        assert_eq!(detail(&answer), said, "{}", ask.address);
    }
    assert!(service.asked().is_empty());
    assert_eq!(there.contents(&demo).await, before);
    let visits: Value = clinician.get(path::VISITS).await.json().unwrap();
    let visits = visits["data"].as_array().unwrap();
    assert_eq!(visits.len(), 1);
    assert_eq!(visits[0]["id"], json!(here.visit));

    for ask in here.all().into_iter().filter(rooms) {
        let answer = ask.by(&clinician).await;
        assert!(
            [200, 201].contains(&answer.status),
            "{}: {answer}",
            ask.address
        );
    }
}

#[tokio::test]
async fn nothing_of_another_practice_is_there() {
    let service = Service::new();
    let (demo, other) = (connected(&service).await, demo().await);
    let theirs = Chart::at(&other, site(&other, "SPR").await).await;
    let before = theirs.contents(&other).await;
    for role in ["clinician", "admin"] {
        let person = demo.signed_in_as(role);
        for ask in theirs.all() {
            let answer = ask.by(&person).await;
            if ask.address.contains('?') {
                let page: Value = answer.json().unwrap();
                assert_eq!((&page["items"], &page["total"]), (&json!([]), &json!(0)));
                continue;
            }
            assert_eq!(answer.status, 404, "{} as {role}: {answer}", ask.address);
        }
        let new = person.post(path::REFERRALS, &theirs.new_referral()).await;
        assert_eq!(new.status, 404, "{new}");
        let visits: Value = person.get(path::VISITS).await.json().unwrap();
        assert_eq!(visits["data"], json!([]));
    }
    assert!(service.asked().is_empty());
    assert_eq!(theirs.contents(&other).await, before);
}

/// In the portal somebody can take their own chart along, and nothing else of all this.
#[tokio::test]
async fn a_patient_gets_their_own_summary_and_no_other() {
    let demo = demo().await;
    let springfield = site(&demo, "SPR").await;
    let (own, other) = (
        Chart::at(&demo, springfield).await,
        Chart::at(&demo, springfield).await,
    );
    let patient = demo.signed_in(Principal {
        own_chart: Some(own.patient),
        ..demo.principal("patient-portal")
    });
    for ask in own.all() {
        let answer = ask.by(&patient).await;
        let expected = if ask.what == "patient" && !ask.address.contains('?') {
            200
        } else {
            403
        };
        assert_eq!(answer.status, expected, "{}: {answer}", ask.address);
    }
    for ask in other.all() {
        let answer = ask.by(&patient).await;
        let expected = if ask.what == "patient" && !ask.address.contains('?') {
            404
        } else {
            403
        };
        assert_eq!(answer.status, expected, "{}: {answer}", ask.address);
    }
    let import = json!({ "document": "<ClinicalDocument/>" });
    let answer = patient.post(path::READ_SUMMARY, &import).await;
    assert_eq!(answer.status, 403, "{answer}");
    let generated = entries(&demo, "ccd.generated").await;
    assert_eq!(generated.len(), 1);
    assert_eq!(generated[0].patient_id, Some(own.patient));
}
