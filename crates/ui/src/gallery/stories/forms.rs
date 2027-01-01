//! [`Checkbox`], [`Input`], [`Radio`], [`Select`], [`Switch`] and [`Textarea`].

use super::{Component, Story};
use maud::html;
use openrunic_ui::{Checkbox, Choice, Icon, Input, InputKind, Radio, Select, Switch, Textarea};

pub fn components() -> Vec<Component> {
    vec![checkbox(), input(), radio(), select(), switch(), textarea()]
}

fn checkbox() -> Component {
    let share = Checkbox {
        label: "Share with my care team",
        name: "share",
        ..Checkbox::default()
    };
    let registry = Checkbox {
        label: "Share with the national registry",
        hint: "Your clinic has not enabled registry sharing.",
        name: "registry",
        disabled: true,
        ..Checkbox::default()
    };
    let team = |label, hint, value, checked| Checkbox {
        label,
        hint,
        name: "teams",
        value,
        checked,
        ..Checkbox::default()
    };
    let group = html! {
        fieldset class="gallery-stack gallery-width-420 gallery-fieldset" {
            legend class="or-h3" { "Who can read this record" }
            (team("Primary care", "Dr. Okafor and the practice nurses.", "primary-care", false))
            (team("Cardiology", "Referred 12 Aug 2026.", "cardiology", true))
            (team("Endocrinology", "Glucose 7.4 mmol/L, above range.", "endocrinology", false))
        }
    };
    let phone = html! {
        div class="gallery-stack gallery-page" {
            p class="or-small gallery-quiet" { "Grant for Testina Patientsson, MRN OR-100482." }
            (Checkbox { hint: "You can revoke this at any time.", checked: true, ..share })
            (Checkbox {
                label: "Include readings from my wearable",
                hint: "Synced every 15 minutes.",
                name: "wearable",
                ..Checkbox::default()
            })
            (registry)
        }
    };
    Component {
        group: "Forms",
        name: "Checkbox",
        about: "Something that is so or is not.",
        stories: vec![
            Story::new("Default", "", html! { (share) }),
            Story::new(
                "Checked",
                "",
                html! { (Checkbox { checked: true, ..share }) },
            ),
            Story::new(
                "With hint",
                "The hint is said after the label.",
                html! {
                    (Checkbox {
                        hint: "You can revoke this at any time. The change is in your audit log.",
                        checked: true,
                        ..share
                    })
                },
            ),
            Story::new(
                "With error",
                "What is wrong stands where the hint was.",
                html! {
                    (Checkbox {
                        label: "The patient has agreed to this",
                        name: "agreed",
                        required: true,
                        error: "Ask the patient, and tick this when they have agreed.",
                        ..Checkbox::default()
                    })
                },
            ),
            Story::new("Disabled", "The hint says why.", html! { (registry) }),
            Story::new(
                "Disabled checked",
                "",
                html! {
                    (Checkbox {
                        label: "Keep an audit log",
                        hint: "Always on. openrunic records every access to your data.",
                        name: "audit",
                        checked: true,
                        disabled: true,
                        ..Checkbox::default()
                    })
                },
            ),
            Story::new(
                "Consent group",
                "Boxes that belong together stand in a fieldset, and its legend asks the question.",
                group,
            ),
            Story::responsive("The whole line can be tapped.", phone),
        ],
    }
}

