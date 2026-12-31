//! A working day of a practice, from door to door: booked, checked in, taken to a room, charted,
//! ordered, resulted, charged, claimed, paid, checked out.
//!
//! This is the acceptance test of the product. If it passes, a practice gets through its day.
//!
//! There is a scene for each act, with the person who does it in a practice, and each has a practice of its
//! own in the middle of the same morning. So one that fails takes no other along. The last scene is played by
//! several people in one practice, and ends with the administrator who reads what each of them did.

use crate::Stage;
use crate::practice::{
    CLAIM, DIAGNOSIS_FOR_A_CHARGE, IN_A_LIST, PATIENT, REASON_OF_THE_VISIT, REMITTANCE, RESULT,
};
use crate::support::{check, has_title, open, sees_message, tests, visit};
use openrunic_browser_tests::{
    Failure, Page, Test, any, button, dialog, exactly, field, heading, link, matching, role,
    selector, text,
};

/// Every scene, in the order of the day.
pub fn tests<'a>(stage: &'a Stage<'a>) -> Vec<Test<'a>> {
    tests![
        stage;
        the_front_desk_books_an_appointment,
        the_front_desk_checks_the_patient_in,
        a_patient_is_taken_to_a_room_and_the_day_ends_with_checking_out,
        the_clinician_opens_the_chart,
        the_clinician_writes_and_signs_a_note,
        the_clinician_places_an_order,
        the_clinician_reviews_and_signs_a_result,
        the_biller_captures_the_charges,
        the_biller_submits_a_claim,
        the_biller_works_a_remittance,
        the_biller_takes_a_payment,
        the_record_of_who_did_what_carries_the_day,
        the_navigation_leads_to_the_clinical_screens,
    ]
}

fn the_front_desk_books_an_appointment(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    let practice = stage.practice(page, "front-desk")?;
    practice.act(page, "1. Book an appointment", |page| {
        visit(page, "/schedule", "Schedule", stage.rules)?;
        page.press(&button("Find available"))?;
        page.sees(&text(matching("^Next open")))?;
        page.press(&button(matching(r"^Book \d\d:\d\d with")).first())?;

        let booking = dialog("Book appointment");
        page.sees(&booking)?;
        page.choose(&field("Patient").inside(&booking), matching(IN_A_LIST))?;
        page.press(&button("Book Tess").inside(&booking))?;
        sees_message(page, "Appointment booked")
    })
}

fn the_front_desk_checks_the_patient_in(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    let practice = stage.practice(page, "front-desk")?;
    practice.act(page, "2. Check the patient in", |page| {
        visit(page, "/schedule", "Schedule (check-in)", stage.rules)?;
        checks_somebody_in(page).map(drop)
    })
}

/// Checks in whoever has an appointment that is only booked, since nobody else can be, and says who that is.
fn checks_somebody_in(page: &mut Page<'_>) -> Result<String, Failure> {
    let booked = button(matching(", Booked$")).first();
    // "HH:MM to HH:MM, Given Family, Reason, Clinician, Booked"
    let appointment = page.name_of(&booked)?;
    let name = appointment
        .split(", ")
        .nth(1)
        .unwrap_or_default()
        .to_owned();
    let given = name.split(' ').next().unwrap_or_default();
    if given.is_empty() {
        let why = format!("there is no patient in \"{appointment}\"");
        return Err(Failure::Found(why));
    }
    page.press(&booked)?;

    let check_in = button(format!("Check in {given}"));
    let context = role("complementary", "Page context");
    page.press(&check_in.clone().inside(&context))?;
    // Before anything happens it says whose visit this is and what follows. The wording may
    // change; without either of the two somebody confirms something they cannot know.
    let confirmation = role("alertdialog", "Check in this patient");
    page.says(&confirmation, matching(given))?;
    page.says(&confirmation, matching("Flow Board"))?;
    page.press(&check_in.inside(&confirmation))?;
    sees_message(page, "Checked in")?;
    Ok(name)
}

