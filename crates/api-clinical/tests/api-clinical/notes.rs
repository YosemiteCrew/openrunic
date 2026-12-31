//! What can become of a note, what is frozen once it is signed, who cosigns it, and what is added to it.

use std::time::Duration;

use openrunic_api_clinical::{
    notes::{AddendumAnswer, NoteAnswer},
    path,
};
use openrunic_api_core::{
    Kind, Page, Principal,
    testing::{Answered, Demo},
};
use openrunic_database::{
    Filter,
    tables::{
        clinical::{
            ClinicalNote, NoteAddendum,
            NoteState::{self, AiDraftReview, Amended, Draft, EnteredInError, Signed, Unsigned},
        },
        records::AuditEvent,
    },
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    Chart, actions, days_ago, demo, entries_of, exampla, noted, nurseman, other_clinician, testberg,
};

const EVERY_STATE: [NoteState; 6] = [
    Draft,
    AiDraftReview,
    Unsigned,
    Signed,
    Amended,
    EnteredInError,
];

/// Where notes are written: the chart of Exampla, with a visit that Boris Testberg saw to.
struct Desk {
    demo: Demo,
    chart: Chart,
}

impl Desk {
    async fn new() -> Self {
        let demo = demo().await;
        let nurse = nurseman(&demo).await;
        let chart = Chart::of(&demo, exampla(&demo).await, nurse).await;
        Self { demo, chart }
    }

    /// A note of Boris Testberg's in this state. One that is or was signed has his signature.
    async fn note(&self, state: NoteState) -> Uuid {
        self.note_with(state, matches!(state, Signed | Amended), json!({}))
            .await
    }

    async fn note_with(&self, state: NoteState, signed: bool, more: Value) -> Uuid {
        let provider = self.chart.provider;
        let at = signed.then(|| days_ago(1));
        let mut note = json!({
            "patientId": self.chart.patient,
            "encounterId": self.chart.visit,
            "authorId": provider,
            "title": "Progress note",
            "blocks": [{ "type": "paragraph", "text": "Feels well." }],
            "state": state,
            "signedAt": at,
            "signedById": at.map(|_| provider),
            "lockedAt": at,
        });
        note.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        self.demo.insert::<ClinicalNote>(&note).await.unwrap().id
    }

    /// The note as it is kept.
    async fn kept(&self, note: Uuid) -> NoteAnswer {
        let this = Filter::default().is("id", note);
        self.demo
            .rows::<ClinicalNote>(&this)
            .await
            .unwrap()
            .remove(0)
            .into()
    }

    /// What becomes of a request that begins while a colleague is changing the note, and is waiting for it
    /// when the change is kept a second later. Where a request takes longer than that it only comes after
    /// the change, and has the same answer.
    async fn while_it_changes(
        &self,
        note: Uuid,
        change: Value,
        request: impl Future<Output = Answered>,
    ) -> (Answered, Vec<AuditEvent>) {
        let colleague = self.demo.open().await.unwrap();
        let this = Filter::default().is("id", note);
        colleague
            .update::<ClinicalNote>(&this, &change)
            .await
            .unwrap();
        let keep = async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            colleague.commit().await.unwrap();
        };
        let both = async { tokio::join!(request, keep) };
        let ((answer, ()), entries) = entries_of(&self.demo, both).await;
        (answer, entries)
    }

    /// What was added to the note, as it is kept.
    async fn added(&self, note: Uuid) -> Vec<AddendumAnswer> {
        let its = Filter::default().is("noteId", note);
        let rows = self.demo.rows::<NoteAddendum>(&its).await.unwrap();
        rows.into_iter().map(AddendumAnswer::from).collect()
    }
}

fn recent(at: Instant) -> bool {
    (*Instant::now() - *at).as_secs() < 60
}

#[tokio::test]
async fn a_change_moves_a_note_only_where_it_can_go_from_where_it_is() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    for from in EVERY_STATE {
        // Nobody gets to a signature or to an amendment by saying that it is there.
        let next: &[_] = match from {
            Draft => &[AiDraftReview, Unsigned, EnteredInError],
            AiDraftReview => &[Draft, Unsigned, EnteredInError],
            Unsigned => &[Draft, AiDraftReview, EnteredInError],
            Signed | Amended => &[EnteredInError],
            EnteredInError => &[],
        };
        for to in EVERY_STATE {
            let note = desk.note(from).await;
            let before = desk.kept(note).await;
            let answer = clinician
                .patch(&path::note(note), &json!({ "state": to }))
                .await;
            let after = desk.kept(note).await;
            // To say where it is already moves nothing, and is no mistake either.
            if from == to || next.contains(&to) {
                assert_eq!(answer.status, 200, "{from:?} to {to:?}: {answer}");
                assert_eq!(answer.json::<NoteAnswer>().unwrap(), after);
                // Neither the text nor the signature goes with it.
                let updated_at = after.updated_at;
                assert_eq!(
                    after,
                    NoteAnswer {
                        state: to,
                        updated_at,
                        ..before
                    }
                );
            } else {
                assert_eq!(answer.status, 409, "{from:?} to {to:?}: {answer}");
                assert_eq!(answer.problem().unwrap().kind, Kind::InvalidTransition);
                assert_eq!(after, before);
            }
        }
    }
}

