//! A working day of a practice, from door to door: booked, checked in, taken to a room, charted,
//! ordered, resulted, charged, claimed, paid, checked out.
//!
//! This is the acceptance test of the product. If it passes, a practice gets through its day.
//!
//! The staff app shows an invented practice here and keeps nothing of what is done in it. So the day is
//! not one long session but a scene for each act, and two chains where a screen remembers what was done
//! on it: the flow board, and the charges up to the claim. For the same reason the last scene does not
//! show that the acts before it were written down. It shows that the record of who did what is there and
//! speaks of the acts a day is made of.

use crate::practice;
use crate::support::{act, has_title, sees_message, tests, visit};
use openrunic_browser_tests::{
    Failure, Page, Rules, Test, any, button, dialog, exactly, field, heading, link, matching, role,
    selector, text,
};

/// Every scene, in the order of the day.
pub fn tests(rules: &Rules) -> Vec<Test<'_>> {
    tests![
        rules;
        the_front_desk_books_an_appointment,
        the_front_desk_checks_the_patient_in,
        an_assistant_takes_the_patient_to_a_room_and_the_day_ends_with_checking_out,
        the_clinician_opens_the_chart,
        the_clinician_writes_and_signs_a_note,
        the_clinician_places_an_order,
        the_clinician_reviews_and_signs_a_result,
        the_biller_captures_the_charges_and_submits_the_claim,
        the_biller_works_a_remittance_and_takes_a_payment,
        the_record_of_who_did_what_carries_the_day,
        the_navigation_leads_to_the_clinical_screens,
    ]
}

fn the_front_desk_books_an_appointment(page: &mut Page<'_>, rules: &Rules) -> Result<(), Failure> {
    act(page, "1. Book an appointment", |page| {
        visit(page, "/schedule", "Schedule", rules)?;
        page.press(&button("Find available"))?;
        page.sees(&text("Next open 20-minute slots"))?;
        // When the free times are depends on the clock, so any will do.
        page.press(&button(matching(r"^Book \d\d:\d\d with")).first())?;

        let booking = dialog("Book appointment");
        page.sees(&booking)?;
        page.choose(
            &field("Patient").inside(&booking),
            exactly(practice::TO_BOOK_FOR),
        )?;
        let book = format!("Book {}", practice::GIVEN_NAME);
        page.press(&button(book).inside(&booking))?;
        sees_message(page, "Appointment booked")
    })
}

fn the_front_desk_checks_the_patient_in(page: &mut Page<'_>, rules: &Rules) -> Result<(), Failure> {
    act(page, "2. Check the patient in", |page| {
        visit(page, "/schedule", "Schedule (check-in)", rules)?;
        // Whoever has an appointment that is only booked: nobody else can be checked in.
        let booked = button(matching(", Booked$")).first();
        // "HH:MM to HH:MM, Given Family, Reason, Clinician, Booked"
        let appointment = page.name_of(&booked)?;
        let given = appointment.split(", ").nth(1).unwrap_or_default();
        let given = given.split(' ').next().unwrap_or_default().to_owned();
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
        page.says(&confirmation, matching(given.as_str()))?;
        page.says(&confirmation, matching("Flow Board"))?;
        page.press(&check_in.inside(&confirmation))?;
        sees_message(page, "Checked in")
    })
}

/// Both acts are one test because the board remembers where a patient is for as long as it is open, so
/// this is a real chain: whoever was taken to a room is the one who leaves.
fn an_assistant_takes_the_patient_to_a_room_and_the_day_ends_with_checking_out(
    page: &mut Page<'_>,
    rules: &Rules,
) -> Result<(), Failure> {
    let mut given = String::new();
    act(page, "3. Take the patient to a room", |page| {
        visit(page, "/schedule/flow-board", "Flow board", rules)?;
        // Whoever has arrived and is in no room yet: the board offers this for nobody else.
        let to_a_room = button(matching("^Move .+ to roomed$")).first();
        let name = page.name_of(&to_a_room)?;
        let name = name.trim_start_matches("Move ");
        given = name.trim_end_matches(" to roomed").to_owned();
        page.press(&to_a_room)?;
        sees_message(page, "Roomed")?;

        // The list of rooms carries the whole name.
        let room = role("combobox", matching(format!(r"^Room for {given}\b")));
        page.choose(&room, exactly("Room 1"))?;
        sees_message(page, "Room assigned")
    })?;
    act(page, "12. Check the patient out", |page| {
        page.press(&button(format!("Move {given} to in progress")))?;
        page.press(&button(format!("Move {given} to checked out")))?;
        sees_message(page, "Checked out")
    })
}

