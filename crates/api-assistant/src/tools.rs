//! Which tools somebody has, and which model answers.

use openrunic_agent_tools::Tool;
use openrunic_api_core::{About, Caller, Json, Method, Problem, Route, Shared, signed_in};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    TAG, path,
    realtime::TurnDetection,
    session::{Assisted, asker},
};

/// What the assistant can do for somebody.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsAnswer {
    /// The model that answers. Whoever uses the assistant is shown this on the same screen: that nothing
    /// leaves the practice without anybody knowing is a promise, and here is where it can be seen.
    pub model: ModelAnswer,
    /// The tools they have. One they may not use is not in here and not said to be missing either.
    pub tools: Vec<ToolAnswer>,
    /// Where dictation goes, when there is a service for it. Whoever is about to press the button can see
    /// that before anything is recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dictation: Option<DictationAnswer>,
}

/// The model that answers.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelAnswer {
    /// What its endpoint calls it.
    pub model_id: String,
    /// The host of the endpoint.
    pub endpoint_host: String,
    /// Whether that is somebody else's.
    pub remote: bool,
    /// Whether what is asked leaves the practice's own network.
    pub data_leaves_deployment: bool,
}

/// A tool of the assistant.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolAnswer {
    /// Which one, such as `chart.search`.
    pub id: String,
    /// `READ` when it only reads, and `DRAFT` when it prepares a change.
    pub tier: String,
    /// What it is for.
    pub summary: String,
    /// The permissions it takes.
    pub required_scopes: Vec<String>,
    /// Whether a person has to confirm what it does: `never`, because it only reads, or `always`.
    pub approval: String,
}

/// Where dictation goes.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationAnswer {
    /// The address of the service.
    pub endpoint: String,
    /// The agreement that was signed with whoever runs it.
    pub agreement: String,
    /// The languages it understands.
    pub languages: Vec<String>,
    /// Who says when somebody has finished speaking.
    pub turn_detection: TurnDetection,
}

/// What the answer says about dictation, which stays the same for everybody.
struct Told(Option<DictationAnswer>);

pub(crate) fn route(dictation: Option<DictationAnswer>) -> Route {
    Route::new(
        Method::GET,
        path::TOOLS,
        signed_in(list),
        About {
            operation: "listAgentTools",
            tag: TAG,
            summary: "List the assistant capabilities this caller can reach.",
            description: "Deny by default: a capability the caller was not granted is absent from \
                this list rather than listed as forbidden. The response also names the model and \
                states whether data leaves the deployment.",
            answers: &[(
                200,
                "The capabilities available to this caller, and the model behind them.",
            )],
        },
    )
    .with(std::sync::Arc::new(Told(dictation)))
}

async fn list(
    caller: &mut Caller,
    Assisted { assistant, .. }: Assisted,
    Shared(told): Shared<Told>,
) -> Result<Json<ToolsAnswer>, Problem> {
    let asker = asker(caller, None)?;
    let model = assistant.model();
    Ok(Json(ToolsAnswer {
        model: ModelAnswer {
            model_id: model.model.clone(),
            endpoint_host: model.host.clone(),
            remote: model.leaves_deployment,
            data_leaves_deployment: model.leaves_deployment,
        },
        tools: assistant.tools(&asker).map(ToolAnswer::from).collect(),
        dictation: told.0.clone(),
    }))
}

impl From<&Tool> for ToolAnswer {
    fn from(tool: &Tool) -> Self {
        let tool = &tool.definition;
        Self {
            id: tool.id.to_owned(),
            tier: json!(tool.tier).as_str().unwrap_or_default().to_owned(),
            summary: tool.summary.to_owned(),
            required_scopes: tool.scopes.iter().map(|&scope| scope.to_owned()).collect(),
            approval: tool.tier.approval().to_owned(),
        }
    }
}
