//! The forms of a practice: drawing one up, publishing a version of it and retiring it.

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Id, Json, Kind, Method, Page, Paging,
    Permission, Problem, Query, Resource, Route, needs, transition,
};
use openrunic_database::{
    Filter,
    tables::forms::{FormBinding, FormDefinition, FormStatus},
};
use openrunic_fhir::FormError;
use openrunic_forms_engine::{Binding, CompileError, Definition, Field, Form, Mistake};
use openrunic_schema::{Broken, Instant, Issue, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    iter, mem,
};
use uuid::Uuid;

use crate::path;

/// Which versions of which forms to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DefinitionQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// The versions of the form with this key.
    #[schemars(length(min = 1, max = 64))]
    pub key: Option<String>,
    /// In this state.
    pub status: Option<FormStatus>,
    /// Filled in there.
    pub bind_to: Option<FormBinding>,
    /// What to sort by.
    #[serde(default)]
    pub sort: DefinitionSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of forms can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DefinitionSort {
    /// By key, and by version among those of the same form.
    #[default]
    Key,
    /// By version.
    Version,
    /// By when they were recorded.
    CreatedAt,
}

/// A version of a form to record.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewDefinition {
    /// What the form is known by in every version, such as `intake-vitals`.
    #[schemars(length(min = 1, max = 64), regex(pattern = KEY))]
    pub key: String,
    /// Which version of it this is. No other of the same form has the number.
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub version: i32,
    /// What state it is in. It is a draft unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<FormStatus>,
    /// What it is called on the page.
    #[schemars(length(min = 1, max = 256))]
    pub title: String,
    /// What it is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub description: Option<String>,
    /// Where it is filled in.
    pub bind_to: FormBinding,
    /// What it asks: `fields`, as `openrunic-forms-engine` describes them. A draft may be unfinished, and
    /// what is wrong with it is said when it is published.
    pub definition: Map<String, Value>,
    /// What a program made of the form for its own use. It is kept as it is, and nothing here reads it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compiled: Option<Map<String, Value>>,
    /// Which answers are to be indexed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub promotion_manifest: Option<PromotionManifest>,
}

/// Lowercase words with hyphens between them.
const KEY: &str = "^[a-z][a-z0-9-]*$";

impl Rules for NewDefinition {
    fn check(&self, broken: &mut Broken<'_>) {
        if let Some(manifest) = &self.promotion_manifest {
            broken.within("promotionManifest", manifest);
        }
    }
}

/// Which answers to a form are indexed, and as what. It is kept with the form. Nothing fills or reads
/// such an index yet.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PromotionManifest {
    /// The key of the form.
    #[schemars(length(min = 1, max = 64))]
    pub definition_key: String,
    /// Its version.
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub definition_version: i32,
    /// The fields whose answers are indexed.
    #[schemars(length(max = 200))]
    pub fields: Vec<PromotedField>,
}

impl Rules for PromotionManifest {
    fn check(&self, broken: &mut Broken<'_>) {
        for (place, field) in self.fields.iter().enumerate() {
            broken.unless(
                field.r#type != PromotedAs::Quantity || field.unit.is_some(),
                &format!("fields.{place}.unit"),
                "a promoted quantity field must declare a default unit",
            );
        }
        let mut seen = HashSet::new();
        broken.unless(
            self.fields
                .iter()
                .all(|field| seen.insert(&field.field_key)),
            "fields",
            "a field may appear in the promotion manifest only once",
        );
    }
}

/// A field whose answers are indexed.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PromotedField {
    /// The key of the field in the form.
    #[schemars(length(min = 1, max = 64), regex(pattern = "^[a-zA-Z][a-zA-Z0-9_]*$"))]
    pub field_key: String,
    /// What its answers are indexed as.
    pub r#type: PromotedAs,
    /// The code system of a coded field, unless every answer names its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 255))]
    pub code_system: Option<String>,
    /// The unit of a quantity.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub unit: Option<String>,
    /// Whether one form can have several answers to it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeating: Option<bool>,
}

