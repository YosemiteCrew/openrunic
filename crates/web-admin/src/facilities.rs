//! The places where the practice sees patients: a card for each, and over them a form for one of them or for a new one.

use maud::{Html, html};
use openrunic_api_core::{Flag, Permission};
use openrunic_api_platform::facilities::{
    AddressDetails, FacilityAnswer, FacilityChange, FacilityDetails, FacilityQuery, FacilitySort,
    NewFacility, Seen as Unchanged,
};
use openrunic_api_platform::path;
use openrunic_api_platform::session::MeAnswer;
use openrunic_app_core::{
    Answer, Asked, Change, Command, Failure, FailureKind, Form, Id, Message, Mistakes, Page,
    PostForm, Reply, Visit, address, field, name,
    seen::{self, Seen},
};
use openrunic_i18n::{Language, say};
use openrunic_ui::{
    Alert, AlertTone, Badge, BadgeTone, Button, ButtonVariant, Card, CardTone, Control, Drawer,
    DrawerWidth, EmptyState, HeadingLevel, Icon, Input, Press, Select, Size, Tag,
};
use openrunic_web_reports::shared::breadcrumb;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::directory;

/// The address of the list.
pub(crate) const FACILITIES: &str = "/admin/facilities";

/// The address of the form for a new one.
pub(crate) const NEW: &str = "/admin/facilities/new";

/// The id of the form, and the beginning of the ids in it.
const FORM: &str = "facility";

/// The id of the list of time zones that the practice uses already.
const ZONES: &str = "zones";

/// Which facilities are shown.
#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    /// Those as well where nobody works any more.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    inactive: bool,
}

/// What is typed about a facility.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Draft {
    name: String,
    /// Only of a new one: it is printed, and never changes.
    code: String,
    phone: String,
    pos_code: String,
    npi: String,
    address_line1: String,
    address_line2: String,
    city: String,
    state: String,
    postal_code: String,
    timezone: String,
    /// The facility as it was when somebody began to type.
    seen: Seen,
}

impl Draft {
    /// What is on record.
    fn of(facility: &FacilityAnswer) -> Self {
        let known = |value: &Option<String>| value.clone().unwrap_or_default();
        let address = &facility.address;
        Self {
            name: facility.name.clone(),
            code: facility.code.clone(),
            phone: known(&facility.phone),
            pos_code: known(&facility.pos_code),
            npi: known(&facility.npi),
            address_line1: known(&address.line1),
            address_line2: known(&address.line2),
            city: known(&address.city),
            state: known(&address.state),
            postal_code: known(&address.postal_code),
            timezone: facility.timezone.clone(),
            seen: Seen::default(),
        }
    }

    /// Everything but the name and the code, as the API takes it: what is empty is not said.
    fn details(&self) -> FacilityDetails {
        let typed = |value: &str| Some(value.trim().to_owned()).filter(|value| !value.is_empty());
        FacilityDetails {
            npi: typed(&self.npi),
            pos_code: typed(&self.pos_code),
            timezone: typed(&self.timezone),
            address: AddressDetails {
                address_line1: typed(&self.address_line1),
                address_line2: typed(&self.address_line2),
                city: typed(&self.city),
                state: typed(&self.state),
                postal_code: typed(&self.postal_code),
                country: None,
            },
            phone: typed(&self.phone),
            ..FacilityDetails::default()
        }
    }

    /// The fields that are empty and were not, compared with `before`.
    ///
    /// The API leaves alone what is not said, so an emptied field would come back as it was, under a message that it was
    /// saved.
    fn emptied(&self, t: Language, before: &Self) -> Mistakes {
        let mut mistakes = Mistakes::default();
        for (name, now, before) in [
            (name!(self.name), &self.name, &before.name),
            (name!(self.phone), &self.phone, &before.phone),
            (name!(self.pos_code), &self.pos_code, &before.pos_code),
            (name!(self.npi), &self.npi, &before.npi),
            (
                name!(self.address_line1),
                &self.address_line1,
                &before.address_line1,
            ),
            (
                name!(self.address_line2),
                &self.address_line2,
                &before.address_line2,
            ),
            (name!(self.city), &self.city, &before.city),
            (name!(self.state), &self.state, &before.state),
            (
                name!(self.postal_code),
                &self.postal_code,
                &before.postal_code,
            ),
            (name!(self.timezone), &self.timezone, &before.timezone),
        ] {
            if now.trim().is_empty() && !before.is_empty() {
                mistakes.at(name, say!(t, "admin.facilities.notEmptied"));
            }
        }
        mistakes
    }

