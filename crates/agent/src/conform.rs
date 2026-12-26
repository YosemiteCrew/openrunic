//! Whether an endpoint can run the assistant, found out by asking it.
//!
//! Somebody points openrunic at an endpoint nobody here has seen, with a model nobody here has tried.
//! That any model will do is only an honest promise when they can find out what theirs does before a
//! clinician relies on it. So `openrunic-agent-conform` asks it thirty small questions and says what
//! works, what does not, and what the assistant does instead.
//!
//! The questions are made of invented words and small numbers. No API, no database and no patient is
//! needed for them.

mod cases;

use std::fmt;

use futures_util::StreamExt;
use openrunic_schema::Instant;

use crate::{
    Answer, Capabilities, Ended, ModelClient, ModelError, ModelRequest, Piece, Settings,
    StructuredOutput, provider,
};
use cases::{FAMILIES, Family, probes};

/// How one question went.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaseResult {
    /// Which question it was.
    pub id: String,
    /// What it is meant to find out.
    pub family: &'static str,
    /// Whether the assistant cannot do without it.
    pub required: bool,
    /// Whether it went well.
    pub passed: bool,
    /// What that means, in one sentence.
    pub detail: &'static str,
    /// Why there was no answer, when there was none.
    pub error: Option<String>,
    /// How long it took, in milliseconds.
    pub took: i64,
}

/// What an endpoint can do. It prints as the report for whoever runs it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Report {
    /// The address that was asked.
    pub endpoint: String,
    /// How each question went.
    pub results: Vec<CaseResult>,
    /// How long all of it took, in milliseconds.
    pub took: i64,
}

/// Asks an endpoint every question and says how each one went as soon as it is known, so that a slow
/// one does not look as if it had stopped.
pub async fn run(
    client: &dyn ModelClient,
    endpoint: &str,
    now: impl Fn() -> Instant,
    mut each: impl FnMut(&CaseResult),
) -> Report {
    let began = now();
    let mut results = Vec::new();
    for probe in probes() {
        let asked = now();
        let answer = answer(client, &probe.request).await;
        let ((passed, detail), error) = match answer {
            Ok(answer) => ((probe.family.assess)(&answer, probe.number), None),
            Err(error) => ((false, "The endpoint did not answer."), Some(error)),
        };
        let result = CaseResult {
            id: probe.id,
            family: probe.family.name,
            required: probe.family.required,
            passed,
            detail,
            error,
            took: now().as_millisecond() - asked.as_millisecond(),
        };
        each(&result);
        results.push(result);
    }
    Report {
        endpoint: endpoint.to_owned(),
        results,
        took: now().as_millisecond() - began.as_millisecond(),
    }
}

/// An answer the assistant would use, or why it would not.
async fn answer(client: &dyn ModelClient, request: &ModelRequest) -> Result<Answer, String> {
    let mut pieces = client.ask(request);
    while let Some(piece) = pieces.next().await {
        match piece.map_err(|error| error.to_string())? {
            Piece::Answer(answer) => {
                return match answer.ended {
                    Ended::Complete => Ok(answer),
                    Ended::CutShort => Err("The answer was cut off before its end.".to_owned()),
                    Ended::Declined => Err("The model declined to answer.".to_owned()),
                };
            }
            Piece::Text(_) | Piece::Usage(_) => {}
        }
    }
    Err(ModelError::BrokeOff.to_string())
}

impl Report {
    /// Whether the assistant can run on this endpoint at all.
    #[must_use]
    pub fn usable(&self) -> bool {
        self.results
            .iter()
            .all(|result| result.passed || !result.required)
    }

    /// What the endpoint can be relied on for.
    ///
    /// What works only sometimes counts as not working. A rule for the model that is sometimes
    /// dropped is no rule.
    #[must_use]
    pub fn capabilities(&self) -> Capabilities {
        let always = |family: &Family| {
            let (passed, asked) = self.count(family);
            asked > 0 && passed == asked
        };
        Capabilities {
            tool_choice: always(&cases::FORCED_CALL),
            parallel_tool_calls: always(&cases::PARALLEL_CALLS),
            structured_output: if always(&cases::STRUCTURED_OUTPUT) {
                StructuredOutput::Strict
            } else if self.count(&cases::STRUCTURED_OUTPUT).0 > 0 {
                StructuredOutput::JsonMode
            } else {
                StructuredOutput::PromptOnly
            },
            system_prompt: always(&cases::SYSTEM_PROMPT),
        }
    }

