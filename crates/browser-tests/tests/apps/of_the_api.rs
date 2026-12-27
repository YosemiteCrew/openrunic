//! Whether what the portal's tests answer in the place of its API is something the API can say.
//!
//! The portal reads an answer with the types the API writes it with. A page that is right for anything else
//! is of no use to a patient, and one that cannot read its answer shows an error, which fits every window.

use crate::patient_record::record;
use crate::portal::{capabilities, dictation, pieces};
use crate::portal_layout::{filled, long_word};
use openrunic_api_assistant::tools::{DictationAnswer, ToolsAnswer};
use openrunic_api_assistant::turns::Event;
use openrunic_api_portal::appointments::AppointmentsAnswer;
use openrunic_api_portal::forms::FormAnswer;
use openrunic_api_portal::health_record::HealthRecordAnswer;
use openrunic_api_portal::home::HomeAnswer;
use openrunic_api_portal::messages::ThreadAnswer;
use openrunic_api_portal::patient::PatientAnswer;
use openrunic_api_portal::statements::StatementAnswer;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, from_value, json, to_value};

/// What the API would say in place of this, if it can read it.
fn said<T: DeserializeOwned + Serialize>(answer: &Value) -> Result<Value, String> {
    let read: T = from_value(answer.clone()).map_err(|why| why.to_string())?;
    Ok(to_value(read).unwrap())
}

fn said_of_a_patient(record: &Value) -> Result<Value, String> {
    Ok(json!({
        "patient": said::<PatientAnswer>(&record["patient"])?,
        "home": said::<HomeAnswer>(&record["home"])?,
        "health-record": said::<HealthRecordAnswer>(&record["health-record"])?,
        "messages": said::<Vec<ThreadAnswer>>(&record["messages"])?,
        "appointments": said::<AppointmentsAnswer>(&record["appointments"])?,
        "forms": said::<Vec<FormAnswer>>(&record["forms"])?,
        "statements": said::<Vec<StatementAnswer>>(&record["statements"])?,
    }))
}

#[test]
fn the_record_is_one_the_api_can_give() {
    assert_eq!(said_of_a_patient(&record()), Ok(record()));
}

/// The layout tests leave alone what cannot be a long word, and nothing else: that would be a text nobody
/// looks at.
#[test]
fn a_long_word_is_wherever_the_api_can_say_one() {
    let (filled, left_alone) = filled(&record());
    assert_eq!(said_of_a_patient(&filled).as_ref(), Ok(&filled));
    for place in left_alone {
        let mut with_one_more = filled.clone();
        let words = with_one_more.pointer_mut(&place).unwrap().take();
        // Of a currency only the API's description says that it has three letters. A second one, or a word
        // that happens to be three capitals, is something to look at before it is left out.
        if words != "GBP" {
            *with_one_more.pointer_mut(&place).unwrap() = long_word().into();
            let said = said_of_a_patient(&with_one_more);
            assert!(said.is_err(), "{place} is left alone, and can be anything");
        }
    }
}

#[test]
fn the_assistant_is_one_a_practice_can_have() {
    assert_eq!(said::<ToolsAnswer>(&capabilities()), Ok(capabilities()));
    assert_eq!(said::<DictationAnswer>(&dictation()), Ok(dictation()));
    for piece in pieces() {
        assert_eq!(said::<Event>(&piece), Ok(piece));
    }
}