    /// Whether all of it is on record already.
    fn is_saved(&self, facility: &FacilityAnswer) -> bool {
        self.name.trim() == facility.name && self.details() == Self::of(facility).details()
    }

    /// What a new one cannot be without.
    fn missing(&self, t: Language) -> Mistakes {
        let mut mistakes = Mistakes::default();
        let name = say!(t, "admin.facilities.field.name");
        let code = say!(t, "admin.facilities.field.code");
        for (at, field, value) in [
            (name!(self.name), name, &self.name),
            (name!(self.code), code, &self.code),
        ] {
            if value.trim().is_empty() {
                mistakes.at(at, say!(t, "admin.missing", field = field));
            }
        }
        mistakes
    }
}

pub(crate) async fn show(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    let places = Places::of(&visit, shown).await;
    page(&visit, shown, places, None)
}

pub(crate) async fn blank(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    let places = Places::of(&visit, shown).await?;
    let nothing = Draft {
        timezone: places
            .main()
            .map(|main| main.timezone.clone())
            .unwrap_or_default(),
        ..Draft::default()
    };
    let form = Form::new(&nothing).named(FORM);
    adding(&visit, shown, Ok(places), &form)
}

pub(crate) async fn add(Asked(shown): Asked<Shown>, change: Change<Draft>) -> Answer<Reply> {
    let t = change.t;
    let mut mistakes = change.values.missing(t);
    if mistakes.is_empty() {
        let new = NewFacility {
            name: change.values.name.trim().to_owned(),
            code: change.values.code.trim().to_owned(),
            details: change.values.details(),
        };
        mistakes = match change.post::<FacilityAnswer>(path::FACILITIES, &new).await {
            Ok(added) => {
                let title = say!(t, "admin.facilities.added.title", name = added.name);
                let text = say!(t, "admin.facilities.saved.message");
                return change.done(address(FACILITIES, &shown), Message::done(title, text));
            }
            Err(mistakes) => mistakes,
        };
    }
    let places = Places::of(&change, shown).await;
    let form = change.form(&mistakes).named(FORM);
    change.again(&mistakes, adding(&change, shown, places, &form)?)
}

pub(crate) async fn edit(visit: Visit, Id(id): Id, Asked(shown): Asked<Shown>) -> Answer {
    let facility = one(&visit, id).await?;
    let draft = Draft::of(&facility);
    let form = Form::new(&draft).named(FORM);
    let places = Places::of(&visit, shown).await?;
    editing(&visit, shown, Ok(places), Open::new(&facility), &form)
}

pub(crate) async fn save(
    Id(id): Id,
    Asked(shown): Asked<Shown>,
    change: Change<Draft>,
) -> Answer<Reply> {
    let before = match one(&change, id).await {
        // Nobody knows what is saved there. What was typed stays all the same.
        Err(failure) if !failure.kind.is_a_no() => {
            let open = Open {
                id,
                facility: None,
                newer: None,
            };
            return again(&change, shown, open, &failure.into()).await;
        }
        before => before?,
    };
    // Somebody has pressed twice, or once more because the first answer got lost.
    if change.values.is_saved(&before) {
        return saved(change, shown, &before);
    }
    if !change.values.seen.is_of(before.updated_at) {
        return overtaken(change, shown, &before).await;
    }
    let mut mistakes = change.values.emptied(change.t, &Draft::of(&before));
    if mistakes.is_empty() {
        let seen = Unchanged {
            unchanged_since: Some(before.updated_at),
        };
        let new = FacilityChange {
            name: Some(change.values.name.trim().to_owned()),
            details: change.values.details(),
        };
        let there = address(&path::facility(id), &seen);
        mistakes = match change.patch::<FacilityAnswer>(&there, &new).await {
            Ok(now) => return saved(change, shown, &now),
            Err(mistakes) => mistakes,
        };
    }
    again(&change, shown, Open::new(&before), &mistakes).await
}

