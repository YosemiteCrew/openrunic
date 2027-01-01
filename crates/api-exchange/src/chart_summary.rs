//! The chart of a patient as a document for another practice: a Continuity of Care Document.
//!
//! Whoever receives it decides about somebody they have never seen, with nothing else to go by. So it says
//! only what is so. What did not happen, what turned out to be wrong and what was entered by mistake is not in
//! it. What nobody was sure of says that. And a section that was left out says that it was, because one that is
//! empty means the opposite: that there is nothing.

use openrunic_api_core::{
    About, Caller, Event, Id, Json, Method, Permission, Problem, Route, needs,
    screening::only_prescribed,
};
use openrunic_ccda as ccda;
use openrunic_ccda::{CodedValue, Gap, SectionName, Status, Timestamp};
use openrunic_database::{
    Filter, Order,
    tables::{
        Table,
        clinical::{
            AllergyClinicalStatus, AllergyCriticality, AllergyIntolerance, Condition,
            ConditionClinicalStatus, ConditionVerificationStatus, Encounter, EncounterClass,
            EncounterStatus, Immunization, ImmunizationStatus, MedicationRequest,
            MedicationRequestStatus, MedicationStatement, MedicationStatementStatus, Observation,
            ObservationCategory, ObservationStatus, ReactionSeverity,
        },
        orders::{
            AbnormalFlag, DiagnosticReport, DiagnosticReportStatus, Referral, ReferralStatus,
            ResultObservation, ServiceRequest, ServiceRequestStatus,
        },
        practice::{Facility, Organisation, User},
        registration::{AdministrativeGender, Patient, SensitivityClass},
    },
};
use openrunic_fhir::system;
use openrunic_schema::{Instant, Measured};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::path;

/// The chart of a patient as a document.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct ChartSummary {
    /// The document, as XML.
    pub document: String,
    /// The sections of which something is not in it because whoever asked may not see it, such as `results`. The
    /// document says so too.
    pub withheld: Vec<String>,
}

pub(crate) fn routes() -> Vec<Route> {
    let write = Route::new(
        Method::GET,
        path::chart_summary("{id}"),
        needs(Permission::PatientRead, write),
        About {
            operation: "getPatientCcd",
            tag: "patients",
            summary: "Assemble the patient's chart as a C-CDA document.",
            description: "Builds a Continuity of Care Document from the record and returns it as XML. A CCD \
                crosses every clinical aggregate at once, and each of those has its own permission on its \
                own routes, so each section is included only where the caller holds that permission - and \
                `withheld` names the ones that were not. A section silently missing is indistinguishable \
                from a section that is empty, and those mean opposite things to the clinician receiving it. \
                It names `encounters` also when some were at a site without a grant: the section has the \
                others then, and says that there are more. \
                What did not happen or was entered in error is not in the document, and a problem that is \
                not confirmed says so. A result that is not final is not in it either, and its section says \
                that more is recorded. The medications are those on the patient's list, and what this \
                practice has prescribed, unless the list has it already or has said since then that the \
                patient does not take it. An entry of the list that ended before the prescription is \
                about an earlier time, and both are in the document.",
            answers: &[(
                200,
                "The document, and the sections this caller may not see.",
            )],
        },
    );
    vec![
        write
            .id_is("Patient id (UUIDv7).")
            .says(403, "The role lacks patient.read.")
            .says(404, "No such patient."),
    ]
}

/// What it takes to see each section anywhere else.
///
/// The document has all of them in one place, so without this somebody who may not see results would get
/// them in a form that looks like any other summary.
const SECTIONS: [(SectionName, &[Permission]); 9] = [
    (SectionName::Allergies, &[Permission::EncounterRead]),
    (SectionName::Medications, &[Permission::EncounterRead]),
    (SectionName::Problems, &[Permission::EncounterRead]),
    // Some come from a laboratory, and some the practice has measured itself.
    (
        SectionName::Results,
        &[Permission::ResultRead, Permission::EncounterRead],
    ),
    (SectionName::Vitals, &[Permission::EncounterRead]),
    (SectionName::Immunisations, &[Permission::EncounterRead]),
    (SectionName::Encounters, &[Permission::EncounterRead]),
    (SectionName::Plan, &[Permission::OrderRead]),
    (SectionName::SocialHistory, &[Permission::EncounterRead]),
];

