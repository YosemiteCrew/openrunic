//! What the published schema and templates ask of a document, checked against what is written.

use openrunic_ccda::{Document, Medication, Status};
use roxmltree::Node;

use crate::support::{attribute, empty, look, medication, minimal, sample, some};

/// What each element has in it, in the order the CDA schema fixes. The ones marked are asked for by the
/// schema or by the template of the document or the entry.
const CHILDREN: [(&str, &str); 42] = [
    (
        "ClinicalDocument",
        "realmCode* typeId* templateId* id* code* title* effectiveTime* confidentialityCode* languageCode* setId versionNumber copyTime recordTarget* author* dataEnterer informant custodian* informationRecipient legalAuthenticator authenticator participant inFulfillmentOf documentationOf* relatedDocument authorization componentOf component*",
    ),
    ("recordTarget", "patientRole*"),
    (
        "patientRole",
        "id* addr* telecom* patient* providerOrganization",
    ),
    (
        "patient",
        "id name* administrativeGenderCode* birthTime* maritalStatusCode religiousAffiliationCode raceCode* ethnicGroupCode* guardian birthplace languageCommunication",
    ),
    ("name", "given family"),
    ("addr", "streetAddressLine* city* state postalCode country"),
    (
        "languageCommunication",
        "languageCode* modeCode proficiencyLevelCode preferenceInd",
    ),
    ("author", "functionCode time* assignedAuthor*"),
    (
        "assignedAuthor",
        "id* code addr* telecom* assignedPerson* representedOrganization",
    ),
    ("assignedPerson", "name*"),
    ("custodian", "assignedCustodian*"),
    ("assignedCustodian", "representedCustodianOrganization*"),
    (
        "representedCustodianOrganization",
        "id* name* telecom* addr*",
    ),
    ("documentationOf", "serviceEvent*"),
    ("serviceEvent", "id code effectiveTime* performer"),
    ("component", "structuredBody section observation"),
    ("structuredBody", "component*"),
    (
        "section",
        "templateId* id code* title* text* confidentialityCode languageCode subject author informant entry component",
    ),
    (
        "entry",
        "act encounter observation organizer substanceAdministration",
    ),
    (
        "act",
        "templateId* id* code* text statusCode* effectiveTime* priorityCode languageCode subject specimen performer author informant participant entryRelationship reference precondition",
    ),
    (
        "encounter",
        "templateId* id* code* text statusCode effectiveTime* priorityCode subject specimen performer author informant participant entryRelationship",
    ),
    (
        "observation",
        "templateId* id code* derivationExpr text statusCode* effectiveTime priorityCode repeatNumber languageCode value* interpretationCode methodCode targetSiteCode subject specimen performer author informant participant entryRelationship reference precondition referenceRange",
    ),
    (
        "organizer",
        "templateId* id* code* statusCode* effectiveTime* subject specimen performer author informant participant reference precondition component*",
    ),
    (
        "substanceAdministration",
        "templateId* id* code text statusCode* effectiveTime* priorityCode repeatNumber routeCode approachSiteCode doseQuantity rateQuantity maxDoseQuantity administrationUnitCode subject specimen consumable* performer author informant participant entryRelationship",
    ),
    ("entryRelationship", "observation*"),
    (
        "participant",
        "templateId time awarenessCode participantRole*",
    ),
    (
        "participantRole",
        "id code addr telecom playingEntity* scopingEntity",
    ),
    ("playingEntity", "code quantity name desc"),
    ("consumable", "manufacturedProduct*"),
    (
        "manufacturedProduct",
        "templateId* id manufacturedMaterial* manufacturerOrganization",
    ),
    ("manufacturedMaterial", "code* name lotNumberText"),
    ("referenceRange", "observationRange*"),
    (
        "observationRange",
        "templateId code text value* interpretationCode",
    ),
    ("effectiveTime", "low high"),
    ("code", "originalText qualifier translation"),
    ("value", "originalText qualifier translation"),
    ("text", "reference paragraph table"),
    ("table", "thead tbody*"),
    ("thead", "tr*"),
    ("tbody", "tr*"),
    ("tr", "th td"),
    ("paragraph", ""),
];

/// The attributes an element cannot be without.
const ATTRIBUTES: [(&str, &str); 12] = [
    ("act", "classCode moodCode"),
    ("encounter", "classCode moodCode"),
    ("observation", "classCode moodCode"),
    ("organizer", "classCode moodCode"),
    ("substanceAdministration", "classCode moodCode"),
    ("participant", "typeCode"),
    ("entryRelationship", "typeCode"),
    ("statusCode", "code"),
    ("templateId", "root"),
    ("typeId", "root extension"),
    ("reference", "value"),
    ("serviceEvent", "classCode"),
];

/// An identifier's root is an OID, a UUID or a name HL7 has reserved.
fn is_root(root: &str) -> bool {
    let is_oid = root.starts_with(['0', '1', '2'])
        && root.split('.').all(|number| {
            !number.is_empty()
                && number.bytes().all(|digit| digit.is_ascii_digit())
                && (number == "0" || !number.starts_with('0'))
        });
    let groups: Vec<_> = root.split('-').map(str::len).collect();
    let is_uuid = groups == [8, 4, 4, 4, 12]
        && root
            .bytes()
            .all(|byte| byte == b'-' || byte.is_ascii_hexdigit());
    is_oid || is_uuid
}

