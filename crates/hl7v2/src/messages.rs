//! The four message types, and the answer to them.
//!
//! Each is a flat sequence of segments, and the grouping is positional rather than nested: in an ORU,
//! every OBX after an OBR belongs to that OBR until the next one appears. That is the whole grammar,
//! and getting it wrong attaches a result to the previous order - a wrong value on the right patient,
//! which is the worst shape of interface defect there is.

use crate::segments::{coded, text, time};
use crate::{
    Acknowledgement, AcknowledgementCode, AdtEvent, AdtMessage, Completion, Error, Immunisation,
    Message, MessageHeader, ObservationRequest, ObservationResult, OrmMessage, OrmOrder,
    OruMessage, Patient, Provider, Segment, Timestamp, Visit, VxuMessage,
};

/// `RXA-6` when nobody recorded how much. An empty one could be read as a dose of nothing.
const NOT_RECORDED: &str = "999";

/// `RXA-21` for a dose that was reported by mistake.
const WITHDRAWN: &str = "D";

/// `ORC-3` for a dose that was not given, which a registry does not file.
const NOT_GIVEN: &str = "9999";

/// Reads a message that has to be of one type, and about one patient, whom it names first.
fn open(raw: &str, expected: &'static str) -> Result<Message, Error> {
    let message = Message::parse(raw)?;
    let received = message.first_or_empty("MSH").component(9, 1);
    if received != expected {
        return Err(Error::WrongType { expected, received });
    }
    // Many a laboratory says who it is again before each order, and not always all of it. The date of birth tells apart
    // two people of one name, such as a father and his son. Beside a number one that is left out says nothing. Without a
    // number it could be the other of the two.
    let who = |pid: &Segment| {
        let named = [
            Patient::number(pid),
            pid.component(5, 1),
            pid.component(5, 2),
        ];
        (named, Timestamp::read_day(&pid.component(7, 1)))
    };
    let (mut people, mut births): (Vec<_>, Vec<_>) = message.all("PID").map(who).unzip();
    people.dedup();
    let is_numbered = people.iter().all(|[number, ..]| !number.trim().is_empty());
    births.retain(|day| !is_numbered || *day != Ok(None));
    births.dedup();
    if people.len() > 1 || births.len() > 1 {
        return Err(Error::SecondPatient);
    }
    // A date of birth alone names nobody. And what comes before the patient could be about somebody else.
    // It would be read as if it were about this one, or, as a result without an order, be lost.
    let mut about = message.segments().iter().map(Segment::id);
    let first = about.find(|id| matches!(*id, "PID" | "PV1" | "ORC" | "OBR" | "OBX" | "RXA"));
    let mut named = people.iter().flatten();
    if first != Some("PID") || !named.any(|part| !part.trim().is_empty()) {
        return Err(Error::NoPatient);
    }
    Ok(message)
}

/// The segments from each one with this identifier up to the next.
///
/// One before the first belongs to nothing, and is dropped rather than attached to the group after
/// it, because attaching it would file a result under an order it did not come from.
fn groups<'a>(message: &'a Message, starts: &'a str) -> impl Iterator<Item = &'a [Segment]> {
    message
        .segments()
        .chunk_by(move |_, next| next.id() != starts)
        .filter(move |group| group.first().is_some_and(|first| first.id() == starts))
}

/// One NTE for each note, numbered from 1.
fn notes(notes: &[String]) -> impl Iterator<Item = Segment> {
    notes.iter().enumerate().map(|(index, note)| {
        Segment::build("NTE", &[(1, &[&(index + 1).to_string()]), (3, &[note])])
    })
}

impl AdtMessage {
    /// Writes the message.
    #[must_use]
    pub fn encode(&self) -> String {
        let event = self.event.code();
        let structure = match self.event {
            AdtEvent::Discharged => "ADT_A03",
            AdtEvent::Admitted | AdtEvent::Registered | AdtEvent::Updated => "ADT_A01",
        };
        let mut segments = vec![
            self.header.write(["ADT", event, structure], &[]),
            Segment::build("EVN", &[(1, &[event]), (2, &[&time(self.occurred_at)])]),
            self.patient.write(None),
        ];
        segments.extend(self.visit.as_ref().map(Visit::write));
        Message::new(segments).encode()
    }

    /// Reads one.
    ///
    /// # Errors
    ///
    /// When it is not an ADT message, is about more than one patient or none, or about an event this does
    /// not handle, or has a date in it that is not one.
    pub fn decode(raw: &str) -> Result<Self, Error> {
        let message = open(raw, "ADT")?;
        let event = message.first_or_empty("MSH").component(9, 2);
        let event = AdtEvent::read(&event).ok_or(Error::UnsupportedEvent(event))?;
        let header = MessageHeader::read(&message)?;
        Ok(Self {
            event,
            // A sender that leaves this empty has not said it happened at an unknown time. It has
            // said nothing, and the time it sent the message is the closest honest answer.
            occurred_at: message.first_or_empty("EVN").time(2)?.or(header.sent_at),
            patient: Patient::read(&message)?,
            visit: Visit::read(&message)?,
            header,
        })
    }
}