fn saved(change: Change<Draft>, shown: Shown, facility: &FacilityAnswer) -> Answer<Reply> {
    let t = change.t;
    let title = say!(t, "admin.facilities.saved.title", name = facility.name);
    let text = say!(t, "admin.facilities.saved.message");
    change.done(address(FACILITIES, &shown), Message::done(title, text))
}

async fn again(
    change: &Change<Draft>,
    shown: Shown,
    open: Open<'_>,
    mistakes: &Mistakes,
) -> Answer<Reply> {
    let places = Places::of(change, shown).await;
    let form = change.form(mistakes).named(FORM);
    change.again(mistakes, editing(change, shown, places, open, &form)?)
}

/// Somebody else was faster. Nothing is written over: what was typed stays, beside what they have saved, and every other
/// field says that. Whoever saves again now has seen it, and theirs counts.
async fn overtaken(mut change: Change<Draft>, shown: Shown, now: &FacilityAnswer) -> Answer<Reply> {
    let theirs = Draft::of(now);
    if let Some(typed) = seen::laid_over(&change.values, &theirs) {
        change.values = typed;
    }
    let open = Open {
        newer: Some(theirs),
        ..Open::new(now)
    };
    again(&change, shown, open, &Mistakes::default()).await
}

/// The facility that is open.
struct Open<'a> {
    id: Uuid,
    /// What is on record about it, unless that did not come.
    facility: Option<&'a FacilityAnswer>,
    /// The same, when somebody else has saved it in the meantime.
    newer: Option<Draft>,
}

impl<'a> Open<'a> {
    fn new(facility: &'a FacilityAnswer) -> Self {
        Self {
            id: facility.id,
            facility: Some(facility),
            newer: None,
        }
    }
}

async fn one(visit: &Visit, id: Uuid) -> Answer<FacilityAnswer> {
    let facility = visit.get(&path::facility(id)).await;
    facility.map_err(|failure| failure.about(say!(visit.t, "admin.facilities.one")))
}

/// The facilities that are shown, and who looks at them.
struct Places {
    me: MeAnswer,
    all: Vec<FacilityAnswer>,
}

impl Places {
    async fn of(visit: &Visit, shown: Shown) -> Answer<Self> {
        let query = FacilityQuery {
            active: (!shown.inactive).then_some(Flag::True),
            sort: FacilitySort::Name,
            ..FacilityQuery::default()
        };
        let (me, all) = tokio::join!(visit.get(path::ME), visit.all(path::FACILITIES, &query));
        Ok(Self { me: me?, all: all? })
    }

    fn may_change(&self) -> bool {
        self.me.permissions.contains(&Permission::FacilityWrite)
    }

    fn main(&self) -> Option<&FacilityAnswer> {
        directory::main_place(&self.me, &self.all)
    }

    /// Every time zone that is in use, once.
    fn zones(&self) -> Vec<&str> {
        let mut zones: Vec<_> = self.all.iter().map(|one| one.timezone.as_str()).collect();
        zones.sort_unstable();
        zones.dedup();
        zones
    }
}

fn page(visit: &Visit, shown: Shown, places: Answer<Places>, over: Option<Html>) -> Answer {
    let t = visit.t;
    let known = places.as_ref().ok();
    let may_change = known.is_some_and(Places::may_change);
    let main = known.and_then(Places::main).map(|main| main.id);
    let form = Form::new(&shown).named("shown");
    let inactive = field!(form.inactive);
    let subject = say!(t, "admin.facilities.subject");
    let cards = visit.part(subject, places, |places| {
        if places.all.is_empty() {
            html! {
                (EmptyState {
                    title: say!(t, "admin.facilities.empty.title"),
                    message: say!(t, "admin.facilities.empty.message"),
                    icon: Some(Icon::Building2),
                    action: may_change.then(|| new(t, shown)),
                })
            }
        } else {
            html! {
                ul class="or-cardgrid" {
                    @for facility in &places.all { li { (card(t, shown, may_change, facility)) } }
                }
            }
        }
    })?;
    let label = say!(t, "admin.areas.facilities.label");
    Ok(Page {
        breadcrumb: breadcrumb(t, (label, FACILITIES), None),
        description: say!(t, "admin.facilities.description").to_owned(),
        actions: Some(html! {
            form method="get" action=(FACILITIES) data-live {
                (inactive.switch(say!(t, "admin.facilities.showInactive")))
                (Button {
                    label: say!(t, "admin.action.apply"),
                    variant: ButtonVariant::Secondary,
                    size: Size::Small,
                    alone: true,
                    ..Button::default()
                })
            }
            @if may_change { (new(t, shown)) }
        }),
        commands: Some(commands(t, shown, main)),
        ..Page::new(
            label,
            html! {
                (cards)
                @if let Some(over) = over { (over) }
            },
        )
    })
}