async fn write(caller: &mut Caller, Id(id): Id) -> Result<Json<ChartSummary>, Problem> {
    let patient = caller.read::<Patient>(id).await?;
    let (mut included, mut withheld) = (Vec::new(), Vec::new());
    for (section, permissions) in SECTIONS {
        if permissions.iter().all(|permission| caller.may(*permission)) {
            included.push(section);
        } else {
            withheld.push(section);
        }
    }

    let custodian = custodian(caller, &patient).await?;
    let mut document = ccda::Document {
        // Every document is one of its own, also the second one of the same chart on the same day.
        id: Some(ccda::Id::unique(Uuid::now_v7().to_string())),
        title: "Continuity of Care Document".to_owned(),
        effective_at: Some(moment(caller.now())),
        confidentiality: Some(match patient.sensitivity_class {
            SensitivityClass::Normal => ccda::Confidentiality::Normal,
            SensitivityClass::Restricted => ccda::Confidentiality::Restricted,
            SensitivityClass::VeryRestricted => ccda::Confidentiality::VeryRestricted,
        }),
        patient: person(&patient, &custodian),
        author: author(caller, &patient).await?,
        custodian,
        ..ccda::Document::default()
    };
    let theirs = Filter::default().is("patientId", id);
    let whole = withheld.iter().map(|section| (*section, Gap::Everything));
    let mut gaps: Vec<_> = whole.collect();
    for section in &included {
        match section {
            SectionName::Allergies => document.allergies = allergies(caller, &theirs).await?,
            SectionName::Medications => {
                document.medications = medicines(caller, id, &theirs).await?;
            }
            SectionName::Problems => document.problems = problems(caller, &theirs).await?,
            SectionName::Results => document.results = results(caller, &theirs).await?,
            SectionName::Vitals => document.vitals = vitals(caller, &theirs).await?,
            SectionName::Immunisations => document.immunisations = doses(caller, &theirs).await?,
            SectionName::Encounters => {
                let real = took_place(&theirs);
                document.encounters = visits(caller, &real).await?;
                if caller.leaves_out::<Encounter>(&real).await? {
                    gaps.push((*section, Gap::Something));
                    withheld.push(*section);
                }
            }
            SectionName::Plan => document.plan = plan(caller, &theirs).await?,
            SectionName::SocialHistory => document.social_history = habits(caller, &theirs).await?,
        }
        if !kinds(*section).is_empty() && is_awaited(caller, &theirs, *section).await? {
            gaps.push((*section, Gap::Something));
        }
    }

    let names = |sections: &[SectionName]| sections.iter().map(SectionName::to_string).collect();
    let (included, left_out): (Vec<String>, Vec<String>) = (names(&included), names(&withheld));
    let mut metadata = json!({ "sections": included });
    if let (Some(metadata), false) = (metadata.as_object_mut(), left_out.is_empty()) {
        metadata.insert("withheld".to_owned(), json!(left_out));
    }
    // That these rows were read is written down by itself. That they left as a document is not.
    caller.note(Event {
        action: "ccd.generated",
        target: Patient::NAME,
        id: id.to_string(),
        chart: Some(id),
        facility: None,
        metadata,
    });
    Ok(Json(ChartSummary {
        document: document.write(&gaps),
        withheld: left_out,
    }))
}

fn moment(at: Instant) -> Timestamp {
    Timestamp::from(*at)
}

fn unique(id: Uuid) -> Option<ccda::Id> {
    Some(ccda::Id::unique(id.to_string()))
}

