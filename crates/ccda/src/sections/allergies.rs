//! Allergies and intolerances.
//!
//! The section a clinician reads first, so it is written in full. "Penicillin" without "anaphylaxis" is
//! the half that does not change what the next prescriber does.

use jiff::civil::Date;

use super::cell;
use crate::Error;
use crate::datatypes::{
    code, coded, given, has_template, id_within, read_coded, read_day, span, start, status, uncoded,
};
use crate::domain::{Allergy, CodedValue, Criticality, Status};
use crate::narrative::Narrative;
use crate::oids::{self, LOINC, OBSERVATION_VALUE, SNOMED_CT};
use crate::section::{
    About, Section, SectionName, assertion, concern, observation, read_related, related, subjects,
};
use crate::xml::Element;

pub(crate) static ALLERGIES: Section<Allergy> = Section {
    about: About {
        name: SectionName::Allergies,
        template: oids::ALLERGIES,
        code: "48765-2",
        display: "Allergies and adverse reactions",
        title: "Allergies and Intolerances",
        columns: &["Substance", "Reaction", "Criticality", "Status", "Onset"],
        row: "allergy",
        nothing: "No allergies recorded.",
        statement: "act",
    },
    rows: |allergy| {
        vec![vec![
            allergy.substance.display.clone(),
            cell(allergy.reaction.as_ref()),
            cell(allergy.criticality.map(|how_bad| how_bad.codes().word)),
            allergy.status.word().to_owned(),
            cell(allergy.onset),
        ]]
    },
    write,
    read,
    coded: |allergy| vec![&allergy.substance],
};

struct CriticalityCodes {
    word: &'static str,
    code: &'static str,
    display: &'static str,
    /// The SNOMED CT code earlier versions wrote.
    former: &'static str,
}

impl Criticality {
    const ALL: [Self; 3] = [Self::Low, Self::High, Self::UnableToAssess];

    fn codes(self) -> CriticalityCodes {
        let (word, code, display, former) = match self {
            Self::Low => ("low", "CRITL", "low criticality", "62482003"),
            Self::High => ("high", "CRITH", "high criticality", "75540009"),
            Self::UnableToAssess => (
                "unable to assess",
                "CRITU",
                "unable to assess criticality",
                "260245000",
            ),
        };
        CriticalityCodes {
            word,
            code,
            display,
            former,
        }
    }

    fn read(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|how_bad| {
            let codes = how_bad.codes();
            code == codes.code || code == codes.former
        })
    }
}

fn write<'a>(allergy: &'a Allergy, rows: &[String]) -> Option<Element<'a>> {
    let id = allergy.id.as_ref();
    let is_over = allergy.status.is_over();
    let substance = Element::new("participant")
        .attr("typeCode", "CSM")
        .with([Element::new("participantRole")
            .attr("classCode", "MANU")
            .with([Element::new("playingEntity")
                .attr("classCode", "MMAT")
                .with([coded("code", &allergy.substance)])])]);
    let reaction = given(allergy.reaction.as_deref()).map(|reaction| {
        let reaction = observation(oids::REACTION_OBSERVATION).with([
            id_within(id, "reaction"),
            assertion(),
            status(Status::Completed),
            uncoded("value", reaction).attr("xsi:type", "CD"),
        ]);
        // Turned around: it is the allergy that shows itself in the reaction.
        related("MFST", reaction).attr("inversionInd", "true")
    });
    let criticality = allergy.criticality.map(|how_bad| {
        let codes = how_bad.codes();
        let criticality = observation(oids::CRITICALITY_OBSERVATION).with([
            code("code", "82606-5", LOINC, "Criticality"),
            status(Status::Completed),
            code("value", codes.code, OBSERVATION_VALUE, codes.display).attr("xsi:type", "CD"),
        ]);
        related("SUBJ", criticality).attr("inversionInd", "true")
    });
    let observed = observation(oids::ALLERGY_OBSERVATION)
        .with([
            id_within(id, "observation"),
            assertion(),
            status(Status::Completed),
            span(allergy.onset, None, is_over),
            code("value", "419199007", SNOMED_CT, "Allergy to substance").attr("xsi:type", "CD"),
            substance,
        ])
        .with(reaction)
        .with(criticality);
    Some(concern(
        oids::ALLERGY_CONCERN,
        id,
        rows,
        allergy.status,
        span(None::<Date>, None, is_over),
        observed,
    ))
}

fn read(act: &Element<'_>, _: &Narrative<'_>, _: &str) -> Result<Vec<Allergy>, Error> {
    subjects(act)
        .into_iter()
        .map(|subject| {
            let substance = subject
                .observation
                .into_iter()
                .flat_map(|observation| observation.children("participant"))
                .find_map(|participant| {
                    read_coded(participant.at(&["participantRole", "playingEntity", "code"]))
                });
            let reactions: Vec<_> = read_related(subject.observation)
                .filter(|(how, _)| *how == Some("MFST"))
                .filter_map(|(_, reaction)| read_coded(reaction.child("value")))
                .map(|reaction| reaction.display)
                .collect();
            let criticality = read_related(subject.observation)
                .filter(|(_, inner)| has_template(inner, oids::CRITICALITY_OBSERVATION))
                .find_map(|(_, inner)| Criticality::read(inner.child("value")?.get("code")?));
            Ok(Allergy {
                substance: substance.unwrap_or_else(|| CodedValue::named("Unknown substance")),
                reaction: (!reactions.is_empty()).then(|| reactions.join(", ")),
                criticality,
                status: subject.status,
                onset: read_day(start(subject.child("effectiveTime")))?,
                id: subject.id,
            })
        })
        .collect()
}