fn new(t: Language, shown: Shown) -> Html {
    html! {
        (Button {
            label: say!(t, "admin.facilities.add"),
            icon: Some(Icon::Plus),
            press: Press::Open(&address(NEW, &shown)),
            ..Button::default()
        })
    }
}

fn commands(t: Language, shown: Shown, main: Option<Uuid>) -> Html {
    let with_inactive = address(FACILITIES, &Shown { inactive: true });
    html! {
        @if let Some(main) = main {
            (Command {
                words: say!(t, "admin.facilities.command.open.keywords"),
                ..Command::new(
                    "open-main",
                    Icon::Building2,
                    say!(t, "admin.facilities.command.open"),
                    Press::Open(&facility_address(main, shown)),
                )
            })
        }
        (Command {
            words: say!(t, "admin.facilities.command.inactive.keywords"),
            ..Command::new(
                "inactive",
                Icon::Eye,
                say!(t, "admin.facilities.command.inactive"),
                Press::Open(&with_inactive),
            )
        })
    }
}

fn facility_address(id: Uuid, shown: Shown) -> String {
    address(&format!("{FACILITIES}/{id}"), &shown)
}

fn status(t: Language, facility: &FacilityAnswer) -> Html {
    let (label, tone) = if facility.active {
        (
            say!(t, "admin.facilities.status.active"),
            BadgeTone::Success,
        )
    } else {
        (
            say!(t, "admin.facilities.status.inactive"),
            BadgeTone::Neutral,
        )
    };
    html! { (Badge { label, tone, ..Badge::default() }) }
}

fn card(t: Language, shown: Shown, may_change: bool, facility: &FacilityAnswer) -> Html {
    let label = if may_change {
        say!(t, "admin.facilities.edit", name = facility.name)
    } else {
        say!(t, "admin.facilities.look", name = facility.name)
    };
    html! {
        (Card {
            label: &facility.name,
            class: "or-facility",
            body: html! {
                div class="or-facility__head" {
                    h2 class="or-h3" { (facility.name) }
                    (status(t, facility))
                }
                p class="or-small" { (whereabouts(t, facility)) }
                div class="or-cell-chips" {
                    @if let Some(code) = &facility.pos_code {
                        (Tag { label: &say!(t, "admin.facilities.pos", code = code), mono: true, ..Tag::default() })
                        @if let Some(place) = place(t, code) { (Tag { label: place, ..Tag::default() }) }
                    }
                }
                (Button {
                    label: &label,
                    variant: ButtonVariant::Secondary,
                    size: Size::Small,
                    press: Press::Open(&facility_address(facility.id, shown)),
                    ..Button::default()
                })
            },
            ..Card::default()
        })
    }
}

/// "18 Cedar Row, Cedar Falls, IA 50613", as far as it is known.
fn whereabouts(t: Language, facility: &FacilityAnswer) -> String {
    let address = &facility.address;
    let region = [&address.state, &address.postal_code];
    let region: Vec<_> = region.into_iter().flatten().map(String::as_str).collect();
    let region = Some(region.join(" ")).filter(|region| !region.is_empty());
    let parts = [&address.line1, &address.line2, &address.city, &region];
    let parts: Vec<_> = parts.into_iter().flatten().map(String::as_str).collect();
    if parts.is_empty() {
        return say!(t, "common.notRecorded").to_owned();
    }
    parts.join(", ")
}