#[tokio::test]
async fn a_note_that_cannot_go_somewhere_says_where_it_can_go() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    let note = desk.note(Signed).await;
    let answer = clinician
        .patch(&path::note(note), &json!({ "state": "DRAFT" }))
        .await;
    let problem = answer.problem().unwrap();
    assert_eq!(
        problem.detail,
        "A clinical note in SIGNED cannot move to DRAFT. It can move to: ENTERED_IN_ERROR."
    );
    let said = (
        problem.errors[0].path.as_str(),
        problem.errors[0].message.as_str(),
    );
    assert_eq!(said, ("status", "expected one of ENTERED_IN_ERROR"));
}

#[tokio::test]
async fn a_note_is_signed_by_whoever_signs_it_and_locked_at_that_moment() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    for state in [Draft, AiDraftReview, Unsigned] {
        // Boris Testberg wrote it, and Adaeze Okafor signs.
        let note = desk.note(state).await;
        let before = desk.kept(note).await;
        let (answer, entries) = entries_of(
            &desk.demo,
            clinician.post(&path::sign_note(note), &json!({})),
        )
        .await;
        assert_eq!(answer.status, 200, "{state:?}: {answer}");
        let signed: NoteAnswer = answer.json().unwrap();
        let at = signed.signed_at.unwrap();
        assert!(recent(at), "{at}");
        let expected = NoteAnswer {
            state: Signed,
            signed_at: Some(at),
            signed_by_id: Some(clinician.user),
            locked_at: Some(at),
            updated_at: signed.updated_at,
            ..before
        };
        assert_eq!(signed, expected);
        assert_eq!(desk.kept(note).await, signed);

        assert_eq!(
            actions(&entries),
            ["chart.access", "note.updated", "phi.read"]
        );
        let said = json!({
            "fields": ["state", "signedAt", "signedById", "lockedAt"],
            "stateFrom": state,
            "stateTo": "SIGNED",
        });
        assert_eq!(Value::from(noted(&entries, "note.updated")), said);
    }
}

/// A signature nobody can be asked about is worse than none.
#[tokio::test]
async fn nobody_signs_a_note_whom_the_practice_does_not_know() {
    let desk = Desk::new().await;
    let note = desk.note(Draft).await;
    let before = desk.kept(note).await;
    let stranger = Principal {
        subject: Uuid::now_v7().to_string(),
        ..desk.demo.principal("clinician")
    };
    let answer = desk
        .demo
        .signed_in(stranger)
        .post(&path::sign_note(note), &json!({}))
        .await;
    assert_eq!(answer.status, 403, "{answer}");
    assert_eq!(desk.kept(note).await, before);
}

#[tokio::test]
async fn a_note_is_not_signed_twice_or_after_it_was_entered_in_error() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    for (state, name) in [
        (Signed, "SIGNED"),
        (Amended, "AMENDED"),
        (EnteredInError, "ENTERED_IN_ERROR"),
    ] {
        let note = desk.note(state).await;
        let before = desk.kept(note).await;
        let answer = clinician.post(&path::sign_note(note), &json!({})).await;
        assert_eq!(answer.status, 409, "{name}: {answer}");
        let expected =
            format!("A clinical note in {name} cannot move to SIGNED. It can move to: nothing.");
        assert_eq!(answer.problem().unwrap().detail, expected);
        assert_eq!(desk.kept(note).await, before);
    }
}

#[tokio::test]
async fn of_two_signatures_at_the_same_moment_one_is_the_first() {
    let desk = Desk::new().await;
    let first = desk.demo.signed_in_as("clinician");
    let second = desk.demo.signed_in(other_clinician(&desk.demo).await);
    for _ in 0..5 {
        let note = desk.note(Unsigned).await;
        let (path, nothing) = (path::sign_note(note), json!({}));
        let (one, other) = tokio::join!(first.post(&path, &nothing), second.post(&path, &nothing));
        let signed = match (one.status, other.status) {
            (200, 409) => one,
            (409, 200) => other,
            both => panic!("{both:?}: {:?}", desk.demo.log()),
        };
        assert_eq!(desk.kept(note).await, signed.json::<NoteAnswer>().unwrap());
    }
}

