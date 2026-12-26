# `openrunic-clinical-safety`

What to warn a prescriber about before they sign, and what nobody checked.

| Question                                           | Entry point                                         |
| -------------------------------------------------- | --------------------------------------------------- |
| Does this medication match something on the chart? | `screen_against_allergies(&medication, &allergies)` |
| Is the patient already taking this, or its class?  | `screen_for_duplicates(&medication, &current)`      |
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
  "penicillin" in free text has to stop an order for "Penicillin V".
- **Cross-sensitivity.** Both belong to the same class, from a short list of the classes that matter
  most at the point of prescribing. It is a prompt to think and not a substitute for the knowledge
  base above.

How loudly a finding is shown depends on what the chart says about the allergy, and not on how it
was matched. A high-criticality allergy has to be acknowledged; the others are shown. Asking for an
acknowledgement every time teaches people to click through the one that mattered.
