//! The forms of the practice: which there are, their versions, and the builder in which the next one is drawn up.
//!
//! A version that was published never changes, because what somebody answered three years ago is read against the form they
//! saw. So whatever is changed in one begins the next version, which is a draft until it is published.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use maud::{Html, html};
use openrunic_api_core::{Flag, Page as Rows, Paging, Permission};
use openrunic_api_forms::definitions::{
    DefinitionAnswer, DefinitionChange, DefinitionQuery, NewDefinition, Seen,
};
use openrunic_api_forms::path;
use openrunic_api_forms::submissions::{SubmissionAnswer, SubmissionQuery};
use openrunic_api_platform::path::ME;
use openrunic_api_platform::session::MeAnswer;
use openrunic_app_core::{
    Answer, Asked, Change, Command, Failure, FailureKind, Form, Message, Mistakes, Page, Reply,
    Visit, address, field, format,
};
use openrunic_database::tables::forms::{FormBinding, FormStatus};
use openrunic_i18n::{Language, Message as Words, counted, message, say, verbatim};
use openrunic_ui::{
    Alert, AlertTone, Badge, BadgeTone, Button, ButtonVariant, Card, EmptyState, Icon, Press, Size,
    Switch, Tag,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::builder::{self, Draft, Edited, Step};
use crate::shared::{breadcrumb, known};
use crate::{new_form, preview, publish};

/// The address of the page.
pub(crate) const FORMS: &str = "/admin/forms";

/// What the address of the page says.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    /// The form, by the key that all of its versions have. The first one when nobody says.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub form: String,
    /// The version. It is the newest one when nobody says, and when this is a version of another form.
    pub version: Option<Uuid>,
    /// The field whose properties are open.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub field: String,
    /// Where the form is shown as it will be filled in. Without it the page has the builder.
    pub preview: Option<preview::Surface>,
}

/// Where somebody fills a form in, in words.
pub(crate) const fn purpose(bind_to: FormBinding) -> Words {
    match bind_to {
        FormBinding::Patient => message!("admin.forms.purpose.demographics"),
        FormBinding::Encounter => message!("admin.forms.purpose.encounter"),
        FormBinding::Portal => message!("admin.forms.purpose.portalIntake"),
        FormBinding::Referral => message!("admin.forms.purpose.referral"),
    }
}

/// The forms of the practice, and the one that is open.
pub(crate) struct Library {
    /// The newest version of every form.
    pub forms: Vec<DefinitionAnswer>,
    /// There is none only when there are no forms at all.
    open: Option<Open>,
    /// Whether whoever is looking may change them. The API decides that each time, so this is only for not offering what
    /// it would refuse, and it says yes when nobody could be asked.
    pub may_write: bool,
}

/// The version of a form that the page is about.
pub(crate) struct Open {
    pub version: DefinitionAnswer,
    /// All versions of the same form, the newest first.
    versions: Vec<DefinitionAnswer>,
    /// How often this version was filled in, for whoever may know.
    responses: Option<u64>,
}