/// Whoever signs has the text in front of them, and it is that text which is signed.
#[tokio::test]
async fn nobody_changes_a_note_while_it_is_being_signed() {
    let desk = Desk::new().await;
    let signer = desk.demo.signed_in_as("clinician");
    let author = desk.demo.signed_in(other_clinician(&desk.demo).await);
    for _ in 0..5 {
        let note = desk.note(Unsigned).await;
        let (signing, note_path) = (path::sign_note(note), path::note(note));
        let (nothing, change) = (json!({}), json!({ "title": "Something else" }));
        let (signed, changed) = tokio::join!(
            signer.post(&signing, &nothing),
            author.patch(&note_path, &change)
        );
        assert_eq!(signed.status, 200, "{:?}", desk.demo.log());
        let signed: NoteAnswer = signed.json().unwrap();
        assert_eq!(desk.kept(note).await, signed);
        let title = if changed.status == 409 {
            "Progress note"
        } else {
            "Something else"
        };
        assert_eq!(signed.title, title, "{changed}");
    }
}

/// Two windows have the same note open. The second one must not write over what the first has saved, and must
/// not put a name to a text that nobody has read there.
#[tokio::test]
async fn a_change_and_a_signature_can_ask_that_the_note_is_still_the_one_that_was_read() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    let note = desk.note(Draft).await;
    let seen = |path: String, at: Instant| format!("{path}?unchangedSince={at}");
    let read = desk.kept(note).await;
    let change = seen(path::note(note), read.updated_at);
    let first = clinician
        .patch(&change, &json!({ "title": "The first" }))
        .await;
    assert_eq!(first.status, 200, "{first}");
    let saved = desk.kept(note).await;
    assert_eq!(saved.title, "The first");

    let signature = seen(path::sign_note(note), read.updated_at);
    for answer in [
        clinician
            .patch(&change, &json!({ "title": "The second" }))
            .await,
        clinician.post(&signature, &json!({})).await,
    ] {
        assert_eq!(answer.status, 409, "{answer}");
        assert_eq!(
            answer.problem().unwrap().detail,
            "Somebody has changed this note since it was read. Read it again first."
        );
        assert_eq!(desk.kept(note).await, saved);
    }

    // Whoever has read it again may go on.
    let signature = seen(path::sign_note(note), saved.updated_at);
    let signed = clinician.post(&signature, &json!({})).await;
    assert_eq!(signed.status, 200, "{signed}");
    assert_eq!(desk.kept(note).await.title, "The first");
}

/// From the signature on, what a note says is what somebody has put their name to.
#[tokio::test]
async fn what_a_signed_note_says_stays_as_it_is() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    let addendum = "A signed note cannot be edited. Record an addendum against it instead.";
    let in_error = "This note was signed before it was entered in error, and cannot be edited.";
    for (state, detail) in [
        (Signed, addendum),
        (Amended, addendum),
        (EnteredInError, in_error),
    ] {
        let note = desk.note_with(state, true, json!({})).await;
        let before = desk.kept(note).await;
        for change in [
            json!({ "title": "Something else" }),
            json!({ "blocks": [] }),
            json!({ "title": "Something else", "blocks": [{ "type": "paragraph" }] }),
            // Not even together with the one change that is left, and not to what it says already.
            json!({ "title": "Something else", "state": "ENTERED_IN_ERROR" }),
            json!({ "title": "Progress note" }),
        ] {
            let answer = clinician.patch(&path::note(note), &change).await;
            assert_eq!(answer.status, 409, "{state:?}: {change}: {answer}");
            let problem = answer.problem().unwrap();
            assert_eq!(
                (problem.kind, problem.detail.as_str()),
                (Kind::Conflict, detail)
            );
            assert_eq!(desk.kept(note).await, before, "{state:?}: {change}");
        }
    }
}

#[tokio::test]
async fn what_an_unsigned_note_says_can_change() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    for state in [Draft, AiDraftReview, Unsigned, EnteredInError] {
        let note = desk.note(state).await;
        let change = json!({ "title": "Something else", "blocks": [], "state": state });
        let (answer, entries) =
            entries_of(&desk.demo, clinician.patch(&path::note(note), &change)).await;
        assert_eq!(answer.status, 200, "{state:?}: {answer}");
        let there = desk.kept(note).await;
        assert_eq!(
            (there.title.as_str(), there.blocks.len()),
            ("Something else", 0)
        );
        assert_eq!(there.state, state);
        // Nothing was moved, so nothing says so.
        let said = json!({ "fields": ["title", "blocks", "state"] });
        assert_eq!(Value::from(noted(&entries, "note.updated")), said);
    }
}