fn input() -> Component {
    let email = Input {
        label: "Work email",
        name: "email",
        placeholder: "you@clinic.example.org",
        ..Input::default()
    };
    let patient = Input {
        label: "Patient ID",
        name: "patient",
        placeholder: "OR-100482",
        hint: "FHIR Patient resource id.",
        mono: true,
        ..Input::default()
    };
    let systolic = Input {
        label: "Systolic",
        name: "systolic",
        suffix: "mmHg",
        value: "245",
        error: "Enter a value between 70 and 220.",
        ..Input::default()
    };
    let glucose = Input {
        label: "Glucose",
        name: "glucose",
        suffix: "mmol/L",
        value: "7.4",
        ..Input::default()
    };
    let record_number = Input {
        label: "Medical record number",
        name: "record-number",
        mono: true,
        value: "OR-100482",
        disabled: true,
        ..Input::default()
    };
    let text = |label, name, value| Input {
        label,
        name,
        value,
        ..Input::default()
    };
    let of_kind = |label, name, kind, value| Input {
        kind,
        ..text(label, name, value)
    };
    let kinds = html! {
        div class="gallery-stack gallery-width-380" {
            (of_kind("Date of birth", "birth-date", InputKind::Date, "1988-03-04"))
            (of_kind("Time", "time", InputKind::Time, "14:30"))
            (of_kind("Copay in dollars", "copay", InputKind::Number, "25"))
            (of_kind("Email", "kind-email", InputKind::Email, "testina@example.org"))
            (Input {
                autocomplete: "current-password",
                ..of_kind("Password", "password", InputKind::Password, "")
            })
            (Input {
                label_hidden: true,
                icon: Some(Icon::Search),
                placeholder: "Claim number or patient",
                ..of_kind("Search claims", "search", InputKind::Search, "")
            })
        }
    };
    let field_set = html! {
        div class="gallery-stack gallery-width-380" {
            (text("Given name", "given-name", "Testina"))
            (text("Family name", "family-name", "Patientsson"))
            (record_number)
            (Input { hint: "Above range. Last measured 12 Aug 2026.", ..glucose })
        }
    };
    let phone = html! {
        div class="gallery-stack gallery-page" {
            p class="or-small gallery-quiet" { "Request a record from Dr. Okafor." }
            (Input { icon: Some(Icon::Mail), ..email })
            (patient)
            (systolic)
        }
    };
    Component {
        group: "Forms",
        name: "Input",
        about: "One line that somebody types.",
        stories: vec![
            Story::new(
                "Default",
                "The placeholder shows the format and is gone once somebody types.",
                html! { (email) },
            ),
            Story::new(
                "With icon",
                "",
                html! {
                    (Input { icon: Some(Icon::Mail), value: "okafor@clinic.example.org", ..email })
                },
            ),
            Story::new(
                "With hint",
                "The hint is said after the label.",
                html! { (patient) },
            ),
            Story::new(
                "With error",
                "First the fact and then what to do, where the hint was.",
                html! { (Input { hint: "Measured sitting, right arm.", ..systolic }) },
            ),
            Story::new(
                "With suffix",
                "So that the value itself stays a number.",
                html! { (Input { placeholder: "0.0", ..glucose }) },
            ),
            Story::new(
                "Mono",
                "A code, in which every character counts.",
                html! {
                    (Input {
                        label: "Observation",
                        name: "observation",
                        mono: true,
                        value: "Observation/8867-4",
                        hint: "Recorded 12 Aug 2026.",
                        ..Input::default()
                    })
                },
            ),
            Story::new(
                "Disabled",
                "The hint says why.",
                html! {
                    (Input {
                        hint: "Issued by the clinic; you cannot change it here.",
                        ..record_number
                    })
                },
            ),
            Story::new(
                "Read only",
                "It can be read, copied and sent, and not changed.",
                html! {
                    (Input {
                        label: "Address of this installation",
                        name: "address",
                        value: "https://ehr.example.org",
                        read_only: true,
                        ..Input::default()
                    })
                },
            ),
            Story::new(
                "Kinds",
                "The browser brings the keyboard and the picker. A password is never written back.",
                kinds,
            ),
            Story::new("Field set", "", field_set),
            Story::responsive(
                "44 pixels high, and 16 pixels for the text, so that a phone does not zoom in.",
                phone,
            ),
        ],
    }
}