impl Library {
    /// Asks for all of them. A form that the address names and that is not there is a failure.
    pub(crate) async fn of(visit: &Visit, shown: &Shown) -> Answer<Self> {
        let every: Vec<DefinitionAnswer> = visit
            .all(path::DEFINITIONS, &DefinitionQuery::default())
            .await?;
        let me: Option<MeAnswer> = visit.get(ME).await.ok();
        let may_write = me.is_none_or(|me| me.permissions.contains(&Permission::FormWrite));
        let mut forms: BTreeMap<String, Vec<DefinitionAnswer>> = BTreeMap::new();
        for version in every {
            forms.entry(version.key.clone()).or_default().push(version);
        }
        for versions in forms.values_mut() {
            versions.sort_by_key(|version| Reverse(version.version));
        }
        let versions = if shown.form.is_empty() {
            forms.values().next()
        } else {
            forms.get(&shown.form)
        };
        let versions = versions.cloned().unwrap_or_default();
        let newest = forms
            .into_values()
            .filter_map(|form| form.into_iter().next());
        let forms = newest.collect();
        let mut named = versions.iter();
        let named = named.find(|version| Some(version.id) == shown.version);
        let Some(version) = named.or(versions.first()).cloned() else {
            return if shown.form.is_empty() {
                Ok(Self {
                    forms,
                    open: None,
                    may_write,
                })
            } else {
                Err(Failure::new(FailureKind::NotFound))
            };
        };
        let query = SubmissionQuery {
            paging: Paging {
                page_size: 1,
                leave_out_closed: Some(Flag::True),
                ..Paging::default()
            },
            form_definition_id: Some(version.id),
            ..SubmissionQuery::default()
        };
        let responses: Option<Rows<SubmissionAnswer>> =
            known(visit.find(path::SUBMISSIONS, &query).await)?;
        Ok(Self {
            forms,
            open: Some(Open {
                version,
                versions,
                // None of the answers is shown here, so those in charts that are closed to whoever looks count as well.
                responses: responses
                    .map(|rows| rows.page.total + rows.left_out.unwrap_or_default()),
            }),
            may_write,
        })
    }

    /// The version that is open, for a page that makes no sense without one.
    pub(crate) fn open(&self) -> Answer<&Open> {
        let missing = || Failure::new(FailureKind::NotFound);
        self.open.as_ref().ok_or_else(missing)
    }
}

impl Open {
    fn is_newest(&self) -> bool {
        let newest = self.versions.first();
        newest.is_some_and(|newest| newest.id == self.version.id)
    }

    pub(crate) fn is_draft(&self) -> bool {
        self.version.status == FormStatus::Draft
    }

    /// Whether it takes changes. One to an old version would throw away what came after it.
    pub(crate) fn takes_changes(&self) -> bool {
        self.is_draft() || self.is_newest()
    }

    /// The version that a change is kept in.
    fn next(&self) -> i32 {
        let number = self.version.version;
        if self.is_draft() { number } else { number + 1 }
    }

    /// Says that it can never change again, for a version of which that is true.
    pub(crate) fn settled(&self, t: Language) -> Option<String> {
        let number = verbatim(self.version.version);
        match self.version.status {
            FormStatus::Draft => None,
            FormStatus::Published => Some(say!(t, "admin.forms.immutable.title", version = number)),
            FormStatus::Retired => Some(say!(t, "admin.forms.retired.title", version = number)),
        }
    }

    /// The same page, whatever else was open on it.
    pub(crate) fn address(&self) -> Shown {
        Shown {
            form: self.version.key.clone(),
            version: (!self.is_newest()).then_some(self.version.id),
            ..Shown::default()
        }
    }

    /// Keeps a definition: in the draft, or as the draft of the next version.
    async fn keep(
        &self,
        change: &Change<Draft>,
        edited: Edited,
    ) -> Result<DefinitionAnswer, Mistakes> {
        let version = &self.version;
        if self.is_draft() {
            let seen = Seen {
                unchanged_since: Some(version.updated_at),
            };
            let new = DefinitionChange {
                definition: Some(edited.definition),
                ..DefinitionChange::default()
            };
            let address = address(&path::definition(version.id), &seen);
            return change.patch(&address, &new).await;
        }
        let new = NewDefinition {
            key: version.key.clone(),
            version: self.next(),
            status: Some(FormStatus::Draft),
            title: version.title.clone(),
            description: version.description.clone(),
            bind_to: version.bind_to,
            definition: edited.definition,
            compiled: None,
            promotion_manifest: None,
        };
        change.post(path::DEFINITIONS, &new).await
    }
}

pub(crate) async fn show(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    let library = Library::of(&visit, &shown).await;
    page(&visit, &shown, library, Beside::default())
}