    /// One word for how much of what the assistant would like there is: `full`, `reduced` or
    /// `minimal`.
    #[must_use]
    pub fn tier(&self) -> &'static str {
        let capabilities = self.capabilities();
        match capabilities.structured_output {
            _ if !capabilities.system_prompt => "minimal",
            StructuredOutput::Strict if capabilities.tool_choice => "full",
            StructuredOutput::Strict | StructuredOutput::JsonMode => "reduced",
            StructuredOutput::PromptOnly => "minimal",
        }
    }

    /// How many questions of a kind went well, and how many there were.
    fn count(&self, family: &Family) -> (usize, usize) {
        let asked = self
            .results
            .iter()
            .filter(|result| result.family == family.name);
        (
            asked.clone().filter(|result| result.passed).count(),
            asked.count(),
        )
    }
}

/// Plain text, because it ends up in somebody's ticket.
impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let failures = || self.results.iter().filter(|result| !result.passed);
        let asked = self.results.len();
        let usable = if self.usable() {
            "usable"
        } else {
            "NOT USABLE"
        };
        writeln!(
            f,
            "openrunic agent conformance\nEndpoint: {}\n",
            self.endpoint
        )?;
        writeln!(f, "Result: {usable}\nCapability tier: {}", self.tier())?;
        let passed = asked - failures().count();
        writeln!(f, "Cases: {passed} of {asked} passed in {}ms", self.took)?;

        writeln!(f, "\nBy family:")?;
        for family in FAMILIES {
            let (passed, asked) = self.count(family);
            writeln!(f, "  {:20} {passed}/{asked}", family.name)?;
        }

        let capabilities = self.capabilities();
        let system_prompt = if capabilities.system_prompt {
            "sent natively"
        } else {
            "MERGED into the first message, because it was dropped"
        };
        let forced = if capabilities.tool_choice {
            "used"
        } else {
            "not used; a text-only turn is re-prompted once"
        };
        let parallel = if capabilities.parallel_tool_calls {
            "used"
        } else {
            "not used; one call per step"
        };
        let structured = match capabilities.structured_output {
            StructuredOutput::Strict => "constrained decoding",
            StructuredOutput::JsonMode => "schema in the prompt, one repair retry",
            StructuredOutput::PromptOnly => {
                "schema in the prompt, then fail closed to the deterministic path"
            }
        };
        writeln!(f, "\nWhat the loop will do on this endpoint:")?;
        writeln!(f, "  system prompt        {system_prompt}")?;
        writeln!(f, "  forced tool calls    {forced}")?;
        writeln!(f, "  parallel tool calls  {parallel}")?;
        writeln!(f, "  structured output    {structured}")?;

        if failures().next().is_some() {
            writeln!(f, "\nFailures:")?;
        }
        for failure in failures() {
            let required = if failure.required { "[required] " } else { "" };
            writeln!(f, "  {required}{}: {}", failure.id, failure.detail)?;
            if let Some(error) = &failure.error {
                writeln!(f, "      {error}")?;
            }
        }
        f.write_str(
            "\nApproval gating, tenant scoping and the audit record do not vary by endpoint.\nA weaker \
             model gets fewer tools and more confirmations, never looser rules.",
        )
    }
}

/// The command: asks the endpoint the product itself is set up with, writes line by line what comes of
/// it, and gives back the exit code. That is 0 when the assistant can run on it, 1 when it cannot, and
/// 2 when there is nothing to ask.
pub async fn command(
    source: impl Fn(&str) -> Option<String>,
    now: impl Fn() -> Instant,
    mut write: impl FnMut(&str),
) -> u8 {
    let connected = Settings::read(source).and_then(|settings| {
        let model = settings.map(|settings| settings.model);
        model
            .map(|model| Ok((provider::connect(&model)?, model)))
            .transpose()
    });
    let (client, model) = match connected {
        Ok(Some(connected)) => connected,
        Ok(None) => {
            // Saying that nothing went wrong would be a lie: nothing was asked.
            write("No inference endpoint is configured, so there is nothing to test.");
            write(
                "Set OPENRUNIC_AGENT_BASE_URL and OPENRUNIC_AGENT_MODEL, then run this again before \
                 go-live.",
            );
            return 2;
        }
        Err(reason) => {
            write(&format!("The agent subsystem will not start: {reason}"));
            return 2;
        }
    };

    write(&format!(
        "Running conformance against {} ({}).",
        model.address, model.model
    ));
    write(if model.leaves_deployment {
        "This endpoint is remote. The probes contain no patient data."
    } else {
        "This endpoint is on your own network. The probes contain no patient data in any case."
    });
    write("");
    let report = run(&*client, &model.address, now, |result| {
        let passed = if result.passed { "pass" } else { "FAIL" };
        write(&format!("  {passed}  {} ({}ms)", result.id, result.took));
    });
    let report = report.await;
    write("");
    write(&report.to_string());
    u8::from(!report.usable())
}
