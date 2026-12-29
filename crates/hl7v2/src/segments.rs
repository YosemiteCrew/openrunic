//! The segments that more than one message is made of.
//!
//! MSH, PID and PV1 are written and read once here. The alternative - each message type assembling its
//! own - is how one interface comes to write the patient identifier in `PID-3` and another in `PID-2`,
//! both of which parse and only one of which the receiver can match on.

use crate::{
    Address, CodedValue, Death, Error, Message, MessageHeader, Patient, ProcessingId, Provider,
    Segment, Sex, Timestamp, Visit,
};

/// `PID-3.5` of a medical record number. The same field can carry a social security number or a driving
/// licence.
const MEDICAL_RECORD: &str = "MR";

/// A value that may not be there, as the format writes one that is not.
pub(crate) fn text(value: &Option<String>) -> &str {
    value.as_deref().unwrap_or_default()
}

pub(crate) fn time(value: Option<Timestamp>) -> String {
    value.map(Timestamp::write).unwrap_or_default()
}

impl CodedValue {
    /// `code^display^system`, the data type most fields use.
    pub(crate) fn parts(&self) -> [&str; 3] {
        [&self.code, text(&self.display), text(&self.system)]
    }
}

/// The same, for one that may not be there.
pub(crate) fn coded(value: &Option<CodedValue>) -> [&str; 3] {
    value.as_ref().map_or([""; 3], CodedValue::parts)
}

impl Provider {
    /// `id^family`, the start of the data type people are named in.
    pub(crate) fn parts(&self) -> [&str; 2] {
        [text(&self.id), text(&self.name)]
    }

    pub(crate) fn read(segment: &Segment, field: usize) -> Self {
        Self {
            id: segment.part(field, 1),
            name: segment.part(field, 2),
        }
    }
}

impl MessageHeader {
    /// MSH, for a message of this type, event and structure, and whatever else that type has in it.
    ///
    /// All three are written. A receiver that routes on the structure and does not find it has to
    /// guess from the event, and guesses wrong for the events that share one.
    pub(crate) fn write(&self, kind: [&str; 3], more: &[(usize, &[&str])]) -> Segment {
        let fields: [(usize, &[&str]); 9] = [
            (3, &[&self.sending_application]),
            (4, &[&self.sending_facility]),
            (5, &[&self.receiving_application]),
            (6, &[&self.receiving_facility]),
            (7, &[&time(self.sent_at)]),
            (9, &kind),
            (10, &[&self.control_id]),
            (11, &[self.processing_id.code()]),
            (12, &[&self.version]),
        ];
        Segment::build("MSH", &[&fields[..], more].concat())
    }

    pub(crate) fn read(message: &Message) -> Result<Self, Error> {
        let msh = message.first_or_empty("MSH");
        Ok(Self {
            sending_application: msh.field(3),
            sending_facility: msh.field(4),
            receiving_application: msh.field(5),
            receiving_facility: msh.field(6),
            sent_at: msh.time(7)?,
            control_id: msh.field(10),
            // Anything but the defined values is production. Treating real traffic as a test is the
            // failure that loses a result silently.
            processing_id: ProcessingId::read(&msh.component(11, 1))
                .unwrap_or(ProcessingId::Production),
            version: msh.field(12),
        })
    }
}

impl Patient {
    /// PID.
    ///
    /// The identifier list and the name both repeat in the standard. One of each is written, which is
    /// what a practice with a single medical record number has.
    ///
    /// A registry has patients from many practices. It is also told which `practice` gave out the
    /// number, and that the name is the legal one.
    pub(crate) fn write(&self, practice: Option<&str>) -> Segment {
        let (practice, name_type) = practice.map_or(("", ""), |practice| (practice, "L"));
        let Address {
            line1,
            city,
            state,
            postal_code,
            country,
        } = &self.address;
        Segment::build(
            "PID",
            &[
                (1, &["1"]),
                (3, &[&self.mrn, "", "", practice, MEDICAL_RECORD]),
                (
                    5,
                    &[
                        &self.family_name,
                        &self.given_name,
                        text(&self.middle_name),
                        "",
                        "",
                        "",
                        name_type,
                    ],
                ),
                (7, &[&time(self.birth_date.map(Timestamp::Date))]),
                (8, &[self.sex.map_or("", Sex::code)]),
                (
                    11,
                    &[
                        text(line1),
                        "",
                        text(city),
                        text(state),
                        text(postal_code),
                        text(country),
                    ],
                ),
                (13, &[text(&self.phone)]),
                (29, &[&time(self.death.and_then(|death| death.at))]),
                // The date without this leaves a receiver to decide for itself whether they died.
                (30, &[if self.death.is_some() { "Y" } else { "" }]),
            ],
        )
    }

    /// The number in PID to know a patient by: the first that is marked as a medical record number, or
    /// the first of all when none is.
    pub(crate) fn number(pid: &Segment) -> String {
        let is_marked = |id: &&str| pid.component_of(id, 5) == MEDICAL_RECORD;
        let marked = pid.repetitions(3).find(is_marked);
        marked.map_or_else(|| pid.component(3, 1), |id| pid.component_of(id, 1))
    }

    pub(crate) fn read(message: &Message) -> Result<Self, Error> {
        let pid = message.first_or_empty("PID");
        let death = Death { at: pid.time(29)? };
        Ok(Self {
            mrn: Self::number(&pid),
            family_name: pid.component(5, 1),
            given_name: pid.component(5, 2),
            middle_name: pid.part(5, 3),
            birth_date: Timestamp::read_day(&pid.component(7, 1))?,
            sex: Sex::read(&pid.field(8)),
            address: Address {
                line1: pid.part(11, 1),
                city: pid.part(11, 3),
                state: pid.part(11, 4),
                postal_code: pid.part(11, 5),
                country: pid.part(11, 6),
            },
            phone: pid.text(13),
            // The date alone is not a death notification. A sender that fills it in and leaves the
            // indicator empty has not said the patient died, and reading it as if they had would put
            // a date of death on a living person's chart.
            death: (pid.field(30) == "Y").then_some(death),
        })
    }
}

impl Visit {
    /// PV1.
    pub(crate) fn write(&self) -> Segment {
        Segment::build(
            "PV1",
            &[
                (1, &["1"]),
                (2, &[&self.patient_class]),
                (3, &[text(&self.location)]),
                (7, &self.attending_provider.parts()),
                (19, &[&self.visit_number]),
                (44, &[&time(self.admitted_at)]),
                (45, &[&time(self.discharged_at)]),
            ],
        )
    }

    pub(crate) fn read(message: &Message) -> Result<Option<Self>, Error> {
        let Some(pv1) = message.first("PV1") else {
            return Ok(None);
        };
        Ok(Some(Self {
            visit_number: pv1.component(19, 1),
            patient_class: pv1.field(2),
            location: pv1.text(3),
            attending_provider: Provider::read(pv1, 7),
            admitted_at: pv1.time(44)?,
            discharged_at: pv1.time(45)?,
        }))
    }
}