/// Adds a field, or changes, moves or removes the one that is open.
pub(crate) async fn edit(Asked(shown): Asked<Shown>, change: Change<Draft>) -> Answer<Reply> {
    let t = change.t;
    let subject = say!(t, "admin.forms.subject");
    let about = |failure: Failure| failure.about(subject);
    // A form is changed in the builder, so that is where the answer is given.
    let shown = Shown {
        preview: None,
        ..shown
    };
    let library = Library::of(&change, &shown).await.map_err(about)?;
    let open = library.open().map_err(about)?;
    let draft = &change.values;
    let edited = if open.takes_changes() {
        draft.apply(t, &open.version.definition, &shown.field)
    } else {
        Err(refused(say!(t, "admin.forms.changedMeanwhile")))
    };
    let field = edited
        .as_ref()
        .map_or_else(|_| String::new(), |edited| edited.field.clone());
    let there = |kept: &DefinitionAnswer| {
        let there = Shown {
            field,
            version: (kept.id == open.version.id)
                .then(|| open.address().version)
                .flatten(),
            form: kept.key.clone(),
            ..Shown::default()
        };
        let page = if draft.step == Step::Publish {
            publish::PUBLISH
        } else {
            FORMS
        };
        address(page, &there)
    };
    let is_there = |edited: &Edited| edited.definition == open.version.definition;
    let is_overtaken = draft.seen != Some(open.version.updated_at);
    let kept = match edited {
        // Whoever only goes on has nothing to keep unless they have typed something.
        Ok(edited) if draft.only_goes_on() && is_there(&edited) => {
            return change.go(there(&open.version));
        }
        _ if is_overtaken => Err(refused(say!(t, "admin.forms.changedMeanwhile"))),
        Ok(edited) => open.keep(&change, edited).await,
        Err(mistakes) => Err(mistakes),
    };
    match kept {
        Ok(kept) => {
            let version = verbatim(kept.version);
            let title = say!(t, "admin.forms.kept.title", version = version);
            let message = Message::done(title, say!(t, "admin.forms.kept.message"));
            change.done(there(&kept), message)
        }
        Err(mistakes) => {
            let name = builder::form_name(&shown.field);
            let form = change.form(&mistakes).named(name);
            let beside = Beside {
                sent: Some(&form),
                is_overtaken,
                ..Beside::default()
            };
            change.again(&mistakes, page(&change, &shown, Ok(library), beside)?)
        }
    }
}

/// What a page refuses by itself, because what it was asked for is not possible any more. Nothing was sent to the API.
pub(crate) fn refused(why: &str) -> Mistakes {
    let mut failure = Failure::new(FailureKind::Refused);
    why.clone_into(&mut failure.detail);
    failure.into()
}

/// What stands on the page besides the form.
#[derive(Default)]
pub(crate) struct Beside<'a, 'b> {
    /// What came back, with what is wrong with it.
    pub sent: Option<&'a Form<'b, Draft>>,
    /// Whether somebody else has changed the form since the page was drawn that this came from.
    pub is_overtaken: bool,
    /// A drawer or a question.
    pub over: Option<Html>,
}