/// Whoever was taken to a room is the one who leaves.
fn a_patient_is_taken_to_a_room_and_the_day_ends_with_checking_out(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    let practice = stage.practice(page, "clinician")?;
    let mut given = String::new();
    practice.act(page, "3. Take the patient to a room", |page| {
        visit(page, "/schedule/flow-board", "Flow board", stage.rules)?;
        // Whoever has arrived and is in no room yet: the board offers this for nobody else.
        let to_a_room = button(matching("^Move .+ to roomed$")).first();
        let name = page.name_of(&to_a_room)?;
        let name = name.trim_start_matches("Move ");
        given = name.trim_end_matches(" to roomed").to_owned();
        page.press(&to_a_room)?;
        sees_message(page, "Roomed")?;

        // The field and the button carry the whole name.
        let whole = matching(format!(r"^Room for {given}\b"));
        page.fill(&role("combobox", whole), "Room 1")?;
        let assign = matching(format!(r"^Assign the room for {given}\b"));
        page.press(&button(assign))?;
        sees_message(page, "Room assigned")
    })?;
    practice.act(page, "12. Check the patient out", |page| {
        page.press(&button(format!("Move {given} to in progress")))?;
        page.press(&button(format!("Move {given} to checked out")))?;
        sees_message(page, "Checked out")
    })
}

/// Goes to the chart the way people do.
fn opens_the_chart(page: &mut Page<'_>) -> Result<(), Failure> {
    open(page, "/patients")?;
    page.press(&link(matching(IN_A_LIST)).first())?;
    has_title(page, PATIENT)
}

fn the_clinician_opens_the_chart(page: &mut Page<'_>, stage: &Stage<'_>) -> Result<(), Failure> {
    let practice = stage.practice(page, "clinician")?;
    practice.act(page, "4. Open the patient's chart", |page| {
        opens_the_chart(page)?;
        check(page, "Patient chart", stage.rules)?;
        page.sees(&role("tab", "Summary"))?;
        // A tab that counts shows that there is a chart, and not only an empty page with a name on it.
        let results = role("tab", matching("^Results"));
        page.press(&results)?;
        page.wait_until("have the results in front", |page| {
            let is_selected = page.attribute_of(&results, "aria-selected")?;
            Ok(is_selected.as_deref() == Some("true"))
        })
    })?;
    practice.act(
        page,
        "4a. A row that is moved keeps the drug it is about",
        |page| {
            page.press(&role("tab", matching("^Medications")))?;
            let table = selector(".or-table__scroll").first();
            let drug = selector(".or-table__row .or-table__td")
                .first()
                .inside(&table);

            // How far it has been moved, and how far that is possible.
            let moved = |page: &mut Page<'_>| -> Result<(f64, f64), Failure> {
                let mut length = |name| -> Result<f64, Failure> {
                    Ok(page.property_of(&table, name)?.as_f64().unwrap_or_default())
                };
                let hidden = length("scrollWidth")? - length("clientWidth")?;
                Ok((length("scrollLeft")?, hidden))
            };
            // A table that fits says nothing about what happens when it is moved. The letters of a page can
            // come after its words, and with them the table has another width.
            let mut last = (0.0, 0.0);
            let went = page.wait_until("have moved the table to its end", |page| {
                last = moved(page)?;
                let (done, hidden) = last;
                if hidden > 0.0 && done >= hidden - 1.0 {
                    return Ok(true);
                }
                page.scroll(&table, hidden - done, 0.0)?;
                Ok(false)
            });
            went.map_err(|failure| match failure {
                Failure::Found(what) => {
                    let (done, hidden) = last;
                    Failure::Found(format!("{what}, but to {done} of {hidden} pixels"))
                }
                other => other,
            })?;
            // How wide anything is may change. The name of the drug stays at the edge whatever that is.
            let place = page.area_of(&table)?;
            let after = page.area_of(&drug)?;
            page.sees(&drug)?;
            match (after.left - place.left).abs() < 2.0 {
                true => Ok(()),
                false => Err(Failure::Found(format!(
                    "the drug is at {} and its table at {}, so a dose stands there without its drug",
                    after.left, place.left
                ))),
            }
        },
    )
}

fn the_clinician_writes_and_signs_a_note(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    let practice = stage.practice(page, "clinician")?;
    practice.act(page, "5. Write and sign a note", |page| {
        opens_the_note(page)?;
        check(page, "Encounter note", stage.rules)?;
        signs_the_note(page)
    })
}

/// Goes to the note of this morning's visit, from the chart.
fn opens_the_note(page: &mut Page<'_>) -> Result<(), Failure> {
    opens_the_chart(page)?;
    page.press(&role("tab", matching("^Visits")))?;
    let visit = any("row").saying(matching(REASON_OF_THE_VISIT)).first();
    page.press(&link(matching("^Open note")).inside(&visit))?;
    has_title(page, "Visit note")
}