/// Whom to ask about the document: the site the patient belongs to, or else the practice itself.
async fn custodian(caller: &mut Caller, patient: &Patient) -> Result<ccda::Organisation, Problem> {
    let facility = match patient.primary_facility_id {
        Some(id) => caller.find::<Facility>(id).await?,
        None => None,
    };
    if let Some(facility) = facility {
        return Ok(ccda::Organisation {
            id: unique(facility.id),
            name: facility.name,
            phone: facility.phone,
            address: Some(ccda::Address {
                line1: facility.address_line1,
                line2: facility.address_line2,
                city: facility.city,
                state: facility.state,
                postal_code: facility.postal_code,
                country: Some(facility.country),
            }),
        });
    }
    let practice = caller.principal().practice;
    let practice = caller.read::<Organisation>(practice).await?;
    Ok(ccda::Organisation {
        id: unique(practice.id),
        name: practice.name,
        ..ccda::Organisation::default()
    })
}

/// Who put the document together, which is whoever asked for it, and not the clinician whose notes it is
/// made of. That one has never seen it.
async fn author(caller: &mut Caller, patient: &Patient) -> Result<ccda::Author, Problem> {
    let who = caller.principal();
    let mut author = ccda::Author {
        id: Some(ccda::Id::unique(who.subject.clone())),
        family_name: who.name.clone().unwrap_or_default(),
        ..ccda::Author::default()
    };
    if who.own_chart.is_some() {
        author.given_name.clone_from(&patient.given_name);
        author.family_name.clone_from(&patient.family_name);
    } else if let Some(id) = caller.staff().await?
        && let Some(user) = caller.find::<User>(id).await?
    {
        author.given_name = user.given_name;
        author.family_name = user.family_name;
        author.npi = user.npi;
    }
    Ok(author)
}

fn person(patient: &Patient, custodian: &ccda::Organisation) -> ccda::Patient {
    // The number is one of the practice's own, so it says which practice gave it out.
    let issuer = custodian.id.as_ref().map(|id| id.root.clone());
    ccda::Patient {
        id: unique(patient.id),
        mrn: issuer.map(|issuer| ccda::Id::issued(issuer, patient.mrn.clone())),
        given_name: patient.given_name.clone(),
        family_name: patient.family_name.clone(),
        birth_date: Some(*patient.birth_date),
        gender: match patient.sex_at_birth {
            AdministrativeGender::Male => ccda::Gender::Male,
            AdministrativeGender::Female => ccda::Gender::Female,
            AdministrativeGender::Other => ccda::Gender::Other,
            // That nobody has asked is something else than the answer "neither".
            AdministrativeGender::Unknown => ccda::Gender::Unknown,
        },
        language: Some(patient.language_code.clone()),
        address: Some(ccda::Address {
            line1: patient.address_line1.clone(),
            line2: patient.address_line2.clone(),
            city: patient.city.clone(),
            state: patient.state.clone(),
            postal_code: patient.postal_code.clone(),
            country: Some(patient.country.clone()),
        }),
        phone: patient.phone_mobile.clone(),
        email: patient.email.clone(),
    }
}

/// The names under which a chart can have a code system, and the OID that a document has for it.
const CODE_SYSTEMS: [(&[&str], &str); 10] = [
    (
        &[system::ICD_10_CM, "ICD-10-CM", "ICD10CM"],
        ccda::ICD_10_CM.oid,
    ),
    (
        &["http://hl7.org/fhir/sid/icd-9-cm", "ICD-9-CM", "ICD9CM"],
        "2.16.840.1.113883.6.103",
    ),
    (
        &[system::SNOMED, "SNOMED CT", "SNOMED"],
        ccda::SNOMED_CT.oid,
    ),
    (&[system::RXNORM, "RxNorm"], ccda::RXNORM.oid),
    (&[system::LOINC, "LOINC"], ccda::LOINC.oid),
    (&[system::CVX, "CVX"], ccda::CVX.oid),
    (&["http://www.ama-assn.org/go/cpt", "CPT"], ccda::CPT.oid),
    (&[system::NDC, "NDC"], "2.16.840.1.113883.6.69"),
    (
        &["http://fdasis.nlm.nih.gov", "UNII"],
        "2.16.840.1.113883.4.9",
    ),
    (
        &["http://ncimeta.nci.nih.gov", "NCI"],
        "2.16.840.1.113883.3.26.1.1",
    ),
];