#[tokio::test]
async fn the_assigned_cosigner_signs_as_well_and_the_signature_stays() {
    let desk = Desk::new().await;
    let cosigner = desk.demo.signed_in_as("clinician");
    // What was added before does not take the signature away.
    for state in [Signed, Amended] {
        let waiting = json!({ "cosignerId": cosigner.user });
        let note = desk.note_with(state, true, waiting).await;
        let before = desk.kept(note).await;
        let (answer, entries) = entries_of(
            &desk.demo,
            cosigner.post(&path::cosign_note(note), &json!({})),
        )
        .await;
        assert_eq!(answer.status, 200, "{state:?}: {answer}");
        let cosigned: NoteAnswer = answer.json().unwrap();
        let at = cosigned.cosigned_at.unwrap();
        assert!(recent(at), "{at}");
        let updated_at = cosigned.updated_at;
        assert_eq!(
            cosigned,
            NoteAnswer {
                cosigned_at: Some(at),
                updated_at,
                ..before
            }
        );
        assert_eq!(desk.kept(note).await, cosigned);
        assert_eq!(
            actions(&entries),
            ["chart.access", "note.updated", "phi.read"]
        );
        let said = json!({ "fields": ["cosignedAt"] });
        assert_eq!(Value::from(noted(&entries, "note.updated")), said);
    }
}

/// Whoever did not get the answer to the first one can finish what comes after it.
#[tokio::test]
async fn a_cosignature_that_is_there_is_the_answer_to_the_next_one() {
    let desk = Desk::new().await;
    let cosigner = desk.demo.signed_in_as("clinician");
    for state in [Signed, Amended] {
        let at = days_ago(1);
        let there = json!({ "cosignerId": cosigner.user, "cosignedAt": at });
        let note = desk.note_with(state, true, there).await;
        let before = desk.kept(note).await;
        assert_eq!(before.cosigned_at, Some(at));
        let (answer, entries) = entries_of(
            &desk.demo,
            cosigner.post(&path::cosign_note(note), &json!({})),
        )
        .await;
        assert_eq!(answer.status, 200, "{state:?}: {answer}");
        assert_eq!(answer.json::<NoteAnswer>().unwrap(), before);
        assert_eq!(desk.kept(note).await, before);
        // Nothing was signed, so nothing says so.
        assert_eq!(actions(&entries), ["chart.access", "phi.read"]);
    }
}

#[tokio::test]
async fn of_two_cosignatures_at_the_same_moment_both_are_told_of_the_first() {
    let desk = Desk::new().await;
    let cosigner = desk.demo.signed_in_as("clinician");
    let waiting = json!({ "cosignerId": cosigner.user });
    for _ in 0..5 {
        let note = desk.note_with(Signed, true, waiting.clone()).await;
        let (path, nothing) = (path::cosign_note(note), json!({}));
        let ((one, other), entries) = entries_of(&desk.demo, async {
            tokio::join!(
                cosigner.post(&path, &nothing),
                cosigner.post(&path, &nothing)
            )
        })
        .await;
        let both = (one.status, other.status);
        assert_eq!(both, (200, 200), "{:?}", desk.demo.log());
        let there = desk.kept(note).await;
        assert_eq!(one.json::<NoteAnswer>().unwrap(), there);
        assert_eq!(other.json::<NoteAnswer>().unwrap(), there);
        let signed = actions(&entries)
            .into_iter()
            .filter(|action| *action == "note.updated");
        assert_eq!(signed.count(), 1);
    }
}

#[tokio::test]
async fn nobody_cosigns_in_the_name_of_somebody_else_at_the_same_moment() {
    let desk = Desk::new().await;
    let cosigner = desk.demo.signed_in_as("clinician");
    let colleague = desk.demo.signed_in(other_clinician(&desk.demo).await);
    let waiting = json!({ "cosignerId": cosigner.user });
    for _ in 0..5 {
        let note = desk.note_with(Signed, true, waiting.clone()).await;
        let (cosigns, changes) = (path::cosign_note(note), path::note(note));
        let (nothing, change) = (json!({}), json!({ "cosignerId": colleague.user }));
        let ((cosigned, changed), entries) = entries_of(&desk.demo, async {
            tokio::join!(
                cosigner.post(&cosigns, &nothing),
                colleague.patch(&changes, &change)
            )
        })
        .await;
        let there = desk.kept(note).await;
        let (whose, is_cosigned, field) = match (cosigned.status, changed.status) {
            (200, 409) => (cosigner.user, true, "cosignedAt"),
            (403, 200) => (colleague.user, false, "cosignerId"),
            both => panic!("{both:?}: {:?}", desk.demo.log()),
        };
        assert_eq!(there.cosigner_id, Some(whose));
        assert_eq!(there.cosigned_at.is_some(), is_cosigned);
        let mut written = actions(&entries);
        written.retain(|action| *action == "note.updated");
        assert_eq!(written.len(), 1);
        let said = Value::from(noted(&entries, "note.updated"));
        assert_eq!(said, json!({ "fields": [field] }));
    }
}

