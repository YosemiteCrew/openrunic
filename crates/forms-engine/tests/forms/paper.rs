//! What a form looks like on paper.

use openrunic_forms_engine::{Block, Style};
use serde_json::json;

use crate::support::{form, intake_form};

#[test]
fn a_form_is_printed_from_top_to_bottom() {
    let form = intake_form();
    let field = |key| form.field(key).unwrap().field;
    let inline = |key| Block::Answer(field(key), Style::Inline);
    assert_eq!(
        form.paper(),
        [
            Block::Heading {
                text: "About you",
                level: 1
            },
            Block::Paragraph(
                "Answer what you can. Nothing here is compulsory unless it is marked."
            ),
            inline("preferred_name"),
            Block::Answer(field("reason_for_visit"), Style::Lines),
            inline("weight"),
            inline("children"),
            inline("last_tetanus"),
            inline("symptom_onset"),
            inline("smoking"),
            Block::Answer(field("symptoms"), Style::List),
            Block::Answer(field("pregnant"), Style::TickBox),
            inline("pain"),
            inline("primary_problem"),
            inline("insurance_card"),
            Block::PageBreak,
            Block::Signature(field("consent_signature")),
            Block::Table {
                group: field("medications"),
                empty_lines: 3
            },
        ]
    );
}

#[test]
fn a_heading_is_below_the_title_unless_it_says_how_deep_it_is() {
    let form = form(json!([{ "type": "sectionHeader", "key": "h", "label": "Heading" }]));
    assert_eq!(
        form.paper(),
        [Block::Heading {
            text: "Heading",
            level: 2
        }]
    );
}

#[test]
fn an_empty_table_has_a_line_for_every_entry_the_group_asks_for() {
    for (asked, lines) in [(2, 3), (3, 3), (6, 6)] {
        let form = form(json!([
            { "type": "repeatingGroup", "key": "group", "label": "Group", "minRepeats": asked,
              "fields": [{ "type": "shortText", "key": "item", "label": "Item" }] }]));
        let group = form.field("group").unwrap().field;
        assert_eq!(
            form.paper(),
            [Block::Table {
                group,
                empty_lines: lines
            }]
        );
    }
}