/// The OID of a code system. None is one that nobody but this practice knows.
fn oid(code_system: &str) -> Option<&str> {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let own = code_system.strip_prefix("urn:oid:").unwrap_or(code_system);
    if own.contains('.') && own.split('.').all(digits) {
        return Some(own);
    }
    CODE_SYSTEMS.into_iter().find_map(|(names, oid)| {
        let named = |name: &&str| name.eq_ignore_ascii_case(code_system);
        names.iter().any(named).then_some(oid)
    })
}

/// A code or a unit without the blanks that somebody has copied along with it. No list has it with them.
fn tidy(code: Option<String>) -> Option<String> {
    let code = code.map(|code| code.trim().to_owned());
    code.filter(|code| !code.is_empty())
}

/// A value of the chart.
///
/// A code whose system nobody can name goes out in words only. A receiver looks it up wherever it thinks it
/// belongs, and finds something else there.
fn coded(code: Option<String>, code_system: Option<&str>, display: String) -> CodedValue {
    match (tidy(code), code_system.map(str::trim).and_then(oid)) {
        (Some(code), Some(system)) => CodedValue::coded(code, system, display),
        _ => CodedValue::named(display),
    }
}

/// The words for something with a remark behind them, so that nobody can read the one without the other.
fn remarked(display: &str, remark: &str) -> String {
    format!("{display} ({remark})")
}

/// What happened, and how bad it was. The document has no other place for the second, and "unable to assess" stands beside
/// it: that is how bad the next time may be.
fn reaction(text: Option<String>, severity: Option<ReactionSeverity>) -> Option<String> {
    let Some(severity) = severity else {
        return text;
    };
    let severity = match severity {
        ReactionSeverity::Mild => "mild",
        ReactionSeverity::Moderate => "moderate",
        ReactionSeverity::Severe => "severe",
    };
    let text = tidy(text).unwrap_or_else(|| "Reaction not described".to_owned());
    Some(remarked(&text, severity))
}

async fn allergies(caller: &mut Caller, theirs: &Filter) -> Result<Vec<ccda::Allergy>, Problem> {
    let rows: Vec<AllergyIntolerance> = caller.all(theirs, &[Order::Falling("recordedAt")]).await?;
    let allergy = |row: AllergyIntolerance| ccda::Allergy {
        id: unique(row.id),
        substance: coded(
            row.substance_code,
            // Medicines are written down with codes of RxNorm, and are compared with them as such.
            row.substance_code_system
                .as_deref()
                .or(Some(system::RXNORM)),
            row.substance_display,
        ),
        reaction: reaction(row.reaction_text, row.severity),
        // That nobody could tell how bad it is does not make it harmless.
        criticality: Some(match row.criticality {
            AllergyCriticality::High => ccda::Criticality::High,
            AllergyCriticality::Low => ccda::Criticality::Low,
            AllergyCriticality::UnableToAssess => ccda::Criticality::UnableToAssess,
        }),
        status: match row.clinical_status {
            AllergyClinicalStatus::Active => Status::Active,
            AllergyClinicalStatus::Inactive | AllergyClinicalStatus::Resolved => Status::Completed,
        },
        onset: row.onset_date.map(|day| *day),
    };
    Ok(rows.into_iter().map(allergy).collect())
}

/// The list of their medicines, and after it what this practice has prescribed and the list does not have.
async fn medicines(
    caller: &mut Caller,
    patient: Uuid,
    theirs: &Filter,
) -> Result<Vec<ccda::Medication>, Problem> {
    use MedicationStatementStatus::{
        Active, Completed, EnteredInError, Intended, NotTaken, OnHold, Stopped, Unknown,
    };
    let rows: Vec<MedicationStatement> =
        caller.all(theirs, &[Order::Falling("reportedAt")]).await?;
    let prescribed = only_prescribed(caller, patient, &rows, &[]).await?;
    let medicine = |row: MedicationStatement| {
        let status = match row.status {
            // Nobody has taken any of these.
            EnteredInError | Intended | NotTaken => return None,
            // As long as nobody knows, the next prescriber has to reckon with it.
            Active | Unknown => Status::Active,
            Completed => Status::Completed,
            Stopped => Status::Aborted,
            OnHold => Status::Suspended,
        };
        let display = if row.status == Unknown {
            remarked(&row.display, "not known whether it is still taken")
        } else {
            row.display
        };
        Some(ccda::Medication {
            id: unique(row.id),
            medication: coded(row.rxnorm_code, Some(system::RXNORM), display),
            sig: row.sig_text,
            status,
            start: row.effective_start.map(|day| *day),
            end: row.effective_end.map(|day| *day),
        })
    };
    let prescription = |row: MedicationRequest| ccda::Medication {
        id: unique(row.id),
        medication: coded(row.rxnorm_code, Some(system::RXNORM), row.display),
        sig: Some(row.sig_text),
        status: match row.status {
            MedicationRequestStatus::OnHold => Status::Suspended,
            _ => Status::Active,
        },
        start: Some(*row.written_at.day()),
        end: None,
    };
    let listed = rows.into_iter().filter_map(medicine);
    Ok(listed
        .chain(prescribed.into_iter().map(prescription))
        .collect())
}