#[tokio::test]
async fn nobody_but_the_assigned_cosigner_cosigns() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    let assigned = testberg(&desk.demo).await;
    // Neither before the other one did, nor after it. Whoever signed it is the assigned one here, which
    // changes nothing.
    for cosigned_at in [None, Some(days_ago(1))] {
        let there = json!({ "cosignerId": assigned, "cosignedAt": cosigned_at });
        let note = desk.note_with(Signed, true, there).await;
        let before = desk.kept(note).await;
        let (answer, entries) = entries_of(
            &desk.demo,
            clinician.post(&path::cosign_note(note), &json!({})),
        )
        .await;
        assert_eq!(answer.status, 403, "{answer}");
        let problem = answer.problem().unwrap();
        assert_eq!(
            problem.detail,
            "Only the assigned cosigner may cosign this clinical note."
        );
        assert_eq!(problem.reason.as_deref(), Some("cosigner"));
        assert_eq!(desk.kept(note).await, before);

        // Whoever is told that it is not for them has found out that it is there.
        assert_eq!(
            actions(&entries),
            ["chart.access", "authorisation.denied", "phi.read"]
        );
        let entry = &entries[1];
        assert_eq!(
            (entry.target_type.as_str(), entry.outcome.as_str()),
            ("ClinicalNote", "failure")
        );
        assert_eq!(entry.target_id, Some(note.to_string()));
        assert_eq!(entry.patient_id, Some(desk.chart.patient));
        assert_eq!(entry.actor_id, clinician.user.to_string());
        let said = noted(&entries, "authorisation.denied");
        assert_eq!(
            Value::from(said),
            json!({ "reason": "cosigner", "roles": ["clinician"] })
        );
    }
}

#[tokio::test]
async fn there_is_no_cosignature_under_a_note_that_has_no_signature_or_needs_no_second_one() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    let first = "A clinical note must be signed before it can be cosigned.";
    let why = "This clinical note does not require a cosignature.";
    let waiting = json!({ "cosignerId": clinician.user });
    for (state, signed, there, detail) in [
        (Draft, false, waiting.clone(), first),
        (AiDraftReview, false, waiting.clone(), first),
        (Unsigned, false, waiting.clone(), first),
        (EnteredInError, false, waiting.clone(), first),
        (EnteredInError, true, waiting.clone(), first),
        // The word alone is no signature.
        (Signed, false, waiting.clone(), first),
        (Amended, false, waiting, first),
        (Signed, true, json!({}), why),
    ] {
        let note = desk.note_with(state, signed, there).await;
        let before = desk.kept(note).await;
        let answer = clinician.post(&path::cosign_note(note), &json!({})).await;
        assert_eq!(answer.status, 409, "{state:?}: {answer}");
        assert_eq!(answer.problem().unwrap().detail, detail, "{state:?}");
        assert_eq!(desk.kept(note).await, before);
    }
}

#[tokio::test]
async fn the_cosigner_can_be_another_one_until_they_have_signed() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    let (assigned, other) = (testberg(&desk.demo).await, clinician.user);
    for state in EVERY_STATE {
        let note = desk
            .note_with(state, true, json!({ "cosignerId": assigned }))
            .await;
        let answer = clinician
            .patch(&path::note(note), &json!({ "cosignerId": other }))
            .await;
        assert_eq!(answer.status, 200, "{state:?}: {answer}");
        assert_eq!(desk.kept(note).await.cosigner_id, Some(other));
    }
    for state in [Signed, Amended, EnteredInError] {
        let there = json!({ "cosignerId": assigned, "cosignedAt": days_ago(1) });
        let note = desk.note_with(state, true, there).await;
        let before = desk.kept(note).await;
        let answer = clinician
            .patch(&path::note(note), &json!({ "cosignerId": other }))
            .await;
        assert_eq!(answer.status, 409, "{state:?}: {answer}");
        let detail = answer.problem().unwrap().detail;
        assert_eq!(
            detail,
            "A cosigned note cannot be assigned to a different cosigner."
        );
        assert_eq!(desk.kept(note).await, before);
        // The same one again is no other one.
        let answer = clinician
            .patch(&path::note(note), &json!({ "cosignerId": assigned }))
            .await;
        assert_eq!(answer.status, 200, "{state:?}: {answer}");
        let updated_at = answer.json::<NoteAnswer>().unwrap().updated_at;
        assert_eq!(
            desk.kept(note).await,
            NoteAnswer {
                updated_at,
                ..before
            }
        );
    }
}

