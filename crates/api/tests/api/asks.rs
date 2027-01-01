//! A request to every route, made from nothing but what is published about it. So a route that is added later is
//! tried without anybody thinking of it.
//!
//! Where the document does not say enough, [`besides`] adds what is missing. A route that needs a line there
//! says so by failing.

use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
};

use jiff::SignedDuration;
use openrunic_api_core::{
    Principal,
    axum::{body::Body, http::Request},
    testing::{Answered, Demo, Person},
};
use openrunic_database::tables::care::{CareTeam, CareTeamParticipant};
use openrunic_schema::Instant;
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// What the address of every route begins with.
const ROOT: &str = "/bff/v0";

/// Which list has the rows that a field names. Every other identifier is somebody who works there.
const NAMES: [(&str, &str); 26] = [
    ("appointmentId", "/appointments"),
    ("chargeItemId", "/charges"),
    ("claimId", "/claims"),
    ("coverageId", "/coverage"),
    ("diagnosticReportId", "/results"),
    ("encounterId", "/encounters"),
    ("facilityId", "/facilities"),
    ("formDefinitionId", "/forms/definitions"),
    ("formSubmissionId", "/forms/submissions"),
    ("immunisationIds", "/immunisations"),
    ("immunizationId", "/immunisations"),
    ("itemId", "/inventory/items"),
    ("lotId", "/inventory/lots"),
    ("lotIds", "/inventory/lots"),
    ("patientId", "/patients"),
    ("payerId", "/payers"),
    ("prescriptionId", "/medications/prescriptions"),
    ("primaryFacilityId", "/facilities"),
    ("remittanceId", "/remittances"),
    ("reportDocumentId", "/documents"),
    ("roleId", "/roles"),
    ("serviceRequestId", "/orders"),
    ("specimenId", "/specimens"),
    ("statementId", "/medications/statements"),
    ("supersededById", ANOTHER_DOCUMENT),
    ("witnessedById", ANOTHER_PERSON),
];

/// Where the second one of a kind is kept, for what needs two.
const ANOTHER_DOCUMENT: &str = "another document";
const ANOTHER_PERSON: &str = "another person";

/// Identifiers that are not asked with. Most name no row here: whoever sends one makes it up, or has it from another
/// program. Others name an earlier claim, and there is only one. A message ends the task that it answers, and the routes
/// that are about a task need one that is open.
const LEFT_OUT: [&str; 7] = [
    "participantId",
    "priorClaimId",
    "recurrenceGroupId",
    "secondaryOfId",
    "sourceEventId",
    "subjectId",
    "taskId",
];

/// Rows that are not made where they are listed, but by doing something else.
const MADE_BY: [(&str, &str); 3] = [
    ("/telehealth", "/appointments/{id}/telehealth"),
    ("/inventory/lots", "/inventory/receipts"),
    ("/medications/prescription-fills", "/inventory/dispenses"),
];

/// Rows whose own address does not begin with that of their list.
const FOUND_IN: [(&str, &str); 2] = [
    ("/messages", "/messages/threads/{id}/messages"),
    ("/portal/messages", "/messages/threads"),
];

