//! What a tool declares, and what happens when the model calls one.

use std::{future::Future, sync::Arc};

use openrunic_schema::{Reader, document};
use schemars::JsonSchema;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{Answer, ApiClient, Credential, Error, Principal, Request, Surface, compartment};

/// How far a tool may go.
///
/// What the assistant never does has no name here: signing a note, placing an order, marking a
/// result as reviewed, submitting a claim, judging how urgent something is, writing the audit
/// trail, changing a consent, deleting anything. What has no name cannot be switched on.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Tier {
    /// It finds, orders and cites. The worst it can do is answer badly.
    ///
    /// These tools may read what a patient or somebody outside the practice wrote. An instruction
    /// hidden in there can spoil an answer and cannot cause an action, because none of these tools
    /// takes one.
    Read,
    /// It prepares a change, which has no effect until a person makes it. That person is then who
    /// the record says made it.
    ///
    /// These tools are given identifiers, codes, choices, numbers, dates and what the model wrote
    /// itself. They are never given text that was read from a record.
    Draft,
}

impl Tier {
    /// Whether a person approves what the tool does: `never`, as it only reads, or `always`.
    #[must_use]
    pub const fn approval(self) -> &'static str {
        match self {
            Self::Read => "never",
            Self::Draft => "always",
        }
    }
}

/// What a tool declares about itself.
#[derive(Clone, Copy, Debug)]
pub struct Definition {
    /// What it works on and what it does, as `appointments.propose`. The audit trail names the tool
    /// by this, so it does not change.
    pub id: &'static str,
    /// How far it may go.
    pub tier: Tier,
    /// The product it is for.
    pub surface: Surface,
    /// What a person has to be allowed to do on their own before the tool exists for them.
    pub scopes: &'static [&'static str],
    /// One sentence in the person's own words, for a list of what the assistant can do.
    pub summary: &'static str,
    /// What is shown while it runs, such as `Reading your bills`.
    pub activity: &'static str,
    /// The most rows it may give back. More than that is an error and never a shorter list.
    pub most_rows: usize,
    /// Whether it may only give back rows of the chart that is open. On the portal every tool is
    /// held to that, whatever it says here.
    pub open_chart_only: bool,
}

/// What a tool works with: who is asking, and the API to ask on their behalf.
#[derive(Clone)]
pub struct Context {
    principal: Arc<Principal>,
    credential: Credential,
    api: Arc<dyn ApiClient>,
}

impl Context {
    /// Everything the tools of one turn need.
    #[must_use]
    pub fn new(principal: Principal, credential: Credential, api: Arc<dyn ApiClient>) -> Self {
        Self {
            principal: Arc::new(principal),
            credential,
            api,
        }
    }

    /// Who is asking.
    #[must_use]
    pub fn principal(&self) -> &Principal {
        &self.principal
    }

    /// Asks the API with the person's own credential, which a tool never gets to see.
    ///
    /// # Errors
    ///
    /// When the API refuses, fails or cannot be reached.
    pub async fn call(&self, request: Request) -> Result<Value, Error> {
        self.api
            .call(request, &self.principal, &self.credential)
            .await
    }

    /// Asks the API for something `tool` knows the shape of. `what` names it for the message when
    /// it turns out to look different: an answer is read whole or not at all, so nobody has to
    /// decide which half of it was right.
    ///
    /// # Errors
    ///
    /// As [`Context::call`], and when the answer has another shape.
    pub async fn read<T: DeserializeOwned + JsonSchema>(
        &self,
        tool: &'static str,
        what: &'static str,
        request: Request,
    ) -> Result<T, Error> {
        let answer = self.call(request).await?;
        openrunic_schema::read(answer).map_err(|_| Error::Unexpected { tool, what })
    }
}

type Run = dyn Fn(Value, Context) -> Answer<'static> + Send + Sync;

/// A tool the model can be offered.
pub struct Tool {
    /// What it declares.
    pub definition: Definition,
    /// What it takes, as the JSON Schema the model is shown.
    pub parameters: Value,
    /// What it gives back, for the checks a registry makes.
    pub(crate) gives: Value,
    run: Box<Run>,
}

impl Tool {
    /// A tool that does `act` with an `I` and gives back an `O`.
    ///
    /// The type `I` is both what the model is told to send and what is checked when it does. A doc
    /// comment on it or on one of its fields becomes a description the model reads.
    pub fn new<I, O, F>(
        definition: Definition,
        act: impl Fn(I, Context) -> F + Send + Sync + 'static,
    ) -> Self
    where
        I: DeserializeOwned + JsonSchema + 'static,
        O: Serialize + DeserializeOwned + JsonSchema + 'static,
        F: Future<Output = Result<O, Error>> + Send + 'static,
    {
        let mut parameters = document::<I>();
        if let Some(parameters) = parameters.as_object_mut() {
            // It is what this program calls the type, and says nothing to a model.
            parameters.shift_remove("title");
        }
        let parts = Arc::new((Reader::<I>::default(), act, Reader::<O>::default()));
        let run = move |sent, context: Context| -> Answer<'static> {
            let parts = Arc::clone(&parts);
            Box::pin(async move {
                let (inputs, act, outputs) = &*parts;
                let Definition { id, .. } = definition;
                // Refused and not repaired. Guessing what was meant is how a wrong row gets read.
                let input = inputs.read(sent).map_err(|_| Error::Arguments(id))?;
                compartment::enter(&definition, context.principal())?;
                let output = act(input, context.clone()).await?;
                let output = serde_json::to_value(output).map_err(|_| Error::Output(id))?;
                if outputs.read(output.clone()).is_err() {
                    return Err(Error::Output(id));
                }
                compartment::check(&output, &definition, context.principal())?;
                Ok(output)
            })
        };
        Self {
            definition,
            parameters,
            gives: document::<O>(),
            run: Box::new(run),
        }
    }

    /// Checks what the model sent, does it, and checks what comes back, first against what the tool
    /// says it gives and then against whose rows the person may see.
    ///
    /// # Errors
    ///
    /// When any of those checks fails, or the tool does.
    pub async fn run(&self, sent: Value, context: &Context) -> Result<Value, Error> {
        (self.run)(sent, context.clone()).await
    }
}