fn signs_the_note(page: &mut Page<'_>) -> Result<(), Failure> {
    let subjective = role("textbox", "Subjective");
    let story = "Patient reports the cough has settled. No fever since Friday.";
    page.fill(&subjective, story)?;
    let assessment = "Resolving viral upper respiratory infection.";
    page.fill(&role("textbox", "Assessment"), assessment)?;

    page.press(&button("Sign note"))?;
    let confirmation = role("alertdialog", "Sign this note?");
    page.press(&button("Sign note").inside(&confirmation))?;
    // A signed note cannot be changed, so the fields are gone and not only grey.
    page.sees(&text("Signed and locked"))?;
    page.does_not_see(&subjective)?;
    // The words that were typed last are in it.
    page.sees(&text(assessment))
}

fn the_clinician_places_an_order(page: &mut Page<'_>, stage: &Stage<'_>) -> Result<(), Failure> {
    let practice = stage.practice(page, "clinician")?;
    practice.act(page, "6. Place an order", |page| {
        visit(page, "/orders/new", "New order", stage.rules)?;
        page.choose(&field(exactly("Ordering for")), matching(IN_A_LIST))?;
        let favourites = role("group", "Favourite orders");
        page.press(&any("button").first().inside(&favourites))?;

        // Two things stand between a draft and a signature, and both are there for the patient. An
        // order nothing justifies cannot be signed, and one that repeats a test which is on its way
        // needs a reason.
        page.choose_at(&field("Diagnosis this order justifies").first(), 1)?;
        let keep = button("Override and keep this order");
        if page.count(&keep)? > 0 {
            page.choose_at(&field("Reason for overriding"), 1)?;
            page.press(&keep.first())?;
            page.sees(&text("Overridden"))?;
        }
        // Only the practice knows who does it, so the page has a field for that and names nobody by itself.
        let laboratory = "Testville Reference Lab";
        page.fill(&field(exactly("Destination")), laboratory)?;

        page.press(&button(matching(r"^Sign \d+ order")).last())?;
        let signing = dialog("Sign these orders");
        page.says(&signing, format!("to {laboratory}"))?;
        page.press(&button("Sign and mark as sent").inside(&signing))?;
        sees_message(page, matching("(?i)order.* signed"))?;
        page.sees(&text(format!("Marked as sent to {laboratory}.")))
    })
}

fn the_clinician_reviews_and_signs_a_result(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    let practice = stage.practice(page, "clinician")?;
    practice.act(page, "7. Review and sign a result", |page| {
        visit(page, "/results", "Results", stage.rules)?;
        let queue = role("list", "Results to review");
        page.sees(&queue)?;
        // Whatever cannot wait comes first.
        page.says(
            &any("listitem").first().inside(&queue),
            matching("(?i)critical"),
        )?;

        page.press(&link(format!("Sign {}", RESULT)))?;
        let signing = dialog("Sign this result");
        page.press(&button("Sign result").inside(&signing))?;
        sees_message(page, format!("{} signed", RESULT))
    })
}

fn the_biller_captures_the_charges(page: &mut Page<'_>, stage: &Stage<'_>) -> Result<(), Failure> {
    let practice = stage.practice(page, "biller")?;
    practice.act(page, "8. Capture the charges", |page| {
        visit(page, "/billing/charges", "Charges", stage.rules)?;
        // One line has no diagnosis that justifies it, and until it has one the visit is not ready.
        let ready = button("Mark ready for billing");
        page.sees_disabled(&ready)?;
        page.press(&button(DIAGNOSIS_FOR_A_CHARGE))?;
        page.sees_enabled(&ready)?;
        page.sees(&text("Nothing blocks this visit from billing."))?;
        page.press(&ready)?;
        let confirmation = role("alertdialog", "Mark ready for billing");
        page.press(&button(exactly("Mark ready")).inside(&confirmation))?;
        sees_message(page, "Visit marked ready")
    })
}

fn the_biller_submits_a_claim(page: &mut Page<'_>, stage: &Stage<'_>) -> Result<(), Failure> {
    let practice = stage.practice(page, "biller")?;
    practice.act(page, "9. Submit the claim", |page| {
        visit(page, "/billing/claims", "Claims", stage.rules)?;
        submits_a_claim(page)
    })
}

fn submits_a_claim(page: &mut Page<'_>) -> Result<(), Failure> {
    // Claims are sent together only once a list shows claims in the same state.
    page.press(&button(matching("^Scrubbed")))?;
    let submit = button("Mark selected claims as submitted");
    page.sees(&submit)?;
    // The box somebody sees is drawn around one nobody can point at, so this goes by keyboard.
    page.focus(&role("checkbox", format!("Select claim {}", CLAIM)))?;
    page.press_key("Space")?;
    page.press(&submit)?;
    sees_message(page, "claim submitted")
}

