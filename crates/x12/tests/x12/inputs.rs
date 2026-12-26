//! The synthetic inputs behind every encode golden file.
//!
//! Every identity here is obviously invented, and the usage indicator is `T` throughout, so a document
//! that escaped into a transport would be rejected as a test file rather than adjudicated.

use openrunic_x12::authorisation::{
    self, CertificationType, QuantityUnit, RequestCategory, Service,
};
use openrunic_x12::claim::{
    Assignment, BillingProvider, Claim, ClaimHeader, DependentPatient, LineAdjudication,
    OtherCoverage, ProviderIndividual, ReleaseOfInformation, ServiceFacility, ServiceLine,
    Submitter, Subscriber, UnitBasis,
};
use openrunic_x12::eligibility::{self, Dependent, Inquiry, Provider};
use openrunic_x12::{
    Adjustment, AdjustmentDetail, Cents, ClaimFrequency, ControlNumbers, Delimiters,
    EnvelopeOptions, Gender, NamedParty, PayerResponsibility, PersonName, PostalAddress,
    ServiceDates, SubscriberRelationship, TradingPartner, UsageIndicator,
};

use crate::{day, instant};

const CREATED: &str = "2026-03-16T14:05:00Z";

pub fn partner(id: &str) -> TradingPartner {
    TradingPartner {
        qualifier: "ZZ".into(),
        id: id.into(),
        application_id: id.into(),
    }
}

fn options(receiver: &str, interchange: u32, group: u32) -> EnvelopeOptions {
    EnvelopeOptions {
        sender: partner("CEDARHOLLOW"),
        receiver: partner(receiver),
        usage: UsageIndicator::Test,
        control_numbers: ControlNumbers {
            interchange,
            group,
            transaction_start: 1,
        },
        delimiters: Delimiters::default(),
    }
}

pub fn claim_options() -> EnvelopeOptions {
    options("ROUTINGSVC", 100_001, 1)
}

pub fn inquiry_options() -> EnvelopeOptions {
    options("NWMH1", 100_002, 2)
}

pub fn dependent_inquiry_options() -> EnvelopeOptions {
    options("NWMH1", 100_003, 3)
}

pub fn authorisation_options() -> EnvelopeOptions {
    options("NWMH1", 100_004, 4)
}

pub fn address(line1: &str, city: &str, postal_code: &str) -> PostalAddress {
    PostalAddress {
        line1: line1.into(),
        line2: None,
        city: city.into(),
        state: "VT".into(),
        postal_code: postal_code.into(),
        country_code: None,
    }
}

pub fn name(family: &str, given: &str) -> PersonName {
    PersonName {
        family: family.into(),
        given: given.into(),
        ..PersonName::default()
    }
}

fn testina() -> PersonName {
    PersonName {
        middle: Some("R".into()),
        ..name("PATIENTSSON", "TESTINA")
    }
}

fn home() -> PostalAddress {
    address("9 HAWTHORN LANE", "WESTFORD MILLS", "054520221")
}

fn payer() -> NamedParty {
    NamedParty {
        name: "NORTHWIND MUTUAL HEALTH".into(),
        identifier: "NWMH1".into(),
        address: Some(address("PO BOX 88120", "GRANITE FALLS", "056010120")),
    }
}

/// A one-unit service on the day every fixture is about.
fn service(sequence: usize, code: &str, charge: Cents, pointers: &[usize]) -> ServiceLine {
    ServiceLine {
        sequence,
        procedure_code: code.into(),
        modifiers: vec![],
        charge,
        units: 1.0,
        unit_basis: UnitBasis::Units,
        place_of_service_code: None,
        diagnosis_pointers: pointers.to_vec(),
        service_dates: ServiceDates {
            from: day("2026-03-12"),
            to: None,
        },
        line_control_number: Some(format!("LN0000001{sequence}")),
        prior_adjudication: None,
    }
}

