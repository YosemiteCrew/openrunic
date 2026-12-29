//! A day at a site, as the API tells of it.
//!
//! It is Wednesday, 12 August 2026, at 10:20, and the clocks of the site show universal time, unless a test says
//! something else.

use axum::http::Request;
use jiff::{SignedDuration, Timestamp};
use openrunic_api_patients::path::{APPOINTMENTS, PATIENTS};
use openrunic_api_platform::path::{FACILITIES, ME, USERS};
use openrunic_app_core::testing::{Element, Role, Server, StandIn, Visitor};
use serde_json::{Value, json};

use crate::support::{patient, put, stand_in};

pub const SITE: &str = "00000000-0000-4000-8000-00000000a001";
pub const OKAFOR: &str = "00000000-0000-4000-8000-00000000b001";
pub const LINDQVIST: &str = "00000000-0000-4000-8000-00000000b002";
/// Testina Patientsson, who has every visit about which a test says nothing else.
pub const TESTINA: &str = "00000000-0000-4000-8000-000000000001";
pub const EXAMPLA: &str = "00000000-0000-4000-8000-000000000002";

/// A practice whose API says what a test has put into it, and somebody at its desk.
pub struct Clinic {
    pub api: StandIn,
    pub server: Server,
    pub visitor: Visitor,
    pub sites: Vec<Value>,
    pub clinicians: Vec<Value>,
    pub patients: Vec<Value>,
    pub visits: Vec<Value>,
}

/// One site with two clinicians, and nobody comes.
pub async fn clinic() -> Clinic {
    let (api, server, visitor) = stand_in().await;
    Clinic {
        api,
        server,
        visitor,
        sites: vec![site(json!({}))],
        clinicians: vec![
            clinician(
                LINDQVIST,
                "Pelle",
                "Lindqvist",
                json!({ "credential": "DO" }),
            ),
            clinician(OKAFOR, "Ada", "Okafor", json!({})),
        ],
        patients: vec![
            patient("OR-000001", "Testina", "Patientsson", json!({})),
            patient("OR-000002", "Exampla", "Samplewell", json!({})),
        ],
        visits: Vec::new(),
    }
}

impl Clinic {
    /// Somebody comes at this time, on the day of the test or at the moment that is said, with everything in
    /// `different` in place of what they would have. What it gives is the visit's identifier.
    pub fn comes(&mut self, start: &str, minutes: i64, different: Value) -> String {
        let start = if start.contains('T') {
            start.to_owned()
        } else {
            format!("2026-08-12T{start}:00Z")
        };
        let start: Timestamp = start.parse().unwrap();
        let end = start + SignedDuration::from_mins(minutes);
        let id = format!("00000000-0000-4000-8000-{:012}", 500 + self.visits.len());
        let mut visit = json!({
            "id": id,
            "facilityId": SITE,
            "patientId": TESTINA,
            "providerId": OKAFOR,
            "type": { "code": "FOLLOWUP", "display": "Follow-up" },
            "status": "BOOKED",
            "statusSince": null,
            "start": start,
            "end": end,
            "durationMinutes": minutes,
            "room": null,
            "reasonText": null,
            "recurrenceGroupId": null,
            "createdVia": "STAFF",
            "cancelReason": null,
            "checkedInAt": null,
            "createdAt": "2026-08-01T08:00:00.000Z",
            "updatedAt": "2026-08-01T08:00:00.000Z",
        });
        put(&mut visit, different);
        self.visits.push(visit);
        id
    }

    /// Tells the API what there is now.
    pub fn tells(&self) {
        for (path, rows) in [
            (FACILITIES, &self.sites),
            (USERS, &self.clinicians),
            (PATIENTS, &self.patients),
            (APPOINTMENTS, &self.visits),
        ] {
            self.api.answers("GET", path, &rows_of(rows, rows.len()));
        }
    }

    /// Opens a page of it.
    pub async fn open(&mut self, address: &str) {
        self.tells();
        self.visitor.open(address).await;
    }

    /// Sets the clock. Whoever was here has been away for too long or has not come yet, so somebody signs in again.
    pub fn is_at(&mut self, now: &str) {
        self.server.is_at(now.parse().unwrap());
        self.visitor = self.server.signed_in("front-desk");
    }