impl OruMessage {
    /// Writes the message.
    #[must_use]
    pub fn encode(&self) -> String {
        let mut segments = vec![
            self.header.write(["ORU", "R01", "ORU_R01"], &[]),
            self.patient.write(None),
        ];
        segments.extend(self.visit.as_ref().map(Visit::write));
        for (order, index) in self.orders.iter().zip(1..) {
            segments.push(order.write(index));
            for (result, index) in order.results.iter().zip(1..) {
                segments.push(result.write(index));
                segments.extend(notes(&result.notes));
            }
        }
        Message::new(segments).encode()
    }

    /// Reads one.
    ///
    /// # Errors
    ///
    /// When it is not an ORU message, is about more than one patient or none, or has a date in it that is
    /// not one.
    pub fn decode(raw: &str) -> Result<Self, Error> {
        let message = open(raw, "ORU")?;
        Ok(Self {
            header: MessageHeader::read(&message)?,
            patient: Patient::read(&message)?,
            visit: Visit::read(&message)?,
            orders: groups(&message, "OBR")
                .map(ObservationRequest::read)
                .collect::<Result<_, _>>()?,
        })
    }
}

impl ObservationRequest {
    fn write(&self, index: usize) -> Segment {
        Segment::build(
            "OBR",
            &[
                (1, &[&index.to_string()]),
                (2, &[&self.placer_order_number]),
                (3, &[text(&self.filler_order_number)]),
                (4, &self.service.parts()),
                (6, &[&time(self.requested_at)]),
                (7, &[&time(self.observed_at)]),
                (16, &self.ordering_provider.parts()),
            ],
        )
    }

    fn read(group: &[Segment]) -> Result<Self, Error> {
        let mut order = Self::default();
        for segment in group {
            match segment.id() {
                "OBR" => {
                    order = Self {
                        placer_order_number: segment.component(2, 1),
                        filler_order_number: segment.part(3, 1),
                        service: segment.coded(4).unwrap_or_default(),
                        requested_at: segment.time(6)?,
                        observed_at: segment.time(7)?,
                        ordering_provider: Provider::read(segment, 16),
                        results: Vec::new(),
                    }
                }
                "OBX" => order.results.push(ObservationResult::read(segment)?),
                // It is about the result it follows. One before the first result is about the order,
                // and is dropped rather than attached to that result.
                "NTE" => {
                    if let Some(result) = order.results.last_mut() {
                        result.notes.push(segment.field(3));
                    }
                }
                _ => {}
            }
        }
        Ok(order)
    }
}

impl ObservationResult {
    fn write(&self, index: usize) -> Segment {
        Segment::build(
            "OBX",
            &[
                (1, &[&index.to_string()]),
                (2, &[&self.value_type]),
                (3, &self.identifier.parts()),
                (5, &[&self.value]),
                (6, &[text(&self.units)]),
                (7, &[text(&self.reference_range)]),
                (8, &[text(&self.abnormal_flag)]),
                (11, &[&self.status]),
                (14, &[&time(self.observed_at)]),
            ],
        )
    }

    fn read(obx: &Segment) -> Result<Self, Error> {
        Ok(Self {
            value_type: obx.field(2),
            identifier: obx.coded(3).unwrap_or_default(),
            value: obx.field(5),
            units: obx.part(6, 1).or_else(|| obx.part(6, 2)),
            reference_range: obx.text(7),
            abnormal_flag: obx.text(8),
            // Every real interface leaves this out on a final result.
            status: obx.text(11).unwrap_or_else(|| "F".to_owned()),
            observed_at: obx.time(14)?,
            notes: Vec::new(),
        })
    }
}

impl OrmMessage {
    /// Writes the message.
    #[must_use]
    pub fn encode(&self) -> String {
        let mut segments = vec![
            self.header.write(["ORM", "O01", "ORM_O01"], &[]),
            self.patient.write(None),
        ];
        segments.extend(self.visit.as_ref().map(Visit::write));
        for (order, index) in self.orders.iter().zip(1..) {
            segments.extend(order.write(index));
            segments.extend(notes(&order.notes));
        }
        Message::new(segments).encode()
    }

    /// Reads one.
    ///
    /// # Errors
    ///
    /// When it is not an ORM message, is about more than one patient or none, or has a date in it that is
    /// not one.
    pub fn decode(raw: &str) -> Result<Self, Error> {
        let message = open(raw, "ORM")?;
        Ok(Self {
            header: MessageHeader::read(&message)?,
            patient: Patient::read(&message)?,
            visit: Visit::read(&message)?,
            orders: groups(&message, "ORC")
                .map(OrmOrder::read)
                .collect::<Result<_, _>>()?,
        })
    }
}