fn radio() -> Component {
    let metric = Radio {
        label: "Metric (mmol/L)",
        name: "units",
        value: "metric",
        ..Radio::default()
    };
    let choice = |name, value, label, hint, checked| Radio {
        name,
        value,
        label,
        hint,
        checked,
        ..Radio::default()
    };
    let units = html! {
        fieldset class="gallery-stack gallery-width-420 gallery-fieldset" {
            legend class="or-h3" { "Units" }
            (choice("units", "metric", metric.label, "7.4 mmol/L - Above range.", true))
            (choice("units", "us", "US (mg/dL)", "133 mg/dL - Above range.", false))
        }
    };
    let formats = html! {
        fieldset class="gallery-stack gallery-width-420 gallery-fieldset" {
            legend class="or-h3" { "Export format" }
            (choice(
                "format",
                "ndjson",
                "FHIR NDJSON",
                "One resource per line. The portable option.",
                true,
            ))
            (choice("format", "json", "FHIR Bundle (JSON)", "A single Bundle resource.", false))
            (choice(
                "format",
                "pdf",
                "Printable summary (PDF)",
                "Readable, but not machine-portable.",
                false,
            ))
        }
    };
    let phone = html! {
        div class="gallery-stack gallery-page" {
            p class="or-small gallery-quiet" {
                "Reading units for Testina Patientsson, MRN OR-100482."
            }
            (choice("units-mobile", "metric", metric.label, "", true))
            (choice("units-mobile", "us", "US (mg/dL)", "", false))
            (choice(
                "units-mobile",
                "raw",
                "Source units",
                "Whatever the sending clinic recorded.",
                false,
            ))
        }
    };
    Component {
        group: "Forms",
        name: "Radio",
        about: "One of two to five things that exclude each other.",
        stories: vec![
            Story::new("Default", "", html! { (metric) }),
            Story::new(
                "Selected",
                "",
                html! { (Radio { checked: true, ..metric }) },
            ),
            Story::new(
                "With hint",
                "The hint is said after the label.",
                html! {
                    (Radio {
                        hint: "Applies to every reading, including imported ones.",
                        checked: true,
                        ..metric
                    })
                },
            ),
            Story::new(
                "Disabled",
                "The hint says why.",
                html! {
                    (Radio {
                        label: "Imperial (mg/dL)",
                        hint: "Not available for this record source.",
                        value: "imperial",
                        disabled: true,
                        ..metric
                    })
                },
            ),
            Story::new(
                "Group",
                "The same name for all, and a legend that asks the question.",
                units,
            ),
            Story::new(
                "Export format",
                "The arrow keys move between them.",
                formats,
            ),
            Story::responsive("The whole line can be tapped.", phone),
        ],
    }
}