fn check(node: Node<'_, '_>) {
    let name = node.tag_name().name();
    let place = || {
        let above = node.ancestors().map(|above| above.tag_name().name());
        above.collect::<Vec<_>>().join(" in ")
    };
    let children: Vec<_> = node
        .children()
        .filter(Node::is_element)
        .map(|child| child.tag_name().name())
        .collect();

    // Marked as unknown, an element has nothing in it but the words there were, and that nobody knows another
    // code for them.
    if attribute(node, "nullFlavor").is_some() && name != "section" {
        assert!(
            matches!(
                children.as_slice(),
                [] | ["originalText"] | ["originalText", "translation"]
            ),
            "{}",
            place()
        );
        assert!(attribute(node, "code").is_none(), "{}", place());
        assert!(attribute(node, "value").is_none(), "{}", place());
        return;
    }
    match CHILDREN.iter().find(|(element, _)| *element == name) {
        Some((_, known)) => {
            let known: Vec<_> = known.split(' ').collect();
            let bare: Vec<_> = known.iter().map(|one| one.trim_end_matches('*')).collect();
            let places: Vec<_> = children
                .iter()
                .map(|child| bare.iter().position(|one| one == child))
                .collect();
            assert!(!places.contains(&None), "{children:?} in {}", place());
            assert!(places.is_sorted(), "{children:?} in {}", place());
            for required in known.iter().filter_map(|one| one.strip_suffix('*')) {
                assert!(children.contains(&required), "no {required} in {}", place());
            }
        }
        None => assert!(children.is_empty(), "{children:?} in {}", place()),
    }
    if let Some((_, required)) = ATTRIBUTES.iter().find(|(element, _)| *element == name) {
        for required in required.split(' ') {
            assert!(
                attribute(node, required).is_some(),
                "{required} on {}",
                place()
            );
        }
    }
    if name == "value" {
        assert!(attribute(node, "xsi:type").is_some(), "{}", place());
    }
    if let Some(root) = attribute(node, "root") {
        assert!(is_root(root), "{root} on {}", place());
    }
    for (_, code) in ["code", "translation", "value"]
        .iter()
        .filter(|element| **element == name)
        .filter_map(|element| Some((element, attribute(node, "code")?)))
    {
        assert!(
            attribute(node, "codeSystem").is_some(),
            "{code} on {}",
            place()
        );
    }
}

/// A receiver that checks turns away a document over one element out of its place, and says no more than
/// that it is invalid.
#[test]
fn every_element_is_where_the_schema_has_it() {
    let nothing = Document::default();
    for document in [sample(), empty(), minimal(), nothing] {
        look(&document.write(&[]), |root| {
            root.descendants().filter(Node::is_element).for_each(check);
        });
    }
}

#[test]
fn an_identifier_that_is_none_would_be_noticed() {
    assert!(is_root("2.16.840.1.113883.6.1"));
    assert!(is_root("00000000-0000-4000-8000-000000000001"));
    for wrong in [
        "",
        "3.1",
        "1..2",
        "1.02",
        "1.2.x",
        "00000000-0000-4000-8000-000000000001-observation",
        "patient-0001",
    ] {
        assert!(!is_root(wrong), "{wrong}");
    }
}

/// Every template that has a version is there without it too, for systems built for the release before.
#[test]
fn every_template_is_named_with_and_without_its_version() {
    look(&sample().write(&[]), |root| {
        let mut versioned = 0;
        for holder in root.descendants().filter(Node::is_element) {
            let ids: Vec<_> = holder
                .children()
                .filter(|child| child.has_tag_name("templateId"))
                .map(|id| (attribute(id, "root").unwrap(), attribute(id, "extension")))
                .collect();
            for (template, version) in &ids {
                if version.is_some() {
                    versioned += 1;
                    assert!(ids.contains(&(template, None)), "{template}");
                }
            }
        }
        assert!(versioned > 30, "{versioned}");
    });
}

/// The whole of what is written for the sample chart, for somebody to read against the guide and for a
/// change to show itself in. When it is meant to change, this prints what it is now:
/// `PRINT=1 cargo test -p openrunic-ccda the_sample -- --nocapture`
#[test]
fn the_sample_chart_is_written_like_this() {
    let written = sample().write(&[]);
    if std::env::var_os("PRINT").is_some() {
        println!("{written}");
    }
    assert_eq!(written, include_str!("sample.xml"));
}

/// The order of the parts of one entry does not depend on which of them there are.
#[test]
fn an_entry_with_only_some_of_its_parts_is_in_order_too() {
    let statuses = [
        Status::Active,
        Status::Completed,
        Status::Aborted,
        Status::Suspended,
    ];
    let mut document = sample();
    document.medications = statuses
        .map(|status| Medication {
            status,
            sig: some("As needed"),
            ..medication("Aspirin")
        })
        .into();
    for allergy in &mut document.allergies {
        allergy.reaction = None;
        allergy.onset = None;
    }
    document.results[0].observations[0].value = None;
    look(&document.write(&[]), |root| {
        root.descendants().filter(Node::is_element).for_each(check);
    });
}