async fn problems(caller: &mut Caller, theirs: &Filter) -> Result<Vec<ccda::Problem>, Problem> {
    use ConditionVerificationStatus::{
        Confirmed, Differential, EnteredInError, Provisional, Refuted, Unconfirmed,
    };
    let rows: Vec<Condition> = caller.all(theirs, &[Order::Falling("recordedAt")]).await?;
    let problem = |row: Condition| {
        let display = match row.verification_status {
            // It turned out that they do not have it.
            Refuted | EnteredInError => return None,
            Confirmed => row.display,
            // The document has no other place for this, and without it a suspicion would be a diagnosis.
            Unconfirmed | Provisional | Differential => remarked(&row.display, "not confirmed"),
        };
        let status = match row.clinical_status {
            // What has come back is there again.
            ConditionClinicalStatus::Active
            | ConditionClinicalStatus::Recurrence
            | ConditionClinicalStatus::Relapse => Status::Active,
            ConditionClinicalStatus::Inactive
            | ConditionClinicalStatus::Remission
            | ConditionClinicalStatus::Resolved => Status::Completed,
        };
        // Whoever reads the document takes a problem with an end for one that is over. One that has come back can still
        // have its end when that was before 0.6.0.
        let end = row.abatement_date.filter(|_| status == Status::Completed);
        Some(ccda::Problem {
            id: unique(row.id),
            problem: coded(Some(row.code), Some(&row.code_system), display),
            status,
            onset: row.onset_date.map(|day| *day),
            resolved: end.map(|day| *day),
        })
    };
    Ok(rows.into_iter().filter_map(problem).collect())
}

/// What the practice itself observes and this section has.
fn kinds(section: SectionName) -> &'static [ObservationCategory] {
    match section {
        SectionName::Results => &[ObservationCategory::Laboratory],
        SectionName::Vitals => &[ObservationCategory::VitalSigns],
        SectionName::SocialHistory => &[
            ObservationCategory::SocialHistory,
            ObservationCategory::Sdoh,
        ],
        _ => &[],
    }
}

/// Whether something of this section has been found that is not final yet. It is not in the document, because it can still
/// turn out differently. But the section must not say then that nothing was found, or that this is all.
async fn is_awaited(
    caller: &mut Caller,
    theirs: &Filter,
    section: SectionName,
) -> Result<bool, Problem> {
    let observed = theirs
        .clone()
        .is_one_of("category", kinds(section))
        .is("status", ObservationStatus::Preliminary);
    let is_observed = caller.knows_of::<Observation>(&observed).await?;
    if is_observed || section != SectionName::Results {
        return Ok(is_observed);
    }
    let reports = theirs.clone().is_one_of(
        "status",
        [
            DiagnosticReportStatus::Partial,
            DiagnosticReportStatus::Preliminary,
        ],
    );
    let in_a_final_one = theirs
        .clone()
        .is("status", ObservationStatus::Preliminary)
        .whose::<DiagnosticReport>("diagnosticReportId", released(theirs));
    Ok(caller.knows_of::<DiagnosticReport>(&reports).await?
        || caller
            .knows_of::<ResultObservation>(&in_a_final_one)
            .await?)
}