/// What an answer can be indexed as.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PromotedAs {
    /// Words.
    Text,
    /// A number without a unit.
    Number,
    /// A day or a moment.
    Date,
    /// Yes or no.
    Boolean,
    /// A code and its system.
    Code,
    /// A number and its unit.
    Quantity,
}

/// What to change about a version of a form. What is not mentioned stays as it is.
///
/// Publishing and retiring are no change. Each has an address of its own, where the state is written
/// together with the moment and the name that belong to it.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DefinitionChange {
    /// What the form is known by. Only a draft can get another one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64), regex(pattern = KEY))]
    pub key: Option<String>,
    /// What it is called on the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub title: Option<String>,
    /// What it is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub description: Option<String>,
    /// Where it is filled in. Only a draft can be moved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bind_to: Option<FormBinding>,
    /// What it asks. This replaces all of it, and only in a draft.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definition: Option<Map<String, Value>>,
}

impl Rules for DefinitionChange {}

/// Which draft of a form somebody has read before they change or publish it.
///
/// A change replaces every question of the form at once. So without this the second of two people who have
/// the same draft open would throw away what the first has added, or publish questions that they have never
/// seen.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    /// The `updatedAt` of the form as it was read. When somebody has changed it since then, nothing is done.
    /// Without it nothing is compared.
    pub unchanged_since: Option<Instant>,
}

impl Seen {
    fn is_current(self, form: &FormDefinition) -> Result<(), Problem> {
        match self.unchanged_since {
            Some(at) if at != form.updated_at => {
                let why = "Somebody has changed this form since it was read. Read it again first.";
                Err(Problem::conflict(why))
            }
            _ => Ok(()),
        }
    }
}

/// What there is to say when a version is published.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Publication {
    /// Which version. It has to be the one in the address, so that nobody freezes another by mistake.
    pub form_definition_id: Uuid,
    /// What a program made of the form for its own use. It is kept as it is and nothing here reads it, so
    /// an empty object will do.
    pub compiled: Map<String, Value>,
    /// Which answers are indexed. Without it they are those that the form itself marks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub promotion_manifest: Option<PromotionManifest>,
    /// When it was published, if that was not just now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_at: Option<Instant>,
}

impl Rules for Publication {
    fn check(&self, broken: &mut Broken<'_>) {
        if let Some(manifest) = &self.promotion_manifest {
            broken.within("promotionManifest", manifest);
        }
    }
}

/// What there is to say when a version is retired.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Retirement {
    /// When it was retired, if that was not just now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retired_at: Option<Instant>,
}

impl Rules for Retirement {}

/// A version of a form.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DefinitionAnswer {
    /// Which one.
    pub id: Uuid,
    /// What the form is known by in every version.
    pub key: String,
    /// Which version of it this is.
    pub version: i32,
    /// What state it is in.
    pub status: FormStatus,
    /// What it is called on the page.
    pub title: String,
    /// What it is for.
    pub description: Option<String>,
    /// Where it is filled in.
    pub bind_to: FormBinding,
    /// What it asks.
    pub definition: Map<String, Value>,
    /// What the program that published it made of it.
    pub compiled: Option<Map<String, Value>>,
    /// Which answers are indexed, and as what. Nothing fills or reads such an index yet.
    pub promotion_manifest: Option<Map<String, Value>>,
    /// When it was published.
    pub published_at: Option<Instant>,
    /// Who published it.
    pub published_by_id: Option<Uuid>,
    /// When it was retired.
    pub retired_at: Option<Instant>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl DefinitionAnswer {
    /// The form that it describes, or nothing when nobody could fill that in: a draft can be wrong, and one that was
    /// recorded in another way as well.
    #[must_use]
    pub fn form(&self) -> Option<Form> {
        let fields = self.definition.get("fields").map(Vec::deserialize);
        let definition = Definition {
            key: self.key.clone(),
            version: self.version,
            title: self.title.clone(),
            description: self.description.clone(),
            bind_to: match self.bind_to {
                FormBinding::Patient => Binding::Patient,
                FormBinding::Encounter => Binding::Encounter,
                FormBinding::Portal => Binding::Portal,
                FormBinding::Referral => Binding::Referral,
            },
            fields: fields.transpose().ok()?.unwrap_or_default(),
        };
        Form::compile(definition).ok()
    }
}