fn the_biller_works_a_remittance(page: &mut Page<'_>, stage: &Stage<'_>) -> Result<(), Failure> {
    let practice = stage.practice(page, "biller")?;
    practice.act(page, "10. Work a remittance", |page| {
        visit(page, "/billing/remittance", "Remittance", stage.rules)?;
        page.sees(&heading(REMITTANCE))?;
        // What does not fit is not posted, and somebody has to decide about it.
        page.sees(&role("table", "Exception queue"))?;
        page.press(&link("Post the payment"))?;
        let confirmation = role("alertdialog", "Post this remittance");
        page.press(&button("Post the payment").inside(&confirmation))?;
        sees_message(page, "Remittance posted")
    })
}

fn the_biller_takes_a_payment(page: &mut Page<'_>, stage: &Stage<'_>) -> Result<(), Failure> {
    let practice = stage.practice(page, "biller")?;
    practice.act(page, "11. Take a payment", |page| {
        visit(page, "/billing/payments", "Payments", stage.rules)?;
        types_too_much_for_a_visit(page)?;
        // It opens on whoever owes the most.
        page.fill(&field(exactly("Amount")), "38.00")?;
        page.press(&button("Allocate oldest first"))?;
        page.press(&button("Take payment"))?;
        page.sees(&dialog(matching("^Receipt RCP-")))
    })
}

/// What is said about an amount stands below it, and must not push it out of sight.
fn types_too_much_for_a_visit(page: &mut Page<'_>) -> Result<(), Failure> {
    let table = selector(".or-table__scroll").first();
    let before = page.property_of(&table, "scrollWidth")?;
    let amount = field(matching("^Amount allocated to the visit")).first();
    page.fill(&amount, "999")?;
    page.press_key("Tab")?;
    page.sees(&text(matching("is outstanding on this visit")).inside(&table))?;
    let after = page.property_of(&table, "scrollWidth")?;
    if after == before {
        return Ok(());
    }
    let what = format!("the table was {before} pixels wide and is {after} with a mistake in it");
    Err(Failure::Found(what))
}

fn the_record_of_who_did_what_carries_the_day(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    let practice = stage.practice(page, "front-desk")?;
    let mut checked_in = String::new();
    practice.act(page, "2. Check the patient in", |page| {
        open(page, "/schedule")?;
        checked_in = checks_somebody_in(page)?;
        Ok(())
    })?;
    practice.act(page, "5. Write and sign a note", |page| {
        practice.sits_down(page, "clinician")?;
        opens_the_note(page)?;
        signs_the_note(page)
    })?;
    practice.act(page, "9. Submit the claim", |page| {
        practice.sits_down(page, "biller")?;
        open(page, "/billing/claims")?;
        submits_a_claim(page)
    })?;
    practice.act(page, "13. The record of who did what", |page| {
        practice.sits_down(page, "admin")?;
        // What was done just now has the date of this computer, and the practice lives on another day.
        visit(page, "/admin/audit?to=2999-12-31", "Audit", stage.rules)?;
        let events = role("table", matching("^Audit events"));
        for (whose, act) in [
            ("front-desk", "appointment.updated"),
            ("clinician", "Note sign"),
            ("biller", "Claim submit"),
        ] {
            // The list follows as soon as somebody is chosen.
            let somebody = practice.api.principal(whose);
            let who = somebody.name.unwrap_or_default();
            // A list of the staff has no titles in it, such as "MD".
            let who = who.split(',').next().unwrap_or_default();
            page.choose(&field(exactly("Actor")), who)?;
            page.arrives_at(matching(format!("actor={}", somebody.subject)))?;
            page.says(&any("row").saying(act).inside(&events).first(), who)?;
        }
        Ok(())
    })
}

fn the_navigation_leads_to_the_clinical_screens(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    let practice = stage.practice(page, "clinician")?;
    practice.act(page, "Navigation", |page| {
        visit(page, "/schedule", "Schedule (navigation)", stage.rules)?;
        for (screen, title) in [
            ("Patients", "Patients"),
            ("Orders", "Orders"),
            ("Billing", "Billing"),
            ("Schedule", "Schedule"),
        ] {
            // Below 1024 pixels the navigation is folded away behind a button, and is a dialog while it is
            // open. A test at one width would never get there.
            let menu = button("Menu");
            if page.count(&menu)? > 0 {
                page.press(&menu)?;
            }
            page.press(&link(exactly(screen)).first())?;
            has_title(page, title)?;
        }
        Ok(())
    })
}