fn the_clinician_opens_the_chart(page: &mut Page<'_>, rules: &Rules) -> Result<(), Failure> {
    act(page, "4. Open the patient's chart", |page| {
        visit(page, practice::CHART, "Patient chart", rules)?;
        has_title(page, practice::PATIENT)?;
        page.sees(&role("tab", "Summary"))?;
        // A tab that counts shows that there is a chart, and not only an empty page with a name on it.
        let results = role("tab", matching("^Results"));
        page.press(&results)?;
        page.wait_until("have the results in front", |page| {
            let is_selected = page.attribute_of(&results, "aria-selected")?;
            Ok(is_selected.as_deref() == Some("true"))
        })
    })?;
    act(
        page,
        "4a. A row that is moved keeps the drug it is about",
        |page| {
            page.press(&role("tab", matching("^Medications")))?;
            let table = selector(".or-table__scroll").first();
            let drug = selector(".or-table__row .or-table__td")
                .first()
                .inside(&table);
            let place = page.area_of(&table)?;
            page.sees(&drug)?;

            let length = |page: &mut Page<'_>, name| -> Result<f64, Failure> {
                Ok(page.property_of(&table, name)?.as_f64().unwrap_or_default())
            };
            let hidden = length(page, "scrollWidth")? - length(page, "clientWidth")?;
            // A table that fits says nothing about what happens when it is moved.
            if hidden <= 0.0 {
                return Err(Failure::Found(
                    "the table of medications fits, so nothing moves".into(),
                ));
            }
            page.scroll(&table, hidden, 0.0)?;
            page.wait_until("have moved the table to its end", |page| {
                Ok(length(page, "scrollLeft")? >= hidden - 1.0)
            })?;
            // How wide anything is may change. The name of the drug stays at the edge whatever that is.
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
    rules: &Rules,
) -> Result<(), Failure> {
    act(page, "5. Write and sign a note", |page| {
        visit(page, practice::UNSIGNED_VISIT, "Encounter note", rules)?;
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
        // The banner says it, and so does the signature.
        page.sees(&text("Signed by").first())
    })
}

fn the_clinician_places_an_order(page: &mut Page<'_>, rules: &Rules) -> Result<(), Failure> {
    act(page, "6. Place an order", |page| {
        visit(page, "/orders/new", "New order", rules)?;
        // It starts with the first patient of the alphabet.
        page.choose(&field(exactly("Ordering for")), practice::IN_A_LIST)?;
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
        }

        page.press(&button("Review and sign"))?;
        // The header of the page offers the same and comes first.
        page.press(&button(matching(r"^Sign \d+ order")).last())?;
        let signing = dialog("Sign these orders");
        page.press(&button("Sign and transmit").inside(&signing))?;
        sees_message(page, matching("(?i)order.* signed"))
    })
}

fn the_clinician_reviews_and_signs_a_result(
    page: &mut Page<'_>,
    rules: &Rules,
) -> Result<(), Failure> {
    act(page, "7. Review and sign a result", |page| {
        visit(page, "/results", "Results", rules)?;
        let queue = role("list", "Results to review");
        page.sees(&queue)?;
        // Whatever cannot wait comes first.
        page.says(&any("listitem").first().inside(&queue), "critical")?;

        page.press(&button(format!("Sign {}", practice::RESULT)))?;
        let signing = dialog("Sign this result");
        page.press(&button("Sign result").inside(&signing))?;
        sees_message(page, format!("{} signed", practice::RESULT))
    })
}