pub(crate) fn page(
    visit: &Visit,
    shown: &Shown,
    library: Answer<Library>,
    beside: Beside<'_, '_>,
) -> Answer {
    let t = visit.t;
    let title = say!(t, "admin.areas.forms.label");
    let subject = say!(t, "admin.forms.subject");
    let library = match library {
        // The address is about a form that is not there. That is no page with a gap in it.
        Err(failure) if failure.kind == FailureKind::NotFound => return Err(failure.about(subject)),
        library => library,
    };
    let may_write = library.as_ref().is_ok_and(|library| library.may_write);
    let open = library
        .as_ref()
        .ok()
        .and_then(|library| library.open.as_ref());
    let name = open.map(|open| {
        let version = verbatim(open.version.version);
        say!(
            t,
            "admin.forms.nameAndVersion",
            name = open.version.title,
            version = version
        )
    });
    let actions = open.map(|open| actions(t, open, shown, &beside, may_write));
    let commands = html! {
        @if let Some(open) = open {
            @let there = Shown { preview: Some(preview::Surface::Portal), ..open.address() };
            (Command {
                words: say!(t, "admin.forms.command.preview.keywords"),
                ..Command::new(
                    "preview",
                    Icon::Eye,
                    say!(t, "admin.forms.command.preview"),
                    Press::Open(&address(FORMS, &there)),
                )
            })
        }
        @if may_write {
            (Command {
                words: say!(t, "admin.areas.forms.keywords"),
                ..Command::new(
                    "build",
                    Icon::LayoutTemplate,
                    say!(t, "admin.forms.empty.action"),
                    Press::Open(new_form::NEW),
                )
            })
        }
    };
    let body = visit.part(subject, library, |library| {
        let Some(open) = &library.open else {
            return nothing_yet(t, may_write);
        };
        html! {
            (bar(visit, &library.forms, open, shown, may_write))
            @if may_write {
                (notice(t, open))
            } @else {
                (Alert {
                    message: say!(t, "admin.forms.readOnly"),
                    ..Alert::new(AlertTone::Info, say!(t, "common.tone.info"))
                })
            }
            @match shown.preview {
                Some(surface) => (preview::card(t, open, surface)),
                None => (builder::panes(t, open, shown, &beside, may_write)),
            }
        }
    })?;
    Ok(Page {
        tab: say!(t, "admin.forms.page.title").to_owned(),
        description: say!(t, "admin.forms.description").to_owned(),
        breadcrumb: breadcrumb(t, (title, FORMS), name.as_deref()),
        actions,
        commands: Some(commands),
        ..Page::new(
            title,
            html! { (body) @if let Some(over) = beside.over { (over) } },
        )
    })
}

fn nothing_yet(t: Language, may_write: bool) -> Html {
    html! {
        (EmptyState {
            title: say!(t, "admin.forms.empty.title"),
            message: say!(t, "admin.forms.empty.message"),
            icon: Some(Icon::LayoutTemplate),
            action: may_write.then(|| html! {
                (Button {
                    label: say!(t, "admin.forms.empty.action"),
                    press: Press::Open(new_form::NEW),
                    ..Button::default()
                })
            }),
        })
    }
}

/// The fields of the address that a form on the page does not ask for, so that they are not lost.
pub(crate) fn kept(shown: &Shown) -> Html {
    let form = Form::new(shown).named("kept");
    html! {
        (field!(form.form).hidden())
        @if shown.version.is_some() { (field!(form.version).hidden()) }
        @if !shown.field.is_empty() { (field!(form.field).hidden()) }
    }
}

fn actions(
    t: Language,
    open: &Open,
    shown: &Shown,
    beside: &Beside<'_, '_>,
    may_write: bool,
) -> Html {
    let version = verbatim(open.next());
    let ask = address(publish::PUBLISH, &open.address());
    // A version is final once it is published. So what was typed into the field that is open goes into it before.
    let carried = builder::carried(open, shown, beside, may_write);
    html! {
        // Enter in a field presses the first button of its form, wherever that stands on the page. Without this one, which
        // is for that key alone, it would be the one that publishes.
        @if let Some(form) = carried {
            button type="submit" form=(form) class="or-visually-hidden" tabindex="-1" aria-hidden="true" {}
        }
        form method="get" action=(FORMS) data-live class="or-forms__preview" {
            (kept(&Shown { field: shown.field.clone(), ..open.address() }))
            (Switch {
                label: say!(t, "admin.forms.preview"),
                name: "preview",
                value: "portal",
                id: "preview",
                checked: shown.preview.is_some(),
                ..Switch::default()
            })
            (show_button(say!(t, "admin.forms.command.preview")))
        }
        @if may_write {
            // The notice below says why a published version cannot be published again.
            (Button {
                label: &say!(t, "admin.forms.publishVersion", version = version),
                icon: Some(Icon::Upload),
                id: "publish-version",
                press: match carried {
                    Some(_) => Press::SubmitAs { name: "step", value: "publish" },
                    None => Press::Open(&ask),
                },
                form: carried.unwrap_or_default(),
                disabled: !open.is_draft(),
                ..Button::default()
            })
        }
    }
}