    /// The page as it is sent, for what nobody reads: a place, a colour.
    pub async fn source(&mut self, address: &str) -> String {
        self.tells();
        let request = Request::get(address).body(String::new()).unwrap();
        let answer = self.visitor.send(request).await;
        String::from_utf8(answer.into_body()).unwrap()
    }

    /// Sends a form that no page of ours has, and gives the status and the page of the answer.
    pub async fn sends(&mut self, address: &str, fields: &str) -> (u16, String) {
        let request = Request::post(address)
            .header("sec-fetch-site", "same-origin")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(fields.to_owned());
        let answer = self.visitor.send(request.unwrap()).await;
        let status = answer.status().as_u16();
        (status, String::from_utf8(answer.into_body()).unwrap())
    }

    /// The grid of the day.
    pub fn grid(&self) -> Element<'_> {
        self.visitor.find(Role::Region.named("Day view grid"))
    }

    /// What stands beside the page.
    pub fn rail(&self) -> Element<'_> {
        self.visitor.find(Role::Complementary)
    }

    /// What was asked about the visits last, behind the question mark.
    pub fn asked(&self) -> String {
        let asked = self.api.took("GET", APPOINTMENTS).address;
        let (_, query) = asked.split_once('?').unwrap();
        query.replace("%3A", ":")
    }

    /// Whether nobody has asked about the visits at the other sites.
    pub fn asks_for_one_site(&self) -> bool {
        let asked = self.api.asked();
        let mut asked = asked
            .iter()
            .filter(|asked| asked.address.starts_with(APPOINTMENTS));
        asked.all(|asked| asked.address.contains("facilityId="))
    }

    /// Says where somebody works most who may see every site.
    pub fn works_at(&self, site: Option<&str>) {
        self.may_see(site, None);
    }

    /// Says where somebody works most, and which sites they may see.
    pub fn may_see(&self, main: Option<&str>, sites: Option<&[&str]>) {
        let me = json!({
            "roles": ["front-desk"],
            "permissions": [],
            "userId": null,
            "primaryFacilityId": main,
            "facilityIds": sites,
        });
        self.api.answers("GET", ME, &me);
    }
}

/// Some rows out of so many, as the API sends them.
pub fn rows_of(rows: &[Value], total: usize) -> Value {
    json!({
        "data": rows,
        "page": { "page": 1, "pageSize": 100, "total": total, "totalPages": 1 },
    })
}

/// A site, with everything in `different` in place of what it would have.
pub fn site(different: Value) -> Value {
    let mut site = json!({
        "id": SITE,
        "name": "Cedar Test Clinic",
        "code": "CEDAR",
        "npi": null,
        "posCode": null,
        "timezone": "Etc/UTC",
        "address": {
            "line1": null, "line2": null, "city": null, "state": null, "postalCode": null, "country": "US",
        },
        "phone": null,
        "active": true,
        "createdAt": "2026-01-02T03:04:05.000Z",
        "updatedAt": "2026-01-02T03:04:05.000Z",
    });
    put(&mut site, different);
    site
}

/// Somebody who sees patients, with everything in `different` in place of what they would have.
pub fn clinician(id: &str, given: &str, family: &str, different: Value) -> Value {
    let mut clinician = json!({
        "id": id,
        "email": format!("{}@example.org", family.to_lowercase()),
        "givenName": given,
        "familyName": family,
        "credential": "MD",
        "npi": null,
        "taxonomyCode": null,
        "isProvider": true,
        "locale": "en",
        "status": "ACTIVE",
        "lastLoginAt": null,
        "createdAt": "2026-01-02T03:04:05.000Z",
        "updatedAt": "2026-01-02T03:04:05.000Z",
    });
    put(&mut clinician, different);
    clinician
}

/// What the API says when it refuses something.
pub fn problem(status: u16, detail: &str) -> Value {
    json!({
        "type": "about:blank",
        "title": "Refused",
        "status": status,
        "detail": detail,
        "instance": "/",
        "traceId": "a-request-of-a-test",
    })
}