fn choices(labels: &[&'static str]) -> Vec<Choice<'static>> {
    let choice = |label: &&'static str| Choice::new(*label, *label);
    labels.iter().map(choice).collect()
}

fn select() -> Component {
    let care_team = || Select {
        label: "Care team",
        name: "care-team",
        options: choices(&["Primary care", "Cardiology", "Endocrinology"]),
        ..Select::default()
    };
    let range = || Select {
        label: "Range",
        name: "range",
        options: choices(&["Last 7 days", "Last 30 days", "Last 12 months"]),
        ..Select::default()
    };
    let field_set = html! {
        div class="gallery-stack gallery-width-380" {
            (Select { value: "Cardiology", ..care_team() })
            (Select {
                label: "Clinician",
                name: "clinician",
                options: choices(&["Dr. Okafor", "Dr. Lindqvist", "Dr. Adeyemi"]),
                hint: "Named on Testina Patientsson's grant.",
                ..Select::default()
            })
            (range())
        }
    };
    let phone = html! {
        div class="gallery-stack gallery-page" {
            p class="or-small gallery-quiet" {
                "Filter the record list for Testina Patientsson, MRN OR-100482."
            }
            (care_team())
            (Select {
                value: "Last 30 days",
                hint: "Records outside the range stay in the audit log.",
                ..range()
            })
        }
    };
    Component {
        group: "Forms",
        name: "Select",
        about: "One of a list that is known.",
        stories: vec![
            Story::new(
                "Default",
                "The menu is the one of the browser.",
                html! { (care_team()) },
            ),
            Story::new(
                "With hint",
                "The hint is said after the label.",
                html! {
                    (Select {
                        hint: "Only this team sees the record. You can revoke access at any time.",
                        ..care_team()
                    })
                },
            ),
            Story::new(
                "With error",
                "What is wrong stands where the hint was.",
                html! {
                    (Select {
                        label: "Reason for the visit",
                        name: "visit-reason",
                        options: vec![
                            Choice::new("", "Choose one"),
                            Choice::new("follow-up", "Follow-up"),
                            Choice::new("new", "New complaint"),
                        ],
                        required: true,
                        error: "Choose why the patient comes.",
                        ..Select::default()
                    })
                },
            ),
            Story::new(
                "Value label pairs",
                "What is sent and what is read are two things.",
                html! {
                    (Select {
                        label: "Units",
                        name: "units",
                        value: "mmol-l",
                        hint: "Applies to every glucose reading.",
                        options: vec![
                            Choice::new("mmol-l", "Metric (mmol/L)"),
                            Choice::new("mg-dl", "US (mg/dL)"),
                        ],
                        ..Select::default()
                    })
                },
            ),
            Story::new(
                "Disabled",
                "The hint says why.",
                html! {
                    (Select {
                        label: "Source",
                        name: "source",
                        value: "Clinic upload",
                        options: choices(&["Clinic upload", "Wearable", "Self-reported"]),
                        hint: "Set by the clinic that sent the record.",
                        disabled: true,
                        ..Select::default()
                    })
                },
            ),
            Story::new("Field set", "", field_set),
            Story::responsive(
                "44 pixels high, and 16 pixels for the text, so that a phone does not zoom in.",
                phone,
            ),
        ],
    }
}

fn switch() -> Component {
    let sync = Switch {
        label: "Sync with wearable",
        hint: "Every 15 minutes.",
        name: "sync",
        ..Switch::default()
    };
    let alerts = Switch {
        label: "Out-of-range alerts",
        hint: "Notify me when a reading leaves the reference range.",
        name: "alerts",
        ..Switch::default()
    };
    let audit = Switch {
        label: "Keep an audit log",
        hint: "Always on. openrunic records every access to your data.",
        name: "audit",
        checked: true,
        disabled: true,
        ..Switch::default()
    };
    let phone = html! {
        div class="gallery-stack gallery-gap-5 gallery-page" {
            p class="or-small gallery-quiet" { "Settings for Testina Patientsson, MRN OR-100482." }
            (Switch { checked: true, ..sync })
            (Switch {
                hint: "Last triggered by glucose 7.4 mmol/L, above range, on 12 Aug 2026.",
                ..alerts
            })
            (Switch {
                label: "Share with Dr. Okafor",
                hint: "Revoking access takes effect immediately.",
                name: "share",
                checked: true,
                ..Switch::default()
            })
        }
    };
    Component {
        group: "Forms",
        name: "Switch",
        about: "Something that is on or off.",
        stories: vec![
            Story::new("Default", "", html! { (sync) }),
            Story::new("On", "", html! { (Switch { checked: true, ..sync }) }),
            Story::new(
                "Without hint",
                "",
                html! { (Switch { checked: true, hint: "", ..sync }) },
            ),
            Story::new(
                "Disabled",
                "The hint says why.",
                html! {
                    (Switch {
                        label: "Share with the national registry",
                        hint: "Your clinic has not enabled registry sharing.",
                        name: "registry",
                        disabled: true,
                        ..Switch::default()
                    })
                },
            ),
            Story::new("Disabled on", "", html! { (audit) }),
            Story::new(
                "Interactive",
                "A press on the words flips it as well.",
                html! {
                    div class="gallery-stack gallery-gap-5 gallery-width-420" {
                        (Switch { checked: true, ..sync }) (alerts) (audit)
                    }
                },
            ),
            Story::responsive("It looks the same and can be tapped 44 pixels high.", phone),
        ],
    }
}

fn textarea() -> Component {
    let note = Textarea {
        label: "Visit note",
        name: "note",
        placeholder: "What happened, and what happens next.",
        ..Textarea::default()
    };
    let reason = Textarea {
        label: "Reason for visit",
        name: "reason",
        max_length: Some(140),
        value: "Chest pain on exertion. Glucose 7.4 mmol/L at triage.",
        ..Textarea::default()
    };
    let growing = Textarea {
        label: "Visit note",
        name: "growing",
        grows: true,
        hint: "Grows as you write.",
        ..Textarea::default()
    };
    let summary = Textarea {
        label: "Discharge summary",
        name: "summary",
        disabled: true,
        ..Textarea::default()
    };
    let story = "Testina Patientsson, OR-100482. Chest pain on exertion for three days, settling within \
                 minutes at rest. No radiation, no breathlessness. Glucose 7.4 mmol/L. Plan: ECG today, \
                 review with Dr. Amara Okafor on Thursday.";
    let payload = "{\n  \"resourceType\": \"Observation\",\n  \"code\": \"8867-4\",\n  \
                   \"subject\": \"Patient/OR-100482\"\n}";
    let field_set = html! {
        div class="gallery-stack gallery-width-520" {
            (Textarea { value: "Chest pain on exertion.", ..reason })
            (Textarea { rows: 5, ..growing })
            (Textarea { value: "Signed off 12 Aug 2026.", ..summary })
        }
    };
    let phone = html! {
        div class="gallery-stack gallery-page" {
            p class="or-small gallery-quiet" {
                "Testina Patientsson, OR-100482. Seen by Dr. Amara Okafor."
            }
            (reason)
            (growing)
            (Textarea {
                label: "Allergies",
                name: "allergies",
                error: "Add a reason for the visit before saving.",
                ..Textarea::default()
            })
        }
    };
    let full = Textarea {
        max_length: Some(20),
        value: "Chest pain on effort",
        ..reason
    };
    Component {
        group: "Forms",
        name: "Textarea",
        about: "Several lines that somebody types.",
        stories: vec![
            Story::new("Default", "", html! { (note) }),
            Story::new(
                "With hint",
                "The hint is said after the label.",
                html! {
                    (Textarea {
                        hint: "Seen by Dr. Amara Okafor. Visible to the care team.",
                        value: "Testina Patientsson reports chest pain on exertion, settling at rest.",
                        ..note
                    })
                },
            ),
            Story::new(
                "With error",
                "First the fact and then what to do, where the hint was.",
                html! {
                    (Textarea {
                        hint: "Seen by Dr. Amara Okafor.",
                        error: "Add a reason for the visit before saving.",
                        ..note
                    })
                },
            ),
            Story::new(
                "With counter",
                "Only where there is a limit. It is said once, with the hint.",
                html! { (Textarea { hint: "One or two sentences.", ..reason }) },
            ),
            Story::new(
                "At the limit",
                "The number turns red beside a field that takes no more.",
                html! { (full) },
            ),
            Story::new(
                "Auto grow",
                "Every line stays in view, and it never gets lower than it starts.",
                html! { (Textarea { rows: 2, value: story, hint: "", ..growing }) },
            ),
            Story::new(
                "Mono",
                "Something in which every character counts.",
                html! {
                    (Textarea {
                        label: "Observation payload",
                        name: "payload",
                        mono: true,
                        rows: 5,
                        value: payload,
                        hint: "Recorded 12 Aug 2026.",
                        ..Textarea::default()
                    })
                },
            ),
            Story::new(
                "Disabled",
                "The hint says why.",
                html! {
                    (Textarea {
                        value: "Signed off 12 Aug 2026 by Dr. Amara Okafor.",
                        hint: "Signed notes cannot be edited here.",
                        ..summary
                    })
                },
            ),
            Story::new("Field set", "", field_set),
            Story::responsive(
                "At least 44 pixels high, and 16 pixels for the text, so that a phone does not zoom in.",
                phone,
            ),
        ],
    }
}