impl OrmOrder {
    /// ORC says what to do about the order, and OBR what the order is.
    fn write(&self, index: usize) -> [Segment; 2] {
        let placer: &[&str] = &[&self.placer_order_number];
        let filler: &[&str] = &[text(&self.filler_order_number)];
        let provider = self.ordering_provider.parts();
        let requested_at = time(self.requested_at);
        [
            Segment::build(
                "ORC",
                &[
                    (1, &[&self.order_control]),
                    (2, placer),
                    (3, filler),
                    (9, &[&requested_at]),
                    (12, &provider),
                ],
            ),
            Segment::build(
                "OBR",
                &[
                    (1, &[&index.to_string()]),
                    (2, placer),
                    (3, filler),
                    (4, &self.service.parts()),
                    (6, &[&requested_at]),
                    (16, &provider),
                    // Quantity, interval, duration, start and end come before the priority.
                    (27, &["", "", "", "", "", text(&self.priority)]),
                ],
            ),
        ]
    }

    fn read(group: &[Segment]) -> Result<Self, Error> {
        let named = |id| group.iter().filter(move |segment| segment.id() == id);
        let mut order = Self {
            notes: named("NTE").map(|note| note.field(3)).collect(),
            ..Self::default()
        };
        if let Some(orc) = named("ORC").next() {
            order.placer_order_number = orc.component(2, 1);
            order.filler_order_number = orc.part(3, 1);
            order.order_control = orc.field(1);
            order.requested_at = orc.time(9)?;
            order.ordering_provider = Provider::read(orc, 12);
        }
        if let Some(obr) = named("OBR").next() {
            order.service = obr.coded(4).unwrap_or_default();
            order.priority = obr.part(27, 6);
        }
        Ok(order)
    }
}

impl VxuMessage {
    /// Writes the message, laid out as the CDC guide for reporting immunisations asks.
    #[must_use]
    pub fn encode(&self) -> String {
        let practice = &self.header.sending_facility;
        let mut segments = vec![
            self.header.write(
                ["VXU", "V04", "VXU_V04"],
                &[
                    // The answers this asks for: to its arrival only when that went wrong, and always
                    // to what is in it.
                    (15, &["ER"]),
                    (16, &["AL"]),
                    // The layout it keeps to.
                    (21, &["Z22", "CDCPHINVS"]),
                ],
            ),
            self.patient.write(Some(practice)),
        ];
        segments.extend(
            self.immunisations
                .iter()
                .flat_map(|dose| dose.write(practice)),
        );
        Message::new(segments).encode()
    }

    /// Reads one.
    ///
    /// # Errors
    ///
    /// When it is not a VXU message, is about more than one patient or none, has a date in it that is not
    /// one, or does not say what became of a dose in a way the standard defines.
    pub fn decode(raw: &str) -> Result<Self, Error> {
        let message = open(raw, "VXU")?;
        let mut immunisations: Vec<Immunisation> = Vec::new();
        // ORC comes before the dose it names, and RXR after the one it describes.
        let mut order = None;
        for segment in message.segments() {
            match segment.id() {
                "ORC" => order = segment.part(3, 1).filter(|id| id != NOT_GIVEN),
                "RXA" => immunisations.push(Immunisation::read(segment, order.take())?),
                "RXR" => {
                    if let Some(dose) = immunisations.last_mut() {
                        dose.route = segment.coded(1);
                        dose.site = segment.coded(2);
                    }
                }
                _ => {}
            }
        }
        Ok(Self {
            header: MessageHeader::read(&message)?,
            patient: Patient::read(&message)?,
            immunisations,
        })
    }
}

