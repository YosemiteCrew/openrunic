//! Roles, permissions and scopes, and the people of the demo practice.

use std::collections::BTreeSet;

use openrunic_api_core::{
    Actor, Caller, DEMO_PATIENT, DEMO_STAFF, DemoTokens, Json, Method, Permission, Principal,
    Problem, Route,
    permission::{ROLES, ROLES_ARE_NOT_ENFORCED, of_roles},
    scope::{Compartment, Interaction, confine, grant_but_for_a_condition, granted, name_kinds},
    signed_in,
    testing::Demo,
};
use openrunic_database::{
    Filter,
    tables::{
        practice::{Facility, Organisation, User},
        registration::Patient,
    },
    testing,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::tables::told;

use Permission as P;

#[test]
fn every_permission_has_a_name_of_its_own() {
    let names: BTreeSet<_> = P::ALL.iter().map(|permission| permission.name()).collect();
    assert_eq!((names.len(), P::ALL.len()), (41, 41));
    for permission in P::ALL {
        let name = permission.to_string();
        assert_eq!(name, permission.name());
        assert_eq!(serde_json::to_value(permission).unwrap(), name);
        let (what, may) = name.split_once('.').unwrap();
        assert!(!what.is_empty() && !may.is_empty(), "{name}");
    }
}

fn of(role: &str) -> BTreeSet<Permission> {
    of_roles(&[role])
}

#[test]
fn a_role_lets_somebody_do_their_work_and_no_more() {
    assert_eq!(of("admin"), P::ALL.into_iter().collect());
    let writes = |permission: &P| !permission.name().ends_with(".read");
    assert!(!of("read-only").iter().any(writes));
    // Who opened which chart is not a record like any other.
    assert!(!of("read-only").contains(&P::AuditRead));
    assert_eq!(of("auditor"), [P::AuditRead, P::FacilityRead].into());

    for (role, may, may_not) in [
        ("clinician", P::EncounterWrite, P::ClaimRead),
        ("clinician", P::InventoryWrite, P::InventoryAdjust),
        ("biller", P::ClaimWrite, P::EncounterWrite),
        ("biller", P::PaymentWrite, P::PatientBreakGlass),
        ("front-desk", P::CoverageWrite, P::OrderRead),
        ("front-desk", P::PatientBreakGlass, P::ChargeRead),
        ("front-desk", P::InventoryRead, P::InventoryWrite),
        ("stock-keeper", P::InventoryAdjust, P::PatientRead),
        ("patient-portal", P::MessageWrite, P::PatientWrite),
        ("patient-portal", P::AppointmentWrite, P::InventoryRead),
    ] {
        assert!(of(role).contains(&may), "{role} {may}");
        assert!(!of(role).contains(&may_not), "{role} {may_not}");
    }
    let sizes = ROLES.map(|role| of(role).len());
    assert_eq!(sizes, [41, 28, 21, 17, 12, 4, 2, 18]);
}

#[test]
fn several_roles_add_up_and_an_unknown_one_adds_nothing() {
    let both = of_roles(&["biller", "clinician"]);
    assert_eq!(
        both,
        of("biller").union(&of("clinician")).copied().collect()
    );
    assert_eq!(of_roles(&["wizard", "biller", "Admin", ""]), of("biller"));
    assert_eq!(of_roles::<&str>(&[]), BTreeSet::new());
}

/// Whoever adds one that nobody can have finds out here and not from the people who miss it.
#[test]
fn everything_but_running_the_practice_is_within_somebodys_reach() {
    let staff = DEMO_STAFF.map(|person| person.role);
    assert!(staff.iter().all(|role| ROLES.contains(role)));
    let nobody: Vec<_> = P::ALL
        .into_iter()
        .filter(|p| !of_roles(&staff).contains(p))
        .collect();
    assert_eq!(
        nobody,
        [
            P::UserWrite,
            P::RoleWrite,
            P::FacilityWrite,
            P::TerminologyWrite,
            P::FacilityAll
        ]
    );
    // Counting the shelves and reading the trail have one role each beside the administrator.
    for (permission, role) in [
        (P::InventoryAdjust, "stock-keeper"),
        (P::AuditRead, "auditor"),
    ] {
        let roles: Vec<_> = ROLES
            .into_iter()
            .filter(|role| of(role).contains(&permission))
            .collect();
        assert_eq!(roles, ["admin", role]);
    }
}

#[test]
fn a_row_about_a_role_says_that_it_changes_nothing() {
    assert!(ROLES_ARE_NOT_ENFORCED.contains("does not change what any user may do"));
}

const EVERYTHING: [Interaction; 5] = [
    Interaction::Create,
    Interaction::Read,
    Interaction::Update,
    Interaction::Delete,
    Interaction::Search,
];

/// What a scope lets somebody do, as the letters for it.
fn letters(scope: &str, resource: &str) -> String {
    let may = EVERYTHING.iter().zip("cruds".chars());
    may.filter(|(interaction, _)| granted(&[scope], resource, **interaction).is_some())
        .map(|(_, letter)| letter)
        .collect()
}

#[test]
fn a_scope_says_what_may_be_done_with_which_kind_of_resource() {
    for (scope, observation, condition) in [
        ("user/Observation.read", "rs", ""),
        ("user/Observation.write", "cud", ""),
        ("user/Observation.*", "cruds", ""),
        ("user/*.read", "rs", "rs"),
        ("user/*.*", "cruds", "cruds"),
        ("user/Observation.r", "r", ""),
        ("user/Observation.cruds", "cruds", ""),
        ("user/Observation.sr", "rs", ""),
        ("system/Observation.d", "d", ""),
        // FHIR tells capitals apart.
        ("user/observation.read", "", ""),
    ] {
        assert_eq!(letters(scope, "Observation"), observation, "{scope}");
        assert_eq!(letters(scope, "Condition"), condition, "{scope}");
    }
}

/// Nobody here looks at the condition, and all of a kind is more than whoever gave the scope meant.
#[test]
fn a_scope_with_a_condition_grants_nothing() {
    for scope in [
        "patient/Observation.rs?category=laboratory",
        // A slash in the condition is not the one that counts.
        "patient/Observation.rs?category=http://example.org/c|lab",
        "patient/*.read?_tag=x",
        "patient/*.*?a=b",
        "patient/Observation.rs?",
    ] {
        assert_eq!(letters(scope, "Observation"), "", "{scope}");
        // It is about one patient all the same, and whoever holds it stays in that chart.
        assert!(confine(&[scope]), "{scope}");
    }
}

/// Somebody who asks for everything is told what a condition keeps from them, and nothing else.
#[test]
fn it_is_known_when_only_a_condition_is_in_the_way() {
    let laboratory = "user/Observation.rs?category=laboratory";
    for (scopes, is_the_reason) in [
        (&[laboratory][..], true),
        // Reading one is not searching for them.
        (&[laboratory, "user/Observation.r"], true),
        (&[laboratory, "user/*.rs"], false),
        (&["user/Observation.r?category=laboratory"], false),
        (&["user/Condition.rs?category=encounter-diagnosis"], false),
        (&["user/Observation.r"], false),
        (&[], false),
    ] {
        let said = grant_but_for_a_condition(scopes, "Observation", Interaction::Search);
        assert_eq!(said, is_the_reason, "{scopes:?}");
    }
}

#[test]
fn a_scope_that_nobody_can_read_grants_nothing() {
    for scope in [
        "",
        " ",
        "openid",
        "fhirUser",
        "launch/patient",
        "offline_access",
        "group/Observation.read",
        "user/.read",
        "user/Obs-1.read",
        "user/Observation",
        "user/Observation.",
        "user/Observation.x",
        "user/Observation.rr",
        "user/Observation.readwrite",
        "Observation.read",
    ] {
        assert_eq!(letters(scope, "Observation"), "", "{scope:?}");
        assert!(!confine(&[scope]), "{scope:?}");
    }
    assert_eq!(granted::<&str>(&[], "Observation", Interaction::Read), None);
}

#[test]
fn the_narrowest_scope_that_grants_something_is_the_one_that_counts() {
    use Compartment::{Patient, System, User};
    let of = |scopes: &[&str], interaction| granted(scopes, "Observation", interaction);
    let read = Interaction::Read;
    assert_eq!(
        of(&["patient/Observation.rs", "user/*.read"], read),
        Some(Patient)
    );
    assert_eq!(
        of(&["user/*.read", "patient/Observation.rs"], read),
        Some(Patient)
    );
    assert_eq!(of(&["system/*.read", "user/*.read"], read), Some(User));
    assert_eq!(of(&["system/*.read"], read), Some(System));
    // One that grants something else says nothing about this.
    assert_eq!(
        of(&["patient/Observation.rs", "user/*.*"], Interaction::Create),
        Some(User)
    );
    assert_eq!(
        of(&["patient/Condition.rs", "user/*.read"], read),
        Some(User)
    );
    assert_eq!(of(&["patient/Observation.rs"], Interaction::Delete), None);
    // One with a condition grants nothing, and takes nothing away from what another one does.
    assert_eq!(
        of(
            &["patient/Observation.rs?category=laboratory", "user/*.read"],
            read
        ),
        Some(User)
    );
    // A claim can hold them in one text, with any spaces between.
    assert_eq!(
        of(&["openid  user/*.read\t patient/*.r "], read),
        Some(Patient)
    );
    // Whoever holds one about a patient is confined to that chart, for whatever they do.
    assert!(confine(&["openid user/*.*", "patient/Condition.r"]));
    assert!(!confine(&["user/*.*", "system/*.read", "launch/patient"]));
}

/// Our own programs have a token for every kind of record, or one that says nothing about records.
#[test]
fn a_token_can_be_for_single_kinds_of_records() {
    for scopes in [
        &["user/Observation.rs"][..],
        &["openid patient/Observation.rs", "launch/patient"],
        &["system/Patient.read", "user/Condition.write"],
        // A condition is a limit too, whatever kind it is for.
        &["user/*.rs?category=laboratory"],
        &["user/Observation.rs", "user/*.read?_tag=x"],
    ] {
        assert!(name_kinds(scopes), "{scopes:?}");
    }
    for scopes in [
        &[][..],
        &["openid profile email"],
        &["patient/*.read", "launch/patient"],
        &["user/Observation.rs", "user/*.read"],
        &["user/*.read user/Observation.rs"],
        &["user/*.rs?category=laboratory", "user/*.read"],
    ] {
        assert!(!name_kinds(scopes), "{scopes:?}");
    }
}

async fn me(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    let staff = caller.staff().await?;
    let me = caller.principal();
    told(json!({
        "subject": me.subject,
        "practice": me.practice,
        "actor": me.actor.name(),
        "name": me.name,
        "roles": me.roles,
        "facilities": me.facilities.len(),
        "scopes": me.scopes,
        "ownChart": me.own_chart,
        "purposeOfUse": me.purpose_of_use,
        "staff": staff,
    }))
}

#[tokio::test]
async fn everybody_in_the_demo_practice_is_who_the_records_say() {
    let demo = Demo::new(vec![Route::unlisted(Method::GET, "/me", signed_in(me))])
        .await
        .unwrap();
    for known in DEMO_STAFF {
        let person = demo.signed_in_as(known.role);
        let user = demo
            .rows::<User>(&Filter::default().is("id", person.user))
            .await
            .unwrap();
        assert!(user[0].email.ends_with("@demo.invalid"), "{}", known.name);
        let answer: Value = person.get("/me").await.json().unwrap();
        assert_eq!(answer["name"], known.name);
        assert_eq!(answer["roles"], json!([known.role]));
        assert_eq!(
            (&answer["actor"], &answer["staff"]),
            (&json!("user"), &json!(person.user))
        );
        assert_eq!(
            (&answer["practice"], &answer["facilities"]),
            (&json!(demo.practice), &json!(2))
        );
        assert_eq!(answer["ownChart"], Value::Null);
        let writes = answer["scopes"]
            .as_array()
            .unwrap()
            .contains(&json!("user/*.write"));
        assert_eq!(
            writes,
            !["auditor", "read-only"].contains(&known.role),
            "{}",
            known.name
        );
    }
    // Whoever comes with a number that nobody here has may look, and is nobody of the staff.
    let stranger = Principal {
        subject: Uuid::now_v7().to_string(),
        ..demo.principal("clinician")
    };
    let answer: Value = demo.signed_in(stranger).get("/me").await.json().unwrap();
    assert_eq!(
        (&answer["actor"], &answer["staff"]),
        (&json!("user"), &Value::Null)
    );

    let testina = demo.signed_in_as(DEMO_PATIENT.role);
    let patient = demo
        .rows::<Patient>(&Filter::default().is("id", testina.user))
        .await
        .unwrap();
    assert_eq!(patient[0].given_name, "Testina");
    let answer: Value = testina.get("/me").await.json().unwrap();
    let expected = json!({
        "subject": testina.user,
        "practice": demo.practice,
        "actor": "patient",
        "name": "Testina Patientsson",
        "roles": ["patient-portal"],
        "facilities": 2,
        "scopes": ["patient/*.read", "launch/patient"],
        "ownChart": testina.user,
        "purposeOfUse": "TREAT",
        "staff": null,
    });
    assert_eq!(answer, expected);
    let purposes = DEMO_STAFF.map(|known| demo.principal(known.role).purpose_of_use);
    assert_eq!(
        purposes,
        [
            "TREAT", "HOPERAT", "HPAYMT", "HCOMPL", "HOPERAT", "HQUALIMP"
        ]
    );
}

#[tokio::test]
async fn a_demo_token_is_for_somebody_who_is_there() {
    let database = testing::database().await.unwrap();
    let practice = Uuid::now_v7();
    let tokens = DemoTokens::new(database.clone(), practice, true);
    // The API can start before the demo practice is there.
    let clinician = DEMO_STAFF[0];
    assert_eq!(tokens.who(clinician.token).await.unwrap(), None);
    let open = database.practice(practice).await.unwrap();
    open.insert::<Organisation>(&json!({ "slug": practice, "name": "Late" }))
        .await
        .unwrap();
    let site = json!({ "name": "Late", "code": "LATE" });
    let site = open.insert::<Facility>(&site).await.unwrap().id;
    let user = json!({
        "email": "a.okafor@demo.invalid", "givenName": "Adaeze", "familyName": "Okafor",
    });
    let user = open.insert::<User>(&user).await.unwrap().id;
    assert_eq!(tokens.who(clinician.token).await.unwrap(), None);
    open.commit().await.unwrap();

    let known = tokens.who(clinician.token).await.unwrap().unwrap();
    assert_eq!(
        (known.subject, known.practice),
        (user.to_string(), practice)
    );
    assert_eq!((known.actor, known.facilities), (Actor::User, vec![site]));
    // Without a credential there is no comma after the name either.
    assert_eq!(known.name.as_deref(), Some("Adaeze Okafor"));
    let others = [
        DEMO_STAFF[1].token,
        DEMO_PATIENT.token,
        "dev-clinician",
        "",
        "nobody",
    ];
    for (place, token) in others.into_iter().enumerate() {
        assert_eq!(tokens.who(token).await.unwrap(), None, "{place}");
    }
}

#[tokio::test]
async fn the_patient_can_only_sign_in_where_somebody_works_on_the_software() {
    let database = testing::database().await.unwrap();
    let practice = testing::demo(&database).await.unwrap();
    for portal in [true, false] {
        let tokens = DemoTokens::new(database.clone(), practice, portal);
        let testina = tokens.who(DEMO_PATIENT.token).await.unwrap();
        assert_eq!(testina.is_some(), portal);
        assert!(tokens.who(DEMO_STAFF[0].token).await.unwrap().is_some());
    }
}