fn the_biller_captures_the_charges_and_submits_the_claim(
    page: &mut Page<'_>,
    rules: &Rules,
) -> Result<(), Failure> {
    act(page, "8. Capture the charges", |page| {
        visit(page, "/billing/charges", "Charges", rules)?;
        // One line has no diagnosis that justifies it, and until it has one the visit is not ready.
        let ready = button("Mark ready for billing");
        page.sees_disabled(&ready)?;
        page.press(&button(practice::DIAGNOSIS_FOR_A_CHARGE))?;
        page.sees_enabled(&ready)?;
        page.press(&ready)?;
        let confirmation = role("alertdialog", "Mark ready for billing");
        page.press(&button(exactly("Mark ready")).inside(&confirmation))?;
        sees_message(page, "Visit marked ready")?;
        page.sees(&text("Nothing blocks this visit from billing."))
    })?;
    act(page, "9. Submit the claim", |page| {
        visit(page, "/billing/claims", "Claims", rules)?;
        // Claims are sent together only once a list shows claims in the same state.
        page.press(&button(matching("^Scrubbed")))?;
        // The box somebody sees is drawn around one nobody can point at, so this goes by keyboard.
        page.focus(&role(
            "checkbox",
            format!("Select claim {}", practice::CLAIM),
        ))?;
        page.press_key("Space")?;
        page.press(&button("Submit selected claims"))?;
        sees_message(page, "claim submitted")
    })
}

fn the_biller_works_a_remittance_and_takes_a_payment(
    page: &mut Page<'_>,
    rules: &Rules,
) -> Result<(), Failure> {
    act(page, "10. Work the posted remittance", |page| {
        visit(page, "/billing/remittance", "Remittance", rules)?;
        // Nobody posts a remittance by hand: it arrives from the clearinghouse. What is left to do is
        // to decide about the lines that did not fit.
        page.sees(&heading(practice::REMITTANCE))?;
        page.press(&button(practice::LINE_THAT_DID_NOT_FIT))?;
        sees_message(page, "The line left the exception queue.")
    })?;
    act(page, "11. Take a payment", |page| {
        visit(page, "/billing/payments", "Payments", rules)?;
        // The patient first, because choosing one clears the amount and what it pays for.
        page.choose(&field(exactly("Patient")), practice::IN_A_LIST)?;
        page.fill(&field(exactly("Amount")), "38.00")?;
        page.press(&button("Allocate oldest first"))?;
        page.press(&button("Take payment"))?;
        sees_message(page, matching("taken"))?;
        page.sees(&dialog(matching("^Receipt RCP-")))
    })
}

fn the_record_of_who_did_what_carries_the_day(
    page: &mut Page<'_>,
    rules: &Rules,
) -> Result<(), Failure> {
    act(page, "13. The record of who did what", |page| {
        visit(page, "/admin/audit", "Audit", rules)?;
        let events = role("table", "Audit events");
        page.sees(&events)?;
        for act in ["Note sign", "Order sign", "Claim submit", "Patient read"] {
            page.says(&events, matching(act))?;
        }
        // Somebody who opened a record in an emergency is what is looked for first. With a number in
        // front, because the list to filter by has the word as well.
        page.sees(&text(matching(r"(?i)\d+ breakglass")).first())
    })
}

fn the_navigation_leads_to_the_clinical_screens(
    page: &mut Page<'_>,
    rules: &Rules,
) -> Result<(), Failure> {
    act(page, "Navigation", |page| {
        visit(page, "/schedule", "Schedule (navigation)", rules)?;
        // Below 1024 pixels the navigation is folded away behind a button, and is a dialog while it is
        // open. A test at one width would never get there.
        let menu = button("Menu");
        if page.count(&menu)? > 0 {
            page.press(&menu)?;
        }
        for screen in ["Schedule", "Patients", "Orders", "Billing"] {
            page.sees(&link(screen))?;
        }
        Ok(())
    })
}
