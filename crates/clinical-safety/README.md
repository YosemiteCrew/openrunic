# `openrunic-clinical-safety`

What to warn a prescriber about before they sign, and what nobody checked.

| Question                                           | Entry point                                         |
| -------------------------------------------------- | --------------------------------------------------- |
| Does this medication match something on the chart? | `screen_against_allergies(&medication, &allergies)` |
| Is the patient already taking this, or its class?  | `screen_for_duplicates(&medication, &current)`      |
| Are two entries about one medicine?                | `is_same_medicine(one, other)`                      |
| Which checks does this installation not carry out? | `MedicationSafetyPort::missing_capabilities`        |

Pure and IO-free. The chart is passed in and the findings come back; reading the one and showing the
other belong to the API.

## A check that did not run is not a check that passed

A list of findings with nothing in it reads as "safe". It means "nothing found by the checks that
ran", and the difference is a patient. So a screening engine declares its `SafetyCapability` values,
and `missing_capabilities` names the rest, for the screen to show beside the result.

`BuiltInSafety` checks recorded allergies and duplicate therapy. It does not check interactions
between drugs, dose ranges or pregnancy: those need a licensed drug knowledge base, and this project
does not redistribute one. A practice that holds a licence supplies its own engine by implementing
`MedicationSafetyPort`, and everything downstream stays the same.

## Three ways to match, and they are not equal

- **Code.** The recorded substance and the ordered medication carry the same RxNorm code.
- **Name.** One name contains the other, ignoring case. This over-warns by design: a chart that says
  "penicillin" in free text has to raise a warning on an order for "Penicillin V".
- **Cross-sensitivity.** Both belong to the same class, from a short list of the classes that matter
  most at the point of prescribing. A chart that only names the class, such as "NSAIDs", counts for
  every medicine that the list knows of it: five NSAIDs, five opioids and three macrolides by their
  names, and penicillins, cephalosporins, sulfonamides and quinolones by a part of the name. Another
  one, such as meloxicam, is not found, and the page that shows the answer says so. This is a prompt to
  think and not a substitute for the knowledge base above.

One word is handled on its own. "Sulfate" begins with "sulfa", and it is a salt rather than a
sulfonamide, so a sulfa allergy says nothing about ferrous sulfate. People mix the two up, though,
and so do charts. An allergy to any sulfate still warns about a sulfonamide, and one to "sulfates",
without saying of what, warns about both.

How loudly an allergy is shown depends on what the chart says about it, and not on how it was
matched: a high-criticality one has to be acknowledged, the others are shown. A duplicate has to be
acknowledged when it is the same medicine, and is only shown when it is another of its class,
because that is often the plan. Asking for an acknowledgement every time teaches people to click
through the one that mattered.