/// The codes for a place of service that a practice chooses between.
const PLACES: [&str; 3] = ["11", "02", "19"];

/// What a code for a place of service means. There are many more, and one that has no name here stands as it is.
fn place(t: Language, code: &str) -> Option<&'static str> {
    match code {
        "11" => Some(say!(t, "admin.facilities.place.office")),
        "02" => Some(say!(t, "admin.facilities.place.telehealth")),
        "19" => Some(say!(t, "admin.facilities.place.offCampusOutpatient")),
        _ => None,
    }
}

/// The form for a new one, over the list.
fn adding(visit: &Visit, shown: Shown, places: Answer<Places>, form: &Form<'_, Draft>) -> Answer {
    let t = visit.t;
    let known = places.as_ref().ok();
    if known.is_some_and(|places| !places.may_change()) {
        let subject = say!(t, "admin.facilities.new.subject");
        return Err(Failure::new(FailureKind::Forbidden).about(subject));
    }
    let list = address(FACILITIES, &shown);
    let drawer = Drawer {
        title: say!(t, "admin.facilities.add"),
        description: Some(html! { (say!(t, "admin.facilities.new.description")) }),
        body: html! {
            div class="or-stack" {
                (form.summary(t))
                (fields(t, form, known, None))
            }
        },
        ..frame(t, &list, true)
    };
    let address = address(NEW, &shown);
    let over = html! {
        (PostForm {
            kept: true,
            ..PostForm::new(t, form, &address, html! { (drawer) })
        })
    };
    page(visit, shown, places, Some(over))
}

/// The form for one that is there, over the list. When somebody else was faster, each field that differs from what is
/// saved now says what that is.
fn editing(
    visit: &Visit,
    shown: Shown,
    places: Answer<Places>,
    open: Open<'_>,
    form: &Form<'_, Draft>,
) -> Answer {
    let t = visit.t;
    let known = places.as_ref().ok();
    // Whoever has sent the form was offered it.
    let may_change = known.is_none_or(Places::may_change);
    let list = address(FACILITIES, &shown);
    // When it did not come, the form is still the one that was opened.
    let there = open.facility.map_or_else(
        || form.values.seen.clone(),
        |there| Seen::of(there.updated_at, &Draft::of(there)),
    );
    let drawer = Drawer {
        title: open
            .facility
            .map_or(&form.values.name, |facility| &facility.name),
        description: Some(html! { (say!(t, "admin.facilities.drawer.description")) }),
        meta: open.facility.map(|facility| status(t, facility)),
        body: html! {
            div class="or-stack" {
                (form.summary(t))
                @if open.newer.is_some() {
                    (Alert {
                        title: say!(t, "admin.changed.title"),
                        message: say!(t, "admin.changed.message"),
                        ..Alert::new(AlertTone::Caution, say!(t, "admin.notBuilt.label"))
                    })
                }
                @if !may_change { p class="or-body" { (say!(t, "admin.facilities.readOnly")) } }
                (there.hidden())
                (fields(t, form, known, Some(&open)))
            }
        },
        ..frame(t, &list, may_change)
    };
    let address = facility_address(open.id, shown);
    let over = if may_change {
        html! {
            (PostForm {
                kept: true,
                ..PostForm::new(t, form, &address, html! { (drawer) })
            })
        }
    } else {
        html! { (drawer) }
    };
    page(visit, shown, places, Some(over))
}

/// What both forms have around them.
fn frame<'a>(t: Language, list: &'a str, may_change: bool) -> Drawer<'a> {
    Drawer {
        width: DrawerWidth::Record,
        close: Some(Control {
            label: say!(t, "common.close"),
            press: Press::Open(list),
        }),
        footer: Some(html! {
            (Button {
                label: if may_change { say!(t, "admin.action.cancel") } else { say!(t, "admin.action.close") },
                variant: ButtonVariant::Ghost,
                press: Press::Open(list),
                closes: true,
                ..Button::default()
            })
            @if may_change {
                (Button {
                    label: say!(t, "admin.facilities.save"),
                    busy: say!(t, "admin.facilities.saving"),
                    ..Button::default()
                })
            }
        }),
        ..Drawer::default()
    }
}