/// The button of a form that sends itself wherever the program in the browser runs.
pub(crate) fn show_button(label: &str) -> Html {
    html! {
        (Button {
            label,
            variant: ButtonVariant::Secondary,
            size: Size::Small,
            alone: true,
            ..Button::default()
        })
    }
}

/// Which form is open, which version of it, and what there is to know about that.
fn bar(
    visit: &Visit,
    forms: &[DefinitionAnswer],
    open: &Open,
    shown: &Shown,
    may_write: bool,
) -> Html {
    let t = visit.t;
    let version = &open.version;
    let here = Shown {
        // Here it is always said, or the list would have nothing chosen.
        version: Some(version.id),
        ..open.address()
    };
    let form = Form::new(&here).named("choose");
    let options = forms.iter().map(|form| {
        let purpose = t.text(purpose(form.bind_to));
        let words = say!(
            t,
            "admin.forms.formOption",
            name = form.title,
            purpose = purpose
        );
        (form.key.clone(), words)
    });
    let versions = open
        .versions
        .iter()
        .map(|one| (Some(one.id), state(t, one)));
    html! {
        div class="or-builder__bar" {
            form method="get" action=(FORMS) data-live class="or-builder__choose" {
                (field!(form.form).select(say!(t, "admin.forms.formSelect"), options))
                @if open.versions.len() > 1 {
                    (field!(form.version).select(say!(t, "admin.forms.versionSelect"), versions))
                }
                @if let Some(surface) = shown.preview { (surface.kept()) }
                (show_button(say!(t, "common.show")))
            }
            div class="or-cell-chips" {
                (Badge {
                    label: &state(t, version),
                    tone: if version.status == FormStatus::Published {
                        BadgeTone::Success
                    } else {
                        BadgeTone::Neutral
                    },
                    ..Badge::default()
                })
                @if let Some(responses) = open.responses {
                    @let responses = counted!(
                        t,
                        "admin.forms.responses.one",
                        "admin.forms.responses.other",
                        responses,
                    );
                    " " (Tag { label: &responses, ..Tag::default() })
                }
                @let when = format::recent_moment(t, *version.updated_at, visit.now);
                " " (Tag { label: &say!(t, "admin.forms.updated", when = when), ..Tag::default() })
            }
            @if may_write {
                div class="or-builder__build" {
                    (Button {
                        label: say!(t, "admin.forms.empty.action"),
                        variant: ButtonVariant::Secondary,
                        press: Press::Open(new_form::NEW),
                        ..Button::default()
                    })
                }
            }
        }
    }
}

/// A version and what has become of it.
fn state(t: Language, version: &DefinitionAnswer) -> String {
    let number = verbatim(version.version);
    match version.status {
        FormStatus::Draft => say!(t, "admin.forms.versionDraft", version = number),
        FormStatus::Published => say!(t, "admin.forms.versionPublished", version = number),
        FormStatus::Retired => say!(t, "admin.forms.versionRetired", version = number),
    }
}

/// What happens to a change, for a version that cannot take one itself.
fn notice(t: Language, open: &Open) -> Html {
    let Some((title, newest)) = open.settled(t).zip(open.versions.first()) else {
        return Html::default();
    };
    let next = verbatim(newest.version);
    let text = if open.is_newest() {
        let next = verbatim(open.next());
        say!(t, "admin.forms.immutable.clean", version = next)
    } else if newest.status == FormStatus::Draft {
        say!(t, "admin.forms.immutable.dirty", version = next)
    } else {
        say!(t, "admin.forms.immutable.newer", version = next)
    };
    let there = Shown {
        form: open.version.key.clone(),
        ..Shown::default()
    };
    html! {
        (Card {
            class: "or-notice or-notice--info",
            body: html! {
                p class="or-body" {
                    strong { (title) } " " (text)
                    @if !open.is_newest() {
                        " "
                        // Without the class of the links that stand alone: inside a sentence a link needs its line.
                        a href=(address(FORMS, &there)) {
                            (say!(t, "admin.forms.openVersion", version = next))
                        }
                    }
                }
            },
            ..Card::default()
        })
    }
}