/// The baseline every other claim is a variation of.
pub fn single_line() -> Claim {
    Claim {
        submitter: Submitter {
            name: "CEDAR HOLLOW BILLING".into(),
            identifier: "CHB0001".into(),
            contact_name: "ROSALIND FENWORTH".into(),
            contact_phone: "5085550137".into(),
            contact_email: None,
        },
        receiver: NamedParty {
            name: "CLAIMS ROUTING SERVICE".into(),
            identifier: "CRS0001".into(),
            address: None,
        },
        billing_provider: BillingProvider {
            organization_name: "CEDAR HOLLOW FAMILY PRACTICE".into(),
            npi: "1902874651".into(),
            tax_id: "861234567".into(),
            taxonomy_code: Some("207Q00000X".into()),
            address: address("412 LANTERN WAY", "WESTFORD MILLS", "054520114"),
        },
        subscriber: Subscriber {
            responsibility: PayerResponsibility::Primary,
            relationship: SubscriberRelationship::Myself,
            member_id: "NWMH445566".into(),
            group_number: Some("GRP7781".into()),
            group_name: None,
            claim_filing_code: "CI".into(),
            name: testina(),
            birth_date: Some(day("1984-03-11")),
            gender: Some(Gender::Female),
            address: Some(home()),
        },
        patient: None,
        payer: payer(),
        header: ClaimHeader {
            patient_control_number: "CLM00000001".into(),
            total_charge: 14_800,
            place_of_service_code: "11".into(),
            frequency: ClaimFrequency::Original,
            provider_signature_on_file: true,
            assignment: Assignment::Assigned,
            benefits_assigned: true,
            release_of_information: ReleaseOfInformation::SignedStatement,
            diagnosis_codes: vec!["M25511".into()],
            onset_date: None,
            prior_payer_claim_control_number: None,
        },
        lines: vec![ServiceLine {
            line_control_number: Some("LN00000001".into()),
            ..service(1, "99213", 14_800, &[1])
        }],
        rendering_provider: Some(ProviderIndividual {
            name: name("QUINTERO", "MARISOL"),
            npi: "1801234561".into(),
            taxonomy_code: Some("207Q00000X".into()),
        }),
        supervising_provider: None,
        service_facility: None,
        other_coverage: vec![],
        originator_transaction_id: "BATCH0001".into(),
        created: instant(CREATED),
    }
}

/// The baseline, with changes to the claim itself.
fn numbered(control_number: &str) -> Claim {
    let mut claim = single_line();
    claim.header.patient_control_number = control_number.into();
    claim
}

/// Modifiers, multi-unit dosing, a service that spans days and multi-pointer justification.
pub fn multiple_lines() -> Claim {
    let mut claim = numbered("CLM00000002");
    claim.header.total_charge = 33_150;
    claim.header.diagnosis_codes = ["M25511", "E119", "I10"].map(Into::into).to_vec();
    claim.header.onset_date = Some(day("2026-02-27"));
    claim.lines = vec![
        ServiceLine {
            modifiers: vec!["25".into()],
            ..service(1, "99214", 21_400, &[1, 2, 3])
        },
        ServiceLine {
            modifiers: vec!["RT".into(), "59".into()],
            ..service(2, "20610", 8_900, &[1])
        },
        service(3, "36415", 1_200, &[2]),
        ServiceLine {
            units: 3.0,
            place_of_service_code: Some("11".into()),
            service_dates: ServiceDates {
                from: day("2026-03-12"),
                to: Some(day("2026-03-14")),
            },
            ..service(4, "96372", 1_650, &[2])
        },
    ];
    claim
}

/// The patient is the subscriber's child, so the 2000C loop exists.
pub fn dependent_patient() -> Claim {
    let mut claim = numbered("CLM00000003");
    claim.subscriber.relationship = SubscriberRelationship::Child;
    claim.subscriber.birth_date = None;
    claim.subscriber.gender = None;
    claim.patient = Some(DependentPatient {
        name: name("PATIENTSSON", "JUNIPER"),
        birth_date: day("2016-07-02"),
        gender: Gender::Male,
        address: home(),
    });
    claim
}

pub fn adjustment(group_code: &str, details: &[(&str, Cents)]) -> Adjustment {
    let detail = |(reason_code, amount): &(&str, Cents)| AdjustmentDetail {
        reason_code: (*reason_code).into(),
        amount: *amount,
        quantity: None,
    };
    Adjustment {
        group_code: group_code.into(),
        details: details.iter().map(detail).collect(),
    }
}

/// Coordination of benefits, with the primary's adjudication attached.
pub fn secondary_coverage() -> Claim {
    let adjustments = vec![
        adjustment("CO", &[("45", 3_250)]),
        adjustment("PR", &[("2", 2_310)]),
    ];
    let mut claim = numbered("CLM00000004");
    claim.subscriber.responsibility = PayerResponsibility::Secondary;
    claim.payer = NamedParty {
        name: "FOXGLOVE BENEFIT TRUST".into(),
        identifier: "FGBT9".into(),
        address: None,
    };
    claim.other_coverage = vec![OtherCoverage {
        responsibility: PayerResponsibility::Primary,
        relationship: SubscriberRelationship::Myself,
        member_id: "NWMH445566".into(),
        group_number: Some("GRP7781".into()),
        claim_filing_code: "CI".into(),
        name: testina(),
        payer: payer(),
        payer_paid: 9_240,
        adjustments: adjustments.clone(),
        benefits_assigned: true,
        release_of_information: ReleaseOfInformation::SignedStatement,
        adjudication_date: Some(day("2026-03-30")),
    }];
    for line in &mut claim.lines {
        line.prior_adjudication = Some(LineAdjudication {
            other_payer_identifier: "NWMH1".into(),
            procedure_code: "99213".into(),
            modifiers: vec![],
            paid: 9_240,
            paid_units: 1.0,
            adjustments: adjustments.clone(),
            adjudication_date: day("2026-03-30"),
        });
    }
    claim
}