/// The states in which a measurement is what the laboratory or the practice stands by.
const SETTLED: [ObservationStatus; 3] = [
    ObservationStatus::Final,
    ObservationStatus::Amended,
    ObservationStatus::Corrected,
];

/// A number as a person writes it, or else the words, or else yes or no, or else the code. What stands beside a number goes
/// out as well: the words, or else the code. It can come from how the laboratory reads it, too.
fn value(
    number: Option<f64>,
    unit: Option<&str>,
    text: Option<String>,
    yes: Option<bool>,
    code: Option<String>,
    read_as: Option<&str>,
) -> Option<String> {
    let Some(number) = number else {
        let text = text.filter(|text| !text.trim().is_empty());
        let yes = yes.map(|yes| if yes { "Yes" } else { "No" }.to_owned());
        return text.or(yes).or(code);
    };
    let measured = Measured {
        number,
        words: text.as_deref().or(code.as_deref()),
        unit,
        code: read_as,
    };
    Some(measured.as_text())
}

/// What is normal, in the words of the laboratory or else from its two limits.
fn range(text: Option<String>, low: Option<f64>, high: Option<f64>) -> Option<String> {
    text.or_else(|| match (low, high) {
        (Some(low), Some(high)) => Some(format!("{low} - {high}")),
        (Some(low), None) => Some(format!(">= {low}")),
        (None, Some(high)) => Some(format!("<= {high}")),
        (None, None) => None,
    })
}

/// The reports that are final.
fn released(theirs: &Filter) -> Filter {
    theirs.clone().is_one_of(
        "status",
        [
            DiagnosticReportStatus::Final,
            DiagnosticReportStatus::Amended,
            DiagnosticReportStatus::Corrected,
            DiagnosticReportStatus::Appended,
        ],
    )
}

/// What is final. What is not can still turn out differently, and the document has no place to say so.
async fn results(caller: &mut Caller, theirs: &Filter) -> Result<Vec<ccda::Panel>, Problem> {
    let latest_first = [Order::Falling("issuedAt")];
    let reports: Vec<DiagnosticReport> = caller.all(&released(theirs), &latest_first).await?;
    let measured: Vec<ResultObservation> =
        caller.parts(&reports, &[Order::Rising("sequence")]).await?;
    let mut panels = Vec::new();
    for report in reports {
        let of_this = measured
            .iter()
            .filter(|one| one.diagnostic_report_id == report.id && SETTLED.contains(&one.status));
        let mut observations: Vec<_> = of_this.cloned().map(measurement).collect();
        // What an imaging study or a biopsy has found is nowhere but in here. What the practice has written about it is
        // not a part of the report, and says so.
        let signed = report.reviewed_at.map(moment);
        let texts = [
            ("Report", report.narrative, None),
            ("Note for the record", report.review_note, signed),
        ];
        for (name, text, effective_at) in texts {
            observations.extend(text.map(|text| ccda::Observation {
                id: None,
                code: CodedValue::named(name),
                value: Some(text),
                unit: None,
                effective_at,
                interpretation: None,
                reference_range: None,
            }));
        }
        let panel = coded(Some(report.code), Some(&report.code_system), report.display);
        // One with nothing in it is not read by anybody. That there is a report has to be seen all the same.
        if observations.is_empty() {
            observations.push(ccda::Observation {
                id: None,
                code: panel.clone(),
                value: None,
                unit: None,
                effective_at: None,
                interpretation: None,
                reference_range: None,
            });
        }
        panels.push(ccda::Panel {
            id: unique(report.id),
            panel,
            effective_at: Some(moment(report.effective_at.unwrap_or(report.issued_at))),
            observations,
        });
    }
    // What the practice has measured itself, such as the sugar in a drop of blood, is in no report.
    let measured = observed(caller, theirs, SectionName::Results).await?;
    panels.extend(rounds(&measured, "Laboratory results"));
    Ok(panels)
}

/// What was looked for. A laboratory can have codes of its own, and nobody else knows those, so the one of LOINC
/// goes out when there is one.
fn looked_for(
    loinc: Option<String>,
    code: String,
    code_system: &str,
    display: String,
) -> CodedValue {
    match loinc {
        Some(loinc) => coded(Some(loinc), Some(system::LOINC), display),
        None => coded(Some(code), Some(code_system), display),
    }
}