/// Otherwise the note would say that somebody has cosigned it who never saw it.
#[tokio::test]
async fn nobody_cosigns_a_note_that_is_being_given_to_another_cosigner() {
    let desk = Desk::new().await;
    let named = desk.demo.signed_in_as("clinician");
    let other = testberg(&desk.demo).await;
    let waiting = json!({ "cosignerId": named.user });
    let note = desk.note_with(Signed, true, waiting).await;
    let (path, nothing) = (path::cosign_note(note), json!({}));
    let (answer, entries) = desk
        .while_it_changes(
            note,
            json!({ "cosignerId": other }),
            named.post(&path, &nothing),
        )
        .await;
    assert_eq!(answer.status, 403, "{answer}");
    let detail = answer.problem().unwrap().detail;
    assert_eq!(
        detail,
        "Only the assigned cosigner may cosign this clinical note."
    );
    let kept = desk.kept(note).await;
    assert_eq!((kept.cosigner_id, kept.cosigned_at), (Some(other), None));
    assert_eq!(
        actions(&entries),
        ["chart.access", "authorisation.denied", "phi.read"]
    );
}

#[tokio::test]
async fn nobody_becomes_the_cosigner_of_a_note_that_is_being_cosigned() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    let cosigner = testberg(&desk.demo).await;
    let waiting = json!({ "cosignerId": cosigner });
    let note = desk.note_with(Signed, true, waiting).await;
    let (path, at) = (path::note(note), days_ago(0));
    let myself = json!({ "cosignerId": clinician.user });
    let (answer, entries) = desk
        .while_it_changes(
            note,
            json!({ "cosignedAt": at }),
            clinician.patch(&path, &myself),
        )
        .await;
    assert_eq!(answer.status, 409, "{answer}");
    let detail = answer.problem().unwrap().detail;
    assert_eq!(
        detail,
        "A cosigned note cannot be assigned to a different cosigner."
    );
    let kept = desk.kept(note).await;
    assert_eq!(
        (kept.cosigner_id, kept.cosigned_at),
        (Some(cosigner), Some(at))
    );
    assert_eq!(actions(&entries), ["chart.access", "phi.read"]);
}

#[tokio::test]
async fn something_is_added_to_a_signed_note_and_the_note_says_so() {
    let desk = Desk::new().await;
    // Boris Testberg wrote and signed the note, and Adaeze Okafor corrects it.
    let clinician = desk.demo.signed_in_as("clinician");
    let note = desk.note(Signed).await;
    let before = desk.kept(note).await;
    let blocks = json!([{ "type": "text", "text": "The dose was 500 mg, not 250 mg." }]);
    let new = json!({ "blocks": blocks, "reason": "Transcription error" });
    let (answer, entries) =
        entries_of(&desk.demo, clinician.post(&path::addenda(note), &new)).await;
    assert_eq!(answer.status, 201, "{answer}");
    assert_eq!(answer.header("location"), path::addenda(note));
    let added: AddendumAnswer = answer.json().unwrap();
    assert_eq!((added.note_id, added.author_id), (note, clinician.user));
    assert_eq!(json!(added.blocks), blocks);
    assert_eq!(added.reason.as_deref(), Some("Transcription error"));
    // There is nothing to come back to: it is signed as it is written.
    assert!(added.signed_at.is_some_and(recent), "{added:?}");
    assert_eq!(desk.added(note).await, std::slice::from_ref(&added));

    // The note is what it was, and says that there is more to read.
    let after = desk.kept(note).await;
    let updated_at = after.updated_at;
    assert_eq!(
        after,
        NoteAnswer {
            state: Amended,
            updated_at,
            ..before
        }
    );

    assert_eq!(
        actions(&entries),
        [
            "chart.access",
            "note.updated",
            "note.addendum.created",
            "phi.read"
        ]
    );
    let said = json!({ "fields": ["state"], "stateFrom": "SIGNED", "stateTo": "AMENDED" });
    assert_eq!(Value::from(noted(&entries, "note.updated")), said);
    let fields = ["noteId", "authorId", "blocks", "reason", "signedAt"];
    let said = json!({ "fields": fields, "noteId": note });
    assert_eq!(Value::from(noted(&entries, "note.addendum.created")), said);
    let entry = &entries[2];
    assert_eq!(entry.target_id, Some(added.id.to_string()));
    assert_eq!(entry.patient_id, Some(desk.chart.patient));
    assert_eq!(entry.encounter_id, Some(desk.chart.visit));

    // A correction of the correction is another one, and nobody has to say why.
    let more = json!({ "blocks": [{ "type": "text", "text": "And twice a day." }] });
    let (answer, entries) =
        entries_of(&desk.demo, clinician.post(&path::addenda(note), &more)).await;
    assert_eq!(answer.status, 201, "{answer}");
    let another: AddendumAnswer = answer.json().unwrap();
    assert_eq!(another.reason, None);
    assert_eq!(desk.added(note).await, [added, another]);
    assert_eq!(desk.kept(note).await.state, Amended);
    let said = json!({ "fields": ["state"] });
    assert_eq!(Value::from(noted(&entries, "note.updated")), said);
}