fn acting_on_a_prior_claim(control_number: &str, frequency: ClaimFrequency) -> Claim {
    let mut claim = numbered(control_number);
    claim.header.frequency = frequency;
    claim.header.prior_payer_claim_control_number = Some("NWMH20260318004417".into());
    claim
}

/// A replacement, naming the claim it supersedes.
pub fn corrected() -> Claim {
    acting_on_a_prior_claim("CLM00000005", ClaimFrequency::Replacement)
}

/// A void, which a payer treats differently again.
pub fn voided() -> Claim {
    acting_on_a_prior_claim("CLM00000006", ClaimFrequency::Void)
}

/// Every optional provider loop present at once.
pub fn full_provider_loops() -> Claim {
    let mut claim = numbered("CLM00000007");
    claim.service_facility = Some(ServiceFacility {
        name: "CEDAR HOLLOW CLINIC NORTH".into(),
        npi: Some("1710293847".into()),
        address: PostalAddress {
            line2: Some("SUITE 210".into()),
            ..address("77 MILLPOND ROAD", "GRANITE FALLS", "056010440")
        },
    });
    claim.supervising_provider = Some(ProviderIndividual {
        name: name("BRAMBLEWOOD", "ANDERS"),
        npi: "1610293846".into(),
        taxonomy_code: None,
    });
    claim
}

/// A plain subscriber-level coverage inquiry.
pub fn inquiry() -> Inquiry {
    Inquiry {
        payer: payer(),
        provider: Provider {
            name: "CEDAR HOLLOW FAMILY PRACTICE".into(),
            npi: "1902874651".into(),
        },
        subscriber: eligibility::Subscriber {
            member_id: "NWMH445566".into(),
            name: testina(),
            birth_date: Some(day("1984-03-11")),
            gender: Some(Gender::Female),
        },
        dependent: None,
        service_type_codes: vec![],
        service_date: Some(day("2026-03-16")),
        trace_number: "ELG000000042".into(),
        originator_company_id: "9861234567".into(),
        originator_transaction_id: "ELGBATCH01".into(),
        created: instant(CREATED),
    }
}

pub fn juniper() -> Dependent {
    Dependent {
        name: name("PATIENTSSON", "JUNIPER"),
        birth_date: day("2016-07-02"),
        gender: Gender::Male,
        relationship: SubscriberRelationship::Child,
    }
}

/// The same inquiry about a dependent, which adds the 2000D level.
pub fn dependent_inquiry() -> Inquiry {
    Inquiry {
        dependent: Some(juniper()),
        service_type_codes: vec!["30".into(), "98".into()],
        trace_number: "ELG000000043".into(),
        originator_transaction_id: "ELGBATCH02".into(),
        ..inquiry()
    }
}

/// A course of three visits to a specialist, asked for before the first of them.
pub fn authorisation_request() -> authorisation::Request {
    let Inquiry {
        payer,
        provider,
        subscriber,
        ..
    } = inquiry();
    authorisation::Request {
        payer,
        requester: provider,
        subscriber,
        dependent: None,
        service_provider: Some(Provider {
            name: "GRANITE FALLS ENDOSCOPY".into(),
            npi: "1508293745".into(),
        }),
        service: Service {
            certification_type: CertificationType::Initial,
            request_category: RequestCategory::SpecialtyCare,
            service_type_code: Some("2".into()),
            procedure_code: Some("45378".into()),
            diagnosis_codes: vec!["K92.2".into(), "D12.6".into()],
            quantity: Some(3.0),
            quantity_unit: Some(QuantityUnit::Visits),
            service_dates: Some(ServiceDates {
                from: day("2026-04-01"),
                to: Some(day("2026-06-30")),
            }),
        },
        trace_number: "AUT000000042".into(),
        originator_company_id: "9861234567".into(),
        originator_transaction_id: "AUTBATCH01".into(),
        created: instant(CREATED),
    }
}