impl Immunisation {
    /// ORC names the dose, RXA describes it, and RXR says how and where it went in.
    ///
    /// A registry throws away a segment that lacks a field it requires, so RXR is there only when the
    /// route is known.
    fn write(&self, practice: &str) -> impl Iterator<Item = Segment> {
        // Nothing went in of a dose that was not given, however much had been drawn up.
        let (filed, amount) = match self.completion {
            // What is to be deleted has to be found, whatever is said to have become of it.
            _ if self.withdrawn => (text(&self.id), self.amount.as_deref()),
            Completion::Complete | Completion::Partial => (text(&self.id), self.amount.as_deref()),
            Completion::Refused | Completion::NotAdministered => (NOT_GIVEN, None),
        };
        let refusal = match self.completion {
            Completion::Refused => coded(&self.refusal),
            _ => [""; 3],
        };
        let units = match (amount, &self.units) {
            (Some(_), Some(units)) => [units, "", "UCUM"],
            _ => [""; 3],
        };
        let described = [
            Segment::build("ORC", &[(1, &["RE"]), (3, &[filed, practice])]),
            Segment::build(
                "RXA",
                &[
                    // Always 0 and 1. Neither is the number of the dose in its series.
                    (1, &["0"]),
                    (2, &["1"]),
                    (3, &[&time(self.administered_at)]),
                    // The end, which the standard asks for. A dose is given in a moment.
                    (4, &[&time(self.administered_at)]),
                    (5, &self.vaccine.parts()),
                    (6, &[amount.unwrap_or(NOT_RECORDED)]),
                    (7, &units),
                    (10, &self.administering_provider.parts()),
                    (15, &[text(&self.lot_number)]),
                    (16, &[&time(self.lot_expires.map(Timestamp::Date))]),
                    (17, &coded(&self.manufacturer)),
                    (18, &refusal),
                    (20, &[self.completion.code()]),
                    // Delete it or add it. A registry finds out for itself whether it has the dose already.
                    (21, &[if self.withdrawn { WITHDRAWN } else { "A" }]),
                ],
            ),
        ];
        let put = self
            .route
            .as_ref()
            .map(|route| Segment::build("RXR", &[(1, &route.parts()), (2, &coded(&self.site))]));
        described.into_iter().chain(put)
    }

    fn read(rxa: &Segment, id: Option<String>) -> Result<Self, Error> {
        let completion = rxa.field(20);
        Ok(Self {
            id,
            vaccine: rxa.coded(5).unwrap_or_default(),
            administered_at: rxa.time(3)?,
            amount: rxa.text(6).filter(|amount| amount != NOT_RECORDED),
            units: rxa.part(7, 1).or_else(|| rxa.part(7, 2)),
            lot_number: rxa.text(15),
            lot_expires: Timestamp::read_day(&rxa.component(16, 1))?,
            manufacturer: rxa.coded(17),
            route: None,
            site: None,
            refusal: rxa.coded(18),
            withdrawn: rxa.field(21) == WITHDRAWN,
            completion: match completion.as_str() {
                "" => Completion::Complete,
                code => Completion::read(code).ok_or(Error::NotACompletion(completion))?,
            },
            administering_provider: Provider::read(rxa, 10),
        })
    }
}

impl Acknowledgement {
    /// Answers a message that arrived, whether or not it could be read.
    ///
    /// Every message this practice receives is answered, and the answer is how the sender learns
    /// whether to try again. One that could not be read is the one whose control id matters most, so
    /// that somebody can name it on the telephone. Only its first line is needed for that, and a fault
    /// further down does not cost the sender its number.
    #[must_use]
    pub fn answering(
        raw: &str,
        header: MessageHeader,
        code: AcknowledgementCode,
        text: Option<String>,
    ) -> Self {
        let first = crate::message::lines(raw).next().unwrap_or_default();
        let msh = Message::parse(first).map(|message| message.first_or_empty("MSH"));
        let (event, control_id) = msh.map_or_else(
            |_| <_>::default(),
            |msh| (msh.component(9, 2), msh.field(10)),
        );
        Self {
            header,
            event,
            code,
            control_id,
            text,
        }
    }

    /// Writes the message.
    #[must_use]
    pub fn encode(&self) -> String {
        Message::new(vec![
            self.header.write(["ACK", &self.event, "ACK"], &[]),
            Segment::build(
                "MSA",
                &[
                    (1, &[self.code.code()]),
                    (2, &[&self.control_id]),
                    (3, &[text(&self.text)]),
                ],
            ),
        ])
        .encode()
    }

    /// Reads one.
    ///
    /// # Errors
    ///
    /// When there is no MSA segment in it, its code is not one, or it has a date in it that is not one.
    pub fn decode(raw: &str) -> Result<Self, Error> {
        let message = Message::parse(raw)?;
        let msa = message.first("MSA").ok_or(Error::NoMsa)?;
        let code = msa.field(1);
        Ok(Self {
            code: AcknowledgementCode::read(&code).ok_or(Error::NotAnAcknowledgement(code))?,
            header: MessageHeader::read(&message)?,
            event: message.first_or_empty("MSH").component(9, 2),
            control_id: msa.field(2),
            text: reasons(&message, msa),
        })
    }
}

/// What the sender of an answer wrote for a person beside its code, and then in each ERR segment, which
/// is where the standard has moved it and the only place a registry uses.
fn reasons(message: &Message, msa: &Segment) -> Option<String> {
    let errors = message.all("ERR").filter_map(|err| {
        let code = || err.part(3, 2).or_else(|| err.part(3, 1));
        err.text(8).or_else(code)
    });
    let reasons: Vec<_> = msa.text(3).into_iter().chain(errors).collect();
    (!reasons.is_empty()).then(|| reasons.join("\n"))
}