/// Before the signature that would only be another way to edit it, and after it was entered in error there
/// is nothing left to correct.
#[tokio::test]
async fn nothing_is_added_to_a_note_that_is_not_signed() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    for (state, name) in [
        (Draft, "DRAFT"),
        (AiDraftReview, "AI_DRAFT_REVIEW"),
        (Unsigned, "UNSIGNED"),
        (EnteredInError, "ENTERED_IN_ERROR"),
    ] {
        let note = desk
            .note_with(state, state == EnteredInError, json!({}))
            .await;
        let before = desk.kept(note).await;
        let answer = clinician
            .post(&path::addenda(note), &json!({ "blocks": [] }))
            .await;
        assert_eq!(answer.status, 409, "{name}: {answer}");
        let expected =
            format!("A clinical note in {name} cannot move to AMENDED. It can move to: nothing.");
        assert_eq!(answer.problem().unwrap().detail, expected);
        assert_eq!(desk.kept(note).await, before);
        assert_eq!(desk.added(note).await, []);
    }
}

/// Whoever adds something puts their name to it, so nobody can name somebody else, another note or
/// another moment. It is refused and not passed over, because the one who sent it would believe it.
#[tokio::test]
async fn nobody_adds_something_in_the_name_of_somebody_else() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    let note = desk.note(Signed).await;
    for (name, value) in [
        ("authorId", json!(testberg(&desk.demo).await)),
        ("noteId", json!(note)),
        ("signedAt", json!(days_ago(1))),
    ] {
        let new = json!({ "blocks": [], name: value });
        let answer = clinician.post(&path::addenda(note), &new).await;
        assert_eq!(answer.status, 422, "{name}: {answer}");
        let said = &answer.problem().unwrap().errors[0].message;
        assert_eq!(*said, format!("Unrecognized key: \"{name}\""));
    }
    assert_eq!(desk.added(note).await, []);
    assert_eq!(desk.kept(note).await.state, Signed);
}

#[tokio::test]
async fn what_was_added_is_read_from_the_oldest_to_the_newest() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    let (note, other) = (desk.note(Signed).await, desk.note(Signed).await);
    for (note, reason) in [
        (note, "First"),
        (other, "Not here"),
        (note, "Second"),
        (note, "Third"),
    ] {
        let new = json!({ "blocks": [], "reason": reason });
        assert_eq!(clinician.post(&path::addenda(note), &new).await.status, 201);
    }
    let page = async |query: &str| -> (Vec<String>, Value) {
        let answer = clinician
            .get(&format!("{}{query}", path::addenda(note)))
            .await;
        let page: Page<AddendumAnswer> = answer.json().unwrap();
        assert!(page.data.iter().all(|addendum| addendum.note_id == note));
        let reasons = page
            .data
            .into_iter()
            .map(|addendum| addendum.reason.unwrap())
            .collect();
        (reasons, serde_json::to_value(page.page).unwrap())
    };
    let (all, which) = page("").await;
    assert_eq!(all, ["First", "Second", "Third"]);
    assert_eq!(
        which,
        json!({ "page": 1, "pageSize": 25, "total": 3, "totalPages": 1 })
    );
    assert_eq!(page("?order=asc&sort=createdAt").await.0, all);
    let (newest, which) = page("?order=desc&sort=createdAt&pageSize=2").await;
    assert_eq!(newest, ["Third", "Second"]);
    assert_eq!(
        which,
        json!({ "page": 1, "pageSize": 2, "total": 3, "totalPages": 2 })
    );
    assert_eq!(page("?order=desc&page=2&pageSize=2").await.0, ["First"]);

    // The trail names the note as well: nobody reads what was added without it.
    let (_, entries) = entries_of(&desk.demo, clinician.get(&path::addenda(note))).await;
    assert_eq!(actions(&entries), ["chart.access", "phi.read"]);
    let read = noted(&entries, "phi.read");
    let types: Vec<_> = read["targets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| &one["type"])
        .collect();
    assert_eq!(
        types,
        [
            "ClinicalNote",
            "NoteAddendum",
            "NoteAddendum",
            "NoteAddendum"
        ]
    );
}