impl From<FormDefinition> for DefinitionAnswer {
    fn from(row: FormDefinition) -> Self {
        Self {
            id: row.id,
            key: row.key,
            version: row.version,
            status: row.status,
            title: row.title,
            description: row.description,
            bind_to: row.bind_to,
            definition: object(row.definition).unwrap_or_default(),
            compiled: row.compiled.and_then(object),
            promotion_manifest: row.promotion_manifest.and_then(object),
            published_at: row.published_at,
            published_by_id: row.published_by_id,
            retired_at: row.retired_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// The object in a column. The database only says that it holds JSON, and a list of forms has to open
/// whatever was written there.
pub(crate) fn object(column: Value) -> Option<Map<String, Value>> {
    match column {
        Value::Object(fields) => Some(fields),
        _ => None,
    }
}

const FORMS: Resource = Resource {
    path: path::DEFINITIONS,
    one: "form definition",
    many: "form definitions",
    operation: "FormDefinition",
    tag: "forms",
    read: Permission::FormRead,
    write: Permission::FormWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    let (tag, id) = (FORMS.tag, "form definition id (UUIDv7).");
    let taken = "That key and version exist, or the version is frozen.";
    let closed = "The record is not in a state that allows this.";
    let wrong = "The body failed validation, or the form does not compile.";
    let as_it_is = &[(200, "The form definition.")];
    vec![
        FORMS.list(list).describe(
            "One row per version of a form. `status` narrows to the versions worth offering; the \
             current one is the highest `version` that is PUBLISHED.",
        ),
        FORMS.create(draw_up).says(409, taken).says(422, wrong),
        FORMS.read(read),
        FORMS.update(edit).says(
            409,
            "That key and version exist, the version is frozen, or it was changed after \
             `unchangedSince`.",
        ),
        Route::new(
            Method::POST,
            path::publish_definition("{id}"),
            needs(Permission::FormWrite, publish),
            About {
                operation: "publishFormDefinition",
                tag,
                summary: "Publish a form definition.",
                description: "DRAFT becomes PUBLISHED, stamping who published it and when, and \
                              storing the compiled artefacts and the promotion manifest. Publishing \
                              freezes the version: its key, its binding and its authored document \
                              stop being editable, because an in-flight submission has to keep the \
                              definition it was authored against.",
                answers: as_it_is,
            },
        )
        .id_is(id)
        .says(
            409,
            "The record is not in a state that allows this, or was changed after `unchangedSince`.",
        )
        .says(422, wrong),
        Route::new(
            Method::POST,
            path::retire_definition("{id}"),
            needs(Permission::FormWrite, retire),
            About {
                operation: "retireFormDefinition",
                tag,
                summary: "Retire a form definition.",
                description: "PUBLISHED becomes RETIRED, stamping when. RETIRED is terminal, and \
                              past submissions against the version keep it.",
                answers: as_it_is,
            },
        )
        .id_is(id)
        .says(409, closed),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<DefinitionQuery>,
) -> Result<Json<Page<DefinitionAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("key", query.key)
        .maybe_is("status", query.status)
        .maybe_is("bindTo", query.bind_to);
    let order = match query.sort {
        DefinitionSort::Key => vec![query.order.of("key"), query.order.of("version")],
        DefinitionSort::Version => vec![query.order.of("version")],
        DefinitionSort::CreatedAt => vec![query.order.of("createdAt")],
    };
    let page = caller
        .list::<FormDefinition>(&filter, &order, query.paging)
        .await?;
    Ok(Json(page.map(DefinitionAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<DefinitionAnswer>, Problem> {
    Ok(Json(caller.read::<FormDefinition>(id).await?.into()))
}

async fn draw_up(
    caller: &mut Caller,
    Body(new): Body<NewDefinition>,
) -> Result<Created<DefinitionAnswer>, Problem> {
    for_the_practice(caller).await?;
    let form: FormDefinition = caller.insert(&new).await?;
    // It can be recorded as a published one at once, and then nothing else comes between it and
    // whoever fills it in.
    if form.status == FormStatus::Published {
        compiled(&form)?;
    }
    Ok(Created::at(path::definition(form.id), form.into()))
}

/// What becomes of a form. A draft that nobody wants is never published: there is nothing to retire about
/// a form that nobody could fill in.
const fn next(status: FormStatus) -> &'static [FormStatus] {
    match status {
        FormStatus::Draft => &[FormStatus::Published],
        FormStatus::Published => &[FormStatus::Retired],
        FormStatus::Retired => &[],
    }
}

/// What was filled in is read against the version it was filled in on. Another question, another place to
/// ask it or another name would change what those answers mean, so from the moment somebody could have
/// begun to answer, a change is a new version.
async fn edit(
    caller: &mut Caller,
    Id(id): Id,
    Query(seen): Query<Seen>,
    Change(change): Change<DefinitionChange>,
) -> Result<Json<DefinitionAnswer>, Problem> {
    for_the_practice(caller).await?;
    let form = caller.hold::<FormDefinition>(id).await?;
    seen.is_current(&form)?;
    let meant = [
        ("key", change.key.is_some()),
        ("bindTo", change.bind_to.is_some()),
        ("definition", change.definition.is_some()),
    ];
    let frozen = meant.into_iter().filter(|(_, is_meant)| *is_meant);
    let frozen: Vec<_> = frozen.map(|(name, _)| name).collect();
    if form.status != FormStatus::Draft && !frozen.is_empty() {
        let why = format!(
            "A {} form definition is frozen. Publish a new version instead of changing {}.",
            json!(form.status).as_str().unwrap_or_default(),
            frozen.join(", "),
        );
        let problem = Problem::new(Kind::InvalidTransition, why);
        return Err(frozen.into_iter().fold(problem, |problem, name| {
            problem.at(name, "frozen once the version is published")
        }));
    }
    Ok(Json(caller.update(form, &change).await?.into()))
}

async fn publish(
    caller: &mut Caller,
    Id(id): Id,
    Query(seen): Query<Seen>,
    Body(publication): Body<Publication>,
) -> Result<Json<DefinitionAnswer>, Problem> {
    let publisher = caller.user().await?;
    if publication.form_definition_id != id {
        let why = "must be the definition named in the path";
        return Err(Problem::invalid("formDefinitionId", why));
    }
    let row = caller.hold::<FormDefinition>(id).await?;
    seen.is_current(&row)?;
    let published = FormStatus::Published;
    transition("form definition", row.status, published, next(row.status))?;
    let form = compiled(&row)?;
    let manifest = match publication.promotion_manifest {
        Some(manifest) => json!(manifest),
        None => json!(form.manifest()),
    };
    let change = json!({
        "status": published,
        "compiled": publication.compiled,
        "promotionManifest": manifest,
        "publishedAt": publication.published_at.unwrap_or(caller.now()),
        "publishedById": publisher,
    });
    Ok(Json(caller.update(row, &change).await?.into()))
}

async fn retire(
    caller: &mut Caller,
    Id(id): Id,
    Body(retirement): Body<Retirement>,
) -> Result<Json<DefinitionAnswer>, Problem> {
    for_the_practice(caller).await?;
    let form = caller.hold::<FormDefinition>(id).await?;
    let retired = FormStatus::Retired;
    transition("form definition", form.status, retired, next(form.status))?;
    let change = json!({
        "status": retired,
        "retiredAt": retirement.retired_at.unwrap_or(caller.now()),
    });
    Ok(Json(caller.update(form, &change).await?.into()))
}

/// A patient may write what they fill in, and that is the same permission. The form itself belongs to the
/// practice: everybody else fills it in as well.
async fn for_the_practice(caller: &mut Caller) -> Result<(), Problem> {
    if caller.principal().own_chart.is_some() {
        caller.user().await?;
    }
    Ok(())
}

/// Compiles a form that is to be published, or says where it goes wrong.
///
/// From then on it is filled in, read by other programs and never changed, so nobody can do anything about
/// a mistake in it later. It is read here in the same way as it is for FHIR, or something could be
/// published that cannot be handed on.
fn compiled(row: &FormDefinition) -> Result<Form, Problem> {
    let form = openrunic_fhir::form(row).map_err(|error| {
        let issues = match error {
            FormError::Refused { errors, .. } => misplaced(&row.definition, &errors),
            FormError::Unreadable { error, .. } => {
                let fields = row.definition.get("fields").and_then(Value::as_array);
                let mut issues = unreadable(fields.cloned().unwrap_or_default(), FIELDS);
                if issues.is_empty() {
                    issues.push(Issue {
                        path: FIELDS.to_owned(),
                        message: error.to_string(),
                    });
                }
                issues
            }
        };
        Problem::validation("The form does not compile.", issues)
    })?;
    if form.definition().has_question() {
        return Ok(form);
    }
    let nothing = Issue {
        path: FIELDS.to_owned(),
        message: "A form needs at least one question that somebody can answer.".to_owned(),
    };
    Err(Problem::validation("The form asks nothing.", vec![nothing]))
}

/// Where the fields of a form are.
const FIELDS: &str = "definition.fields";

/// Every mistake with the place of its field. The engine knows a field by its key only.
fn misplaced(definition: &Value, errors: &[CompileError]) -> Vec<Issue> {
    let fields = definition.get("fields").map(Vec::<Field>::deserialize);
    let fields = fields.and_then(Result::ok).unwrap_or_default();
    // The engine looks at a group and then at what is in it, and no deeper.
    let mut places: HashMap<&str, VecDeque<String>> = HashMap::new();
    for (place, field) in fields.iter().enumerate() {
        let path = format!("{FIELDS}.{place}");
        let within = field.children().iter().enumerate();
        let within = within.map(|(place, field)| (field, format!("{path}.fields.{place}")));
        for (field, path) in iter::once((field, path.clone())).chain(within) {
            places.entry(&field.key).or_default().push_back(path);
        }
    }
    let issue = |error: &CompileError| {
        let place = places.get_mut(error.field_key.as_str()).and_then(|places| {
            // This is the first thing said of a field whose key is taken, and from then on the key stands
            // for that field.
            if error.mistake == Mistake::DuplicateFieldKey {
                places.pop_front();
            }
            places.front().cloned()
        });
        Issue {
            path: place.unwrap_or_else(|| FIELDS.to_owned()),
            message: error.to_string(),
        }
    };
    errors.iter().map(issue).collect()
}

/// Every field that is none. Reading the whole form stops at the first and does not say where that was.
/// What it says can repeat what was sent, which is no harm here: a form without answers is about nobody.
fn unreadable(fields: Vec<Value>, at: &str) -> Vec<Issue> {
    let mut issues = Vec::new();
    for (place, mut field) in fields.into_iter().enumerate() {
        let path = format!("{at}.{place}");
        // A group is looked at without what is in it, or it would be blamed for a mistake in there.
        let within = match field.get_mut("fields") {
            Some(Value::Array(within)) => mem::take(within),
            _ => Vec::new(),
        };
        let within = unreadable(within, &format!("{path}.fields"));
        if let Err(error) = Field::deserialize(field) {
            let message = error.to_string();
            issues.push(Issue { path, message });
        }
        issues.extend(within);
    }
    issues
}