fn measurement(row: ResultObservation) -> ccda::Observation {
    // A laboratory can say that a value is far from normal without a code for how far.
    let flag = match row.abnormal_flag {
        AbnormalFlag::Normal => None,
        AbnormalFlag::Abnormal => Some("A".to_owned()),
        AbnormalFlag::Critical => Some("AA".to_owned()),
    };
    ccda::Observation {
        id: unique(row.id),
        code: looked_for(row.loinc_code, row.code, &row.code_system, row.display),
        value: value(
            row.value_number,
            row.unit.as_deref(),
            row.value_text,
            None,
            row.value_code,
            row.interpretation_code.as_deref(),
        ),
        unit: row.unit,
        effective_at: Some(moment(row.effective_at)),
        interpretation: tidy(row.interpretation_code).or(flag),
        reference_range: range(
            row.reference_range_text,
            row.reference_low,
            row.reference_high,
        ),
    }
}

/// What the practice itself has observed for this section, the latest first.
///
/// The document has a place for four of them. What was found by examining somebody, with a questionnaire, in an
/// image, by a procedure or in a therapy, and how active they are, has none.
async fn observed(
    caller: &mut Caller,
    theirs: &Filter,
    section: SectionName,
) -> Result<Vec<Observation>, Problem> {
    let settled = theirs
        .clone()
        .is_one_of("category", kinds(section))
        .is_one_of("status", SETTLED);
    let order = [Order::Falling("effectiveAt"), Order::Rising("display")];
    caller.all(&settled, &order).await
}

async fn vitals(caller: &mut Caller, theirs: &Filter) -> Result<Vec<ccda::Panel>, Problem> {
    let mut measured = observed(caller, theirs, SectionName::Vitals).await?;
    for row in &mut measured {
        // In the standard it is a number with a unit. With words in its value it would only be in the table.
        let Some(measured) = row.measured() else {
            continue;
        };
        // One that a sign takes back is no number, and stays in the table.
        if measured.sign().is_none()
            && !measured.is_unsettled()
            && let Some(words) = measured.beside()
        {
            row.display = remarked(&row.display, &words);
            row.value_text = None;
            row.value_code = None;
        }
    }
    Ok(rounds(&measured, "Vital signs"))
}

/// Observations, with everything that was taken at the same moment in one panel.
fn rounds(rows: &[Observation], name: &str) -> Vec<ccda::Panel> {
    let rounds = rows.chunk_by(|one, next| one.effective_at == next.effective_at);
    let panel = |round: &[Observation]| ccda::Panel {
        id: None,
        panel: CodedValue::named(name),
        effective_at: round.first().map(|one| moment(one.effective_at)),
        observations: round.iter().cloned().map(reading).collect(),
    };
    rounds.map(panel).collect()
}

fn reading(row: Observation) -> ccda::Observation {
    ccda::Observation {
        id: unique(row.id),
        code: looked_for(row.loinc_code, row.code, &row.code_system, row.display),
        value: value(
            row.value_number,
            row.unit.as_deref(),
            row.value_text,
            row.value_boolean,
            row.value_code,
            row.interpretation_code.as_deref(),
        ),
        unit: row.unit,
        effective_at: Some(moment(row.effective_at)),
        interpretation: tidy(row.interpretation_code),
        reference_range: range(None, row.reference_low, row.reference_high),
    }
}

/// Smoking, alcohol and the like, and whether somebody has a home, work and enough to eat.
async fn habits(
    caller: &mut Caller,
    theirs: &Filter,
) -> Result<Vec<ccda::SocialObservation>, Problem> {
    let rows = observed(caller, theirs, SectionName::SocialHistory).await?;
    let habit = |row: Observation| {
        let mut said = value(
            row.value_number,
            row.unit.as_deref(),
            row.value_text,
            row.value_boolean,
            row.value_code,
            row.interpretation_code.as_deref(),
        )?;
        // The document has no place for a unit here.
        if let (Some(_), Some(unit)) = (row.value_number, tidy(row.unit)) {
            said = format!("{said} {unit}");
        }
        Some(ccda::SocialObservation {
            id: unique(row.id),
            observation: looked_for(row.loinc_code, row.code, &row.code_system, row.display),
            value: CodedValue::named(said),
            effective_at: Some(moment(row.effective_at)),
        })
    };
    Ok(rows.into_iter().filter_map(habit).collect())
}