/// It is there because a signed note cannot be changed, so it cannot be changed either.
#[tokio::test]
async fn what_was_added_has_no_address_at_which_it_could_be_changed() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    let note = desk.note(Signed).await;
    let new = json!({ "blocks": [], "reason": "Correction" });
    let added = clinician.post(&path::addenda(note), &new).await;
    let added: AddendumAnswer = added.json().unwrap();
    let change = json!({ "reason": "Something else" });
    let all = path::addenda(note);
    for path in [format!("{all}/{}", added.id), all] {
        let answer = clinician.patch(&path, &change).await;
        assert_eq!(answer.status, 404, "{path}: {answer}");
    }
    assert_eq!(desk.added(note).await, [added]);
}

/// The database says that the column has JSON in it, and not what. A chart opens all the same.
#[tokio::test]
async fn a_note_with_something_that_is_no_block_can_still_be_read() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    let kept = json!({ "type": "text", "text": "Kept.", "more": [1, { "two": null }] });
    for (blocks, readable) in [
        (json!("not a list"), json!([])),
        (json!({ "type": "text" }), json!([])),
        (json!([1, kept, "two", null, [], {}]), json!([kept, {}])),
    ] {
        let note = desk
            .note_with(Signed, true, json!({ "blocks": blocks }))
            .await;
        let answer = clinician.get(&path::note(note)).await;
        assert_eq!(
            answer.json::<Value>().unwrap()["blocks"],
            readable,
            "{blocks}"
        );
        // The same is true for what was added.
        let added = json!({ "noteId": note, "authorId": desk.chart.provider, "blocks": blocks });
        desk.demo.insert::<NoteAddendum>(&added).await.unwrap();
        let answer = clinician.get(&path::addenda(note)).await;
        assert_eq!(
            answer.json::<Value>().unwrap()["data"][0]["blocks"],
            readable,
            "{blocks}"
        );
    }
}

/// What came in can be written down and read again, however deep it goes, or it does not come in.
#[tokio::test]
async fn a_block_is_as_deep_as_a_body_can_be() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    let path = path::note(desk.note(Draft).await);
    let mut deepest = 0;
    for depth in [1, 100, 123, 124, 125, 126, 127, 128] {
        let deep = (0..depth).fold(json!("Feels well."), |inside, _| json!([inside]));
        let change = json!({ "blocks": [{ "deep": deep }] });
        let answer = clinician.patch(&path, &change).await;
        if answer.status == 200 {
            let note: Value = clinician.get(&path).await.json().unwrap();
            assert_eq!(note["blocks"], change["blocks"]);
            deepest = depth;
        } else {
            assert_eq!(answer.status, 400, "{depth}: {answer}");
        }
    }
    assert!((100..128).contains(&deepest), "{deepest}");
}

/// What still has to be signed is what somebody looks for.
#[tokio::test]
async fn notes_without_a_signature_come_last_by_signature_and_first_the_other_way() {
    let desk = Desk::new().await;
    let clinician = desk.demo.signed_in_as("clinician");
    let unsigned = desk.note(Unsigned).await;
    let signed_later = desk
        .note_with(Signed, true, json!({ "signedAt": days_ago(2) }))
        .await;
    let signed_first = desk
        .note_with(Signed, true, json!({ "signedAt": days_ago(3) }))
        .await;
    let unsigned_too = desk.note(Draft).await;
    let sorted = async |order: &str| -> Vec<Uuid> {
        let (path, patient) = (path::NOTES, desk.chart.patient);
        let list = format!("{path}?patientId={patient}&sort=signedAt&order={order}");
        let page: Page<NoteAnswer> = clinician.get(&list).await.json().unwrap();
        let of_these = [unsigned, signed_later, signed_first, unsigned_too];
        page.data
            .iter()
            .map(|note| note.id)
            .filter(|id| of_these.contains(id))
            .collect()
    };
    assert_eq!(
        sorted("asc").await,
        [signed_first, signed_later, unsigned, unsigned_too]
    );
    assert_eq!(
        sorted("desc").await,
        [unsigned, unsigned_too, signed_later, signed_first]
    );
}