/// The fields, for one that is `open` and for a new one.
fn fields(
    t: Language,
    form: &Form<'_, Draft>,
    places: Option<&Places>,
    open: Option<&Open<'_>>,
) -> Html {
    let read_only = places.is_some_and(|places| !places.may_change());
    let newer = open.and_then(|open| open.newer.as_ref());
    let other = |saved: fn(&Draft) -> &String| {
        let now = newer.map(saved)?;
        let is_same = now == saved(form.values);
        let now = if now.is_empty() {
            say!(t, "common.notRecorded")
        } else {
            now
        };
        (!is_same).then(|| say!(t, "admin.changed.other", value = now))
    };
    let text = |input: Input<'_>, saved: fn(&Draft) -> &String| {
        let other = other(saved);
        let hint = other.as_deref().unwrap_or(input.hint);
        html! { (Input { read_only, hint, autocomplete: "off", ..input }) }
    };
    let name = field!(form.name);
    let code = field!(form.code);
    let phone = field!(form.phone);
    let npi = field!(form.npi);
    let line1 = field!(form.address_line1);
    let line2 = field!(form.address_line2);
    let city = field!(form.city);
    let state = field!(form.state);
    let postal_code = field!(form.postal_code);
    let timezone = field!(form.timezone);
    html! {
        (Card {
            tone: CardTone::Bone,
            level: HeadingLevel::H3,
            title: say!(t, "admin.facilities.identity.title"),
            body: html! {
                div class="or-formgrid" {
                    (text(Input { required: true, ..name.input(say!(t, "admin.facilities.field.name")) }, |all| &all.name))
                    @if open.is_none() {
                        (Input {
                            required: true,
                            mono: true,
                            autocomplete: "off",
                            hint: say!(t, "admin.facilities.field.codeHint"),
                            ..code.input(say!(t, "admin.facilities.field.code"))
                        })
                    }
                    (text(phone.input(say!(t, "admin.facilities.field.phone")), |all| &all.phone))
                    (place_of_service(t, form, read_only, other(|all| &all.pos_code)))
                    (text(Input { mono: true, ..npi.input(say!(t, "admin.facilities.field.npi")) }, |all| &all.npi))
                    (text(line1.input(say!(t, "admin.facilities.field.street")), |all| &all.address_line1))
                    (text(line2.input(say!(t, "admin.facilities.field.addressLine2")), |all| &all.address_line2))
                    (text(city.input(say!(t, "admin.facilities.field.city")), |all| &all.city))
                    (text(state.input(say!(t, "admin.facilities.field.state")), |all| &all.state))
                    (text(postal_code.input(say!(t, "admin.facilities.field.postalCode")), |all| &all.postal_code))
                    (text(
                        Input {
                            list: ZONES,
                            hint: say!(t, "admin.facilities.field.timezoneHint"),
                            ..timezone.input(say!(t, "admin.facilities.field.timezone"))
                        },
                        |all| &all.timezone,
                    ))
                }
                datalist id=(ZONES) {
                    @for zone in places.iter().flat_map(|places| places.zones()) { option value=(zone) {} }
                }
            },
            ..Card::default()
        })
    }
}

/// A code with its meaning beside it. One that is on record and not among those to choose from stays one of them, or the
/// form would change it in passing.
fn place_of_service(
    t: Language,
    form: &Form<'_, Draft>,
    read_only: bool,
    other: Option<String>,
) -> Html {
    let code = field!(form.pos_code);
    let on_record = form.values.pos_code.as_str();
    let is_other = !PLACES.contains(&on_record);
    let words = |code: &str| match place(t, code) {
        Some(place) => format!("{code} - {place}"),
        None if code.is_empty() => say!(t, "common.notRecorded").to_owned(),
        None => code.to_owned(),
    };
    let codes = is_other.then_some(on_record).into_iter().chain(PLACES);
    html! {
        (Select {
            disabled: read_only,
            hint: other.as_deref().unwrap_or_default(),
            ..code.select(
                say!(t, "admin.facilities.field.placeOfService"),
                codes.map(|code| (code.to_owned(), words(code))),
            )
        })
    }
}