/// The vaccines that were given. One that was refused is written almost like one that was given, and
/// somebody who takes it for that leaves the patient without. One of which only the day is known goes out without a time.
async fn doses(caller: &mut Caller, theirs: &Filter) -> Result<Vec<ccda::Immunisation>, Problem> {
    let given = theirs.clone().is("status", ImmunizationStatus::Completed);
    let rows: Vec<Immunization> = caller
        .all(&given, &[Order::Falling("administeredAt")])
        .await?;
    let dose = |row: Immunization| ccda::Immunisation {
        id: unique(row.id),
        vaccine: coded(Some(row.cvx_code), Some(system::CVX), row.display),
        administered_at: Some(match row.administered_at.whole_day() {
            Some(day) => Timestamp::Date(*day),
            None => moment(row.administered_at),
        }),
        status: Status::Completed,
        lot_number: row.lot_number,
    };
    Ok(rows.into_iter().map(dose).collect())
}

/// The visits that have taken place, or are taking place.
fn took_place(theirs: &Filter) -> Filter {
    let real = [
        EncounterStatus::InProgress,
        EncounterStatus::OnHold,
        EncounterStatus::Completed,
    ];
    theirs.clone().is_one_of("status", real)
}

async fn visits(caller: &mut Caller, real: &Filter) -> Result<Vec<ccda::Encounter>, Problem> {
    let rows: Vec<Encounter> = caller.all(real, &[Order::Falling("startedAt")]).await?;
    let visit = |row: Encounter| ccda::Encounter {
        id: unique(row.id),
        kind: CodedValue::named(row.reason_text.unwrap_or_else(|| {
            let class = match row.class {
                EncounterClass::Ambulatory => "Ambulatory visit",
                EncounterClass::Virtual => "Virtual visit",
                EncounterClass::Home => "Home visit",
                EncounterClass::Field => "Field visit",
                EncounterClass::Emergency => "Emergency visit",
            };
            class.to_owned()
        })),
        started_at: Some(moment(row.started_at)),
        ended_at: row.ended_at.map(moment),
        facility: None,
    };
    Ok(rows.into_iter().map(visit).collect())
}

/// What is still to come: the orders that were signed and are not done, and the referrals whose appointment
/// is still ahead.
async fn plan(caller: &mut Caller, theirs: &Filter) -> Result<Vec<ccda::PlannedActivity>, Problem> {
    let open = theirs.clone().is_one_of(
        "status",
        [
            ServiceRequestStatus::Signed,
            ServiceRequestStatus::Transmitted,
            ServiceRequestStatus::InProgress,
        ],
    );
    let orders: Vec<ServiceRequest> = caller.all(&open, &[Order::Falling("requestedAt")]).await?;
    let order = |row: ServiceRequest| ccda::PlannedActivity {
        id: unique(row.id),
        activity: coded(Some(row.code), Some(&row.code_system), row.display),
        scheduled_for: row.scheduled_for.map(moment),
        status: Status::Active,
    };
    let mut plan: Vec<_> = orders.into_iter().map(order).collect();

    let ahead = theirs.clone().is_one_of(
        "status",
        [
            ReferralStatus::Sent,
            ReferralStatus::Accepted,
            ReferralStatus::Scheduled,
        ],
    );
    let referrals: Vec<Referral> = caller.all(&ahead, &[Order::Falling("sentAt")]).await?;
    let referral = |row: Referral| {
        let (specialty, practice) = (&row.specialty_display, &row.receiving_practice);
        ccda::PlannedActivity {
            id: unique(row.id),
            activity: CodedValue::named(format!("Referral to {specialty} at {practice}")),
            scheduled_for: row.scheduled_for.map(moment),
            status: Status::Active,
        }
    };
    plan.extend(referrals.into_iter().map(referral));
    Ok(plan)
}
