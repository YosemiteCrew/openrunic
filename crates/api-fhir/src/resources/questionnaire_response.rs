//! Forms that somebody filled in.

use std::collections::HashMap;

use openrunic_api_core::{Permission, Problem};
use openrunic_database::{
    Filter, Order,
    tables::forms::{FormDefinition, FormSubmission},
};
use openrunic_fhir::{form, questionnaire_response};
use openrunic_forms_engine::Form;
use serde_json::Value;
use uuid::Uuid;

use super::questionnaire::address;
use crate::{
    parameter::Parameter,
    resource::{Parts, Records, Resource},
};

impl Resource for FormSubmission {
    const KIND: &'static str = "QuestionnaireResponse";
    const PROFILE: Option<&'static str> = Some("us-core-questionnaireresponse");
    const NEEDS: Permission = Permission::FormRead;
    const PARAMETERS: &'static [Parameter] = &[Parameter::patient()];
    const ORDER: &'static [Order] = &[Order::Falling("effectiveAt")];
    type Parts = Forms;

    fn write(&self, forms: &Forms) -> Result<Value, String> {
        let why = match forms.asked.get(&self.form_definition_id) {
            Some(Ok(form)) => return Ok(questionnaire_response(self, form, &forms.address)),
            Some(Err(why)) => why,
            None => "The form that was filled in is not there.",
        };
        // Nobody can read answers without the questions.
        Err(format!(
            "QuestionnaireResponse/{} is left out. {why}",
            self.id
        ))
    }
}

/// The forms that were filled in, for the answers on a page. Most of those are to the same one, so each
/// form is read and compiled once.
pub struct Forms {
    /// Each of them, or why it cannot be read any more.
    asked: HashMap<Uuid, Result<Form, String>>,
    /// The address that they are published under.
    address: String,
}

impl Parts<FormSubmission> for Forms {
    async fn of(answers: &[FormSubmission], records: &mut Records<'_>) -> Result<Self, Problem> {
        let asked = answers.iter().map(|answer| answer.form_definition_id);
        let asked = Filter::default().is_one_of("id", asked);
        let asked: Vec<FormDefinition> = records.all(&asked, &[]).await?;
        let compiled = |row: &FormDefinition| (row.id, form(row).map_err(|why| why.to_string()));
        Ok(Self {
            asked: asked.iter().map(compiled).collect(),
            address: address(records.installation),
        })
    }
}