/// What a body needs besides what the document says. A `null` takes a field out.
fn besides(ask: &str) -> Value {
    let half_an_hour_later = Instant::from(*long_ago() + SignedDuration::from_mins(30));
    match ask {
        "POST /patients" => json!({ "sexAtBirth": "FEMALE", "portalEnabled": true }),
        "POST /appointments" => json!({ "end": half_an_hour_later, "durationMinutes": 30 }),
        "POST /medications/prescriptions" => json!({
            "rxnormCode": "308189",
            "ndcCode": "0093-4155-73",
            "display": "Amoxicillin 500 mg oral capsule",
            "quantityUnit": "capsule",
            "daysSupply": 7,
            "pharmacyName": "Testville Pharmacy",
            "pharmacyNcpdpId": "1234567",
        }),
        // Its code stays, and so does the name beside it.
        "PATCH /medications/prescriptions/{id}" => {
            json!({ "display": "Amoxicillin 500 mg oral capsule" })
        }
        "POST /immunisations/registry/acknowledge" => {
            let answer = r"MSH|^~\&|IIS|OR|OPENRUNIC|SPR|20241018120000||ACK^V04^ACK|A1|T|2.5.1";
            // A dose that was changed after the registry was told stays as it is. So it is told after everything else here.
            let told = Instant::from(*Instant::now() + SignedDuration::from_hours(24));
            json!({ "acknowledgement": format!("{answer}\rMSA|AA|M1\r"), "reportedAt": told })
        }
        "POST /ccd/import" => {
            json!({ "document": r#"<ClinicalDocument xmlns="urn:hl7-org:v3"></ClinicalDocument>"# })
        }
        "POST /forms/definitions" => {
            json!({ "definition": one_question(), "status": "PUBLISHED" })
        }
        "PATCH /forms/definitions/{id}" => json!({ "definition": one_question() }),
        "POST /observations" => json!({ "valueText": "Never smoked" }),
        "POST /inventory/items" => json!({ "packSize": 10 }),
        _ => json!({}),
    }
}

/// A form is only published when it asks something.
fn one_question() -> Value {
    json!({ "fields": [{ "key": "hours", "type": "number", "label": "Hours of sleep" }] })
}

/// So long ago that no visit is a reason to open a chart any more.
fn long_ago() -> Instant {
    Instant::from(*Instant::now() - SignedDuration::from_hours(24 * 800))
}

/// Something a route is asked for.
///
/// What it is asked for is right in every way, so whoever is refused is refused because of who they are.
#[derive(Clone, Debug)]
pub struct Ask {
    /// `GET` and the like.
    pub method: String,
    /// The address as it is published, after the part that all have in common.
    pub route: String,
    /// The address that is asked.
    pub path: String,
    pub body: Option<Value>,
}

impl Ask {
    /// The route, the way a person would say it.
    pub fn name(&self) -> String {
        format!("{} {}", self.method, self.route)
    }

    /// Every identifier in it.
    pub fn ids(&self) -> BTreeSet<String> {
        let mut ids = ids_in(self.body.as_ref().unwrap_or_default());
        ids.extend(
            self.path
                .split(['/', '=', '&', '?'])
                .filter(is_id)
                .map(str::to_owned),
        );
        ids
    }

    /// The same request with a body that names another row in this field.
    pub fn naming(&self, field: &str, of: &str, instead: &str) -> Self {
        let mut other = self.clone();
        let named = &mut other.body.as_mut().unwrap()[field];
        *named = serde_json::from_str(&named.to_string().replace(of, instead)).unwrap();
        other
    }

    /// The same request with this in its address, instead of what may be there under the name.
    pub fn with(&self, name: &str, value: &str) -> Self {
        let (path, query) = self.path.split_once('?').unwrap_or((&self.path, ""));
        let is_another = |part: &&str| part.split('=').next() != Some(name);
        let parts = query.split('&').filter(is_another);
        let parts: String = parts.map(|part| format!("&{part}")).collect();
        Self {
            path: format!("{path}?{name}={value}{}", parts.trim_end_matches('&')),
            ..self.clone()
        }
    }

    /// The same list for every patient there is, when this is the one of a single patient.
    pub fn of_everybody(&self) -> Option<Self> {
        let (path, query) = self.path.split_once('?')?;
        let of_everybody = |part: &&str| !part.starts_with("patientId=");
        let whole: Vec<_> = query.split('&').filter(of_everybody).collect();
        let whole = Self {
            path: format!("{path}?{}", whole.join("&")),
            ..self.clone()
        };
        (whole.path != self.path).then_some(whole)
    }

    pub async fn of(&self, person: &Person<'_>) -> Answered {
        match (self.method.as_str(), &self.body) {
            // Whoever wants everything at once has to say that they come back for it.
            ("GET", _) if self.path.ends_with("$export") => {
                let request = Request::get(&self.path).header("prefer", "respond-async");
                person.send(request.body(Body::empty()).unwrap()).await
            }
            ("GET", _) => person.get(&self.path).await,
            ("DELETE", _) => {
                let request = Request::delete(&self.path).body(Body::empty());
                person.send(request.unwrap()).await
            }
            ("PATCH", body) => person.patch(&self.path, body).await,
            (_, Some(body)) => person.post(&self.path, body).await,
            (_, None) => person.post(&self.path, &json!({})).await,
        }
    }
}

fn is_id(text: &&str) -> bool {
    text.parse::<Uuid>().is_ok()
}

/// Every field of a body that names a row, with the row.
pub fn named_in(body: &Value) -> Vec<(String, String)> {
    let fields = body.as_object().into_iter().flatten();
    let named = |(field, value): (&String, &Value)| {
        let ids = ids_in(value).into_iter();
        ids.map(|id| (field.clone(), id)).collect::<Vec<_>>()
    };
    fields.flat_map(named).collect()
}

/// Every identifier in an answer or in a body.
pub fn ids_in(value: &Value) -> BTreeSet<String> {
    match value {
        Value::String(text) if is_id(&text.as_str()) => BTreeSet::from([text.clone()]),
        Value::Array(values) => values.iter().flat_map(ids_in).collect(),
        Value::Object(fields) => fields.values().flat_map(ids_in).collect(),
        _ => BTreeSet::new(),
    }
}

/// A patient with one of everything in the chart, and one of everything else a practice has.
pub struct Chart {
    /// Who looks after the patient, with every role and at every site.
    pub doctor: Principal,
    /// The patient, signed in to the portal.
    pub patient: Principal,
    /// One row of each list, by the address of the list.
    pub rows: BTreeMap<String, String>,
    /// Each of them as it was answered.
    told: BTreeMap<String, Value>,
    document: Value,
    made: Cell<u32>,
}

impl Chart {
    /// Writes it all down, through the API.
    pub async fn new(api: &Demo, doctor: Principal) -> Self {
        let person = api.signed_in(doctor.clone());
        let document = person.get("/openapi.json").await;
        let mut chart = Self {
            rows: BTreeMap::from([
                ("/users".to_owned(), doctor.subject.clone()),
                ("/facilities".to_owned(), doctor.facilities[0].to_string()),
            ]),
            told: BTreeMap::new(),
            document: serde_json::from_slice(&document.body).unwrap(),
            made: Cell::new(0),
            // What the portal asks for: the person who has signed in and the chart are the same.
            patient: Principal {
                practice: doctor.practice,
                ..api.principal("patient-portal")
            },
            doctor,
        };
        let patient = chart.ask("post", "/patients").unwrap();
        chart.make(&person, "/patients", &patient).await.unwrap();
        let patient = chart.rows["/patients"].parse().unwrap();
        chart.patient.own_chart = Some(patient);
        chart.patient.subject = chart.rows["/patients"].clone();
        chart.look_after(api, patient).await;
        let colleagues = person
            .get(&format!("{ROOT}/users"))
            .await
            .json::<Value>()
            .unwrap();
        let mut colleagues = ids_in(&colleagues["data"]);
        colleagues.remove(&chart.doctor.subject);
        chart
            .rows
            .insert(ANOTHER_PERSON.to_owned(), colleagues.pop_first().unwrap());

        let mut left = chart.makers();
        for list in chart.routes("get") {
            let is_made =
                left.iter().any(|(made, _)| *made == list) || chart.rows.contains_key(&list);
            if !list.contains("{id}") && !is_made {
                chart.find(&person, &list).await;
            }
        }
        let mut refused = Vec::new();
        loop {
            let before = left.len();
            let mut later = Vec::new();
            for (list, maker) in left {
                match chart.ask("post", &maker) {
                    Ok(ask) => refused.extend(chart.make(&person, &list, &ask).await.err()),
                    Err(_) => later.push((list, maker)),
                }
            }
            left = later;
            if left.len() == before {
                break;
            }
        }
        let one_more = chart.ask("post", "/documents").unwrap();
        refused.extend(chart.make(&person, ANOTHER_DOCUMENT, &one_more).await.err());
        assert!(refused.is_empty(), "{}", refused.join("\n"));
        chart
    }

    /// Makes the doctor a member of the care team.
    async fn look_after(&self, api: &Demo, patient: Uuid) {
        let practice = api.database.practice(self.doctor.practice).await.unwrap();
        let team = json!({ "patientId": patient, "status": "ACTIVE" });
        let team = practice.insert::<CareTeam>(&team).await.unwrap().id;
        let member = json!({
            "careTeamId": team,
            "patientId": patient,
            "memberType": "USER",
            "memberUserId": self.doctor.subject,
            "roleCode": "207Q00000X",
            "roleSystem": "http://nucc.org/provider-taxonomy",
        });
        practice
            .insert::<CareTeamParticipant>(&member)
            .await
            .unwrap();
        practice.commit().await.unwrap();
    }

    /// Every address there is for this method.
    fn routes(&self, method: &str) -> Vec<String> {
        let paths = self.document["paths"].as_object().unwrap();
        let there = paths
            .iter()
            .filter(|(_, methods)| methods.get(method).is_some());
        there
            .map(|(path, _)| path.strip_prefix(ROOT).unwrap().to_owned())
            .collect()
    }

    /// Every list that something can be added to, and where.
    fn makers(&self) -> Vec<(String, String)> {
        let lists = self.routes("get");
        let made = |route: String| lists.contains(&route).then(|| (route.clone(), route));
        let mut makers: Vec<_> = self.routes("post").into_iter().filter_map(made).collect();
        let is_asked_about = |list: &str| {
            !list.contains("{id}") || FOUND_IN.iter().any(|(_, found_in)| *found_in == list)
        };
        makers.retain(|(list, _)| is_asked_about(list) && !self.rows.contains_key(list));
        makers.extend(MADE_BY.map(|(list, maker)| (list.to_owned(), maker.to_owned())));
        makers
    }

    async fn make(&mut self, person: &Person<'_>, list: &str, ask: &Ask) -> Result<(), String> {
        let made = ask.of(person).await;
        if made.status == 501 {
            // It needs a partner, and there is none here.
            return Ok(());
        }
        if made.status != 201 {
            return Err(format!("{ask:?} is answered with {made}"));
        }
        if MADE_BY.iter().any(|(by, _)| *by == list) {
            self.find(person, list).await;
        } else {
            self.keep(list, made.json().unwrap());
        }
        Ok(())
    }

    /// The newest row of a list.
    async fn find(&mut self, person: &Person<'_>, list: &str) {
        let there = self.ask("get", list).unwrap().of(person).await;
        let there: Value = serde_json::from_slice(&there.body).unwrap_or_default();
        let rows = there["data"].as_array().into_iter().flatten();
        if let Some(newest) = rows.max_by_key(|row| row["id"].as_str()) {
            self.keep(list, newest.clone());
        }
    }

    fn keep(&mut self, list: &str, row: Value) {
        if let Some(id) = row["id"].as_str() {
            self.rows.insert(list.to_owned(), id.to_owned());
            self.told.insert(id.to_owned(), row);
        }
    }

    /// Everything that is in the chart: the patient, and what belongs to them or to something else in it.
    pub fn inside(&self) -> BTreeSet<String> {
        let mut inside = BTreeSet::from([self.rows["/patients"].clone()]);
        loop {
            let before = inside.len();
            for (id, row) in &self.told {
                let mut fields = row.as_object().into_iter().flatten();
                if fields.any(|(_, field)| field.as_str().is_some_and(|id| inside.contains(id))) {
                    inside.insert(id.clone());
                }
            }
            if inside.len() == before {
                return inside;
            }
        }
    }

    /// Everything that belongs to the first site, and the site.
    pub fn at_the_site(&self) -> BTreeSet<String> {
        let site = &self.rows["/facilities"];
        let there = self
            .told
            .iter()
            .filter(|(_, row)| row["facilityId"] == **site);
        there.map(|(id, _)| id).chain([site]).cloned().collect()
    }

    /// Who may ask that: the portal is for the patient, and everything else for the doctor.
    pub fn whoever_may(&self, ask: &Ask) -> &Principal {
        if ask.route.starts_with("/portal/") {
            &self.patient
        } else {
            &self.doctor
        }
    }

    /// One request to every route.
    ///
    /// Whoever declares an emergency has the chart open from then on, so that is the last one.
    pub fn asks(&self) -> Vec<Ask> {
        let methods = ["get", "patch", "post"].into_iter();
        let every = methods.flat_map(|method| {
            self.routes(method)
                .into_iter()
                .map(move |route| (method, route))
        });
        let mut asks: Vec<_> = every
            .filter_map(|(method, route)| self.ask(method, &route).ok())
            .collect();
        asks.sort_by_key(|ask| ask.route.ends_with("/break-glass"));
        asks
    }

    /// Everything that can be said in the address of this route, by name.
    pub fn parameters(&self, ask: &Ask) -> Vec<String> {
        let operation = &self.document["paths"][format!("{ROOT}{}", ask.route)];
        let parameters = &operation[ask.method.to_lowercase()]["parameters"];
        let parameters = parameters.as_array().into_iter().flatten();
        let in_question = parameters.filter(|parameter| parameter["in"] == "query");
        in_question
            .map(|parameter| parameter["name"].as_str().unwrap().to_owned())
            .collect()
    }

    /// How many routes there are.
    pub fn count(&self) -> usize {
        ["get", "patch", "post"]
            .map(|method| self.routes(method).len())
            .iter()
            .sum()
    }

    /// A request to this route about what is in the chart.
    ///
    /// # Errors
    ///
    /// The list that has nothing in it.
    fn ask(&self, method: &str, route: &str) -> Result<Ask, String> {
        let operation = &self.document["paths"][format!("{ROOT}{route}")][method];
        let method = method.to_uppercase();
        let mut path = format!("{ROOT}{route}");
        if let Some((list, _)) = route.split_once("/{id}") {
            let found_in = FOUND_IN.iter().find(|(address, _)| *address == list);
            let list = found_in.map_or(list, |(_, list)| *list);
            path = path.replacen("{id}", &self.row(list)?, 1);
        }
        let mut query = Vec::new();
        for parameter in operation["parameters"].as_array().into_iter().flatten() {
            let name = parameter["name"].as_str().unwrap();
            let is_wanted =
                parameter["required"] == true || ["patientId", "pageSize"].contains(&name);
            if parameter["in"] == "query" && is_wanted {
                let value = match (name, self.above(route, name)) {
                    ("pageSize", _) => json!("100"),
                    ("periodEnd", _) => json!(Instant::now()),
                    (_, Some(known)) => known,
                    _ => self.example(name, &parameter["schema"])?,
                };
                query.push(format!("{name}={}", value.as_str().unwrap()));
            }
        }
        if !query.is_empty() {
            path = format!("{path}?{}", query.join("&"));
        }
        let schema = &operation["requestBody"]["content"]["application/json"]["schema"];
        let mut body = None;
        if !schema.is_null() {
            let mut whole = self.example("", schema)?;
            if let (Some(whole), Value::Object(besides)) =
                (whole.as_object_mut(), besides(&format!("{method} {route}")))
            {
                whole.extend(besides);
                whole.retain(|_, value| !value.is_null());
            }
            body = Some(whole);
        }
        Ok(Ask {
            method,
            route: route.to_owned(),
            path,
            body,
        })
    }

    /// What the row says there that is in the list above this address: a code can be looked up that is known.
    fn above(&self, route: &str, field: &str) -> Option<Value> {
        let (list, _) = route.rsplit_once('/')?;
        self.told.get(self.rows.get(list)?)?.get(field).cloned()
    }

    /// The row that is there of this list.
    fn row(&self, list: &str) -> Result<String, String> {
        self.rows.get(list).cloned().ok_or_else(|| list.to_owned())
    }

    /// Something that a field with this name and this description can be. Of an object it is what has to be there
    /// and every identifier, and at least one field.
    fn example(&self, name: &str, schema: &Value) -> Result<Value, String> {
        if let Some(value) = schema.get("const") {
            return Ok(value.clone());
        }
        if let Some(values) = schema["enum"].as_array() {
            return Ok(values[0].clone());
        }
        if let Some(either) = schema["anyOf"].as_array().or(schema["oneOf"].as_array()) {
            return self.example(name, &either[0]);
        }
        let least = |limits: &str| schema[limits].as_f64();
        // What can be null as well says both, and null last.
        let kind = &schema["type"];
        Ok(
            match kind.as_str().or(kind[0].as_str()).unwrap_or("object") {
                "string" => match schema["format"].as_str() {
                    // Whoever makes something new may give it an identifier, and then it is one that nobody has.
                    Some("uuid") if name == "id" => json!(Uuid::now_v7()),
                    Some("uuid") => json!(self.named(name)?),
                    Some("date") => json!(long_ago().to_string()[..10]),
                    Some("date-time") => json!(long_ago()),
                    Some("email") => json!(format!("{}@example.org", self.word())),
                    Some(other) => panic!("nothing is known about a text that is a {other}"),
                    None => json!(self.text(schema)),
                },
                "boolean" => json!(true),
                "integer" => json!(least("minimum").map_or(1.0, |least| least.max(1.0)) as i64),
                "number" => json!(1),
                "array" => json!([self.example(name, &schema["items"])?]),
                _ => {
                    let required = schema["required"].as_array().into_iter().flatten();
                    let required: BTreeSet<_> = required.filter_map(Value::as_str).collect();
                    let mut fields = Map::new();
                    let mut first = None;
                    for (field, schema) in schema["properties"].as_object().into_iter().flatten() {
                        let is_id =
                            schema["format"] == "uuid" && !LEFT_OUT.contains(&field.as_str());
                        if required.contains(field.as_str()) || is_id {
                            fields.insert(field.clone(), self.example(field, schema)?);
                        } else if schema["format"] != "uuid" {
                            first = first.or(Some((field, schema)));
                        }
                    }
                    if let (true, Some((field, schema))) = (required.is_empty(), first) {
                        fields.insert(field.clone(), self.example(field, schema)?);
                    }
                    Value::Object(fields)
                }
            },
        )
    }

    /// The row that a field with this name can name.
    fn named(&self, field: &str) -> Result<String, String> {
        let list = NAMES.iter().find(|(name, _)| *name == field);
        self.row(list.map_or("/users", |(_, list)| *list))
    }

    /// A word that nobody has used yet.
    fn word(&self) -> String {
        self.made.set(self.made.get() + 1);
        format!("w{}", self.made.get())
    }

    fn text(&self, schema: &Value) -> String {
        match schema["pattern"].as_str() {
            Some("^[0-9a-f]{64}$") => format!("{:064x}", Uuid::now_v7().as_u128()),
            Some(pattern) if pattern.starts_with(r"^\d") => self.word().replace('w', "1"),
            _ => self.word(),
        }
    }
}
