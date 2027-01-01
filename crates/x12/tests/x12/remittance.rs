//! Money and reason codes, in that order of stubbornness. Every fixture's arithmetic closes: charged
//! minus adjustments equals paid. Asserting that rather than just the field values is what catches an
//! off-by-one in CAS stacking, which is otherwise invisible until a patient is under-billed.

use openrunic_x12::remittance::{
    Claim, Financials, Party, ProviderAdjustment, QualifiedAmount, QualifiedDate, Remittance,
    RemittanceLine, ServiceLine, Trace, decode,
};
use openrunic_x12::{Adjustment, Cents, Error};

use crate::inputs::adjustment;
use crate::{Outcome, day, edit, error_of, fixture, invalid, kind_of, refused, resize, sum};

fn party(name: &str, qualifier: &str, identifier: &str) -> Party {
    Party {
        name: name.into(),
        identifier_qualifier: Some(qualifier.into()),
        identifier: Some(identifier.into()),
    }
}

fn on(qualifier: &str, date: &str) -> QualifiedDate {
    QualifiedDate {
        qualifier: qualifier.into(),
        date: day(date),
    }
}

fn some(text: &str) -> Option<String> {
    Some(text.into())
}

/// Every service line in the advice, in order.
fn lines(remittance: &Remittance) -> Vec<&ServiceLine> {
    let claims = remittance.claims.iter();
    claims.flat_map(|claim| &claim.lines).collect()
}

fn adjusted(adjustments: &[Adjustment]) -> Cents {
    sum(adjustments
        .iter()
        .flat_map(|adjustment| &adjustment.details)
        .map(|detail| detail.amount))
}

#[test]
fn reads_a_clean_payment_whole() -> Outcome {
    let remittance = decode(&fixture("835-full-payment"))?;

    assert_eq!(
        remittance.financials,
        Financials {
            transaction_handling_code: "I".into(),
            total_paid: 25_012,
            credit_debit_flag: "C".into(),
            payment_method: "ACH".into(),
            effective_date: Some(day("2026-03-30")),
        }
    );
    assert_eq!(
        remittance.trace,
        Trace {
            trace_number: "EFT20260330001".into(),
            payer_identifier: "1861234567".into(),
        }
    );
    assert_eq!(remittance.production_date, Some(day("2026-03-30")));
    assert_eq!(
        remittance.payer,
        party("NORTHWIND MUTUAL HEALTH", "XV", "NWMH1")
    );
    assert_eq!(
        remittance.payee,
        party("CEDAR HOLLOW FAMILY PRACTICE", "XX", "1902874651")
    );
    assert_eq!(remittance.control_numbers.interchange, "000200001");
    assert_eq!(remittance.control_numbers.group, "1");
    assert_eq!(remittance.control_numbers.transaction, "0001");
    assert!(remittance.provider_adjustments.is_empty());
    assert_eq!(
        remittance.claims,
        [Claim {
            patient_control_number: "CLM00000002".into(),
            status_code: "1".into(),
            charged: 30_300,
            paid: 25_012,
            patient_responsibility: 2_000,
            filing_indicator_code: some("CI"),
            payer_control_number: some("NWMH20260330001"),
            facility_code: some("11"),
            frequency_code: some("1"),
            patient: Some(party("PATIENTSSON, TESTINA", "MI", "NWMH445566")),
            corrected_patient: None,
            adjustments: vec![],
            amounts: vec![QualifiedAmount {
                qualifier: "AU".into(),
                amount: 27_012,
            }],
            dates: vec![on("232", "2026-03-12"), on("233", "2026-03-14")],
            lines: vec![
                ServiceLine {
                    sequence: 1,
                    procedure_code: "99214".into(),
                    modifiers: vec!["25".into()],
                    charged: 21_400,
                    paid: 16_120,
                    revenue_code: None,
                    units: Some(1.0),
                    allowed: Some(18_120),
                    service_date: Some(day("2026-03-12")),
                    line_control_number: some("LN00000011"),
                    adjustments: vec![
                        adjustment("CO", &[("45", 3_280)]),
                        adjustment("PR", &[("2", 2_000)]),
                    ],
                    remark_codes: vec![],
                },
                ServiceLine {
                    sequence: 2,
                    procedure_code: "20610".into(),
                    modifiers: vec!["RT".into(), "59".into()],
                    charged: 8_900,
                    paid: 8_892,
                    revenue_code: None,
                    units: None,
                    allowed: Some(8_892),
                    service_date: Some(day("2026-03-12")),
                    line_control_number: some("LN00000012"),
                    adjustments: vec![adjustment("CO", &[("45", 8)])],
                    remark_codes: vec![],
                },
            ],
        }]
    );
    Ok(())
}

#[test]
fn closes_the_arithmetic_on_every_line_of_every_advice() -> Outcome {
    for name in [
        "835-full-payment",
        "835-partial-payment",
        "835-denial",
        "835-reversal",
        "835-stacked-adjustments",
        "835-secondary-payer",
    ] {
        let remittance = decode(&fixture(name))?;
        for line in lines(&remittance) {
            assert_eq!(
                line.charged - adjusted(&line.adjustments),
                line.paid,
                "{name}"
            );
        }
    }
    Ok(())
}

/// Reading only the first triplet is the classic ERA bug: the patient never gets billed.
#[test]
fn reads_every_triplet_of_a_stacked_segment() -> Outcome {
    let partial = decode(&fixture("835-partial-payment"))?;
    let adjustments: Vec<_> = lines(&partial)
        .into_iter()
        .flat_map(|line| line.adjustments.clone())
        .collect();
    assert_eq!(
        adjustments,
        [
            adjustment("PR", &[("1", 2_500), ("2", 1_650)]),
            adjustment("CO", &[("45", 3_250)]),
        ]
    );

    let widest = decode(&fixture("835-stacked-adjustments"))?;
    assert_eq!(
        lines(&widest).first().map(|line| line.adjustments.clone()),
        Some(vec![adjustment(
            "CO",
            &[
                ("45", 5_000),
                ("59", 600),
                ("253", 100),
                ("96", 300),
                ("97", 200),
                ("16", 2_000),
            ]
        )])
    );
    Ok(())
}

#[test]
fn keeps_claim_level_and_line_level_adjustments_apart() -> Outcome {
    let denial = decode(&fixture("835-denial"))?;

    for claim in &denial.claims {
        assert_eq!(claim.status_code, "4");
        assert_eq!(claim.paid, 0);
        assert_eq!(claim.adjustments.len(), 1);
    }
    let lines = lines(&denial);
    assert_eq!(lines.len(), 1);
    for line in lines {
        assert_eq!(line.adjustments.len(), 1);
        assert_eq!(line.remark_codes, ["N19", "M80"]);
    }
    Ok(())
}

/// Stripping the sign would reverse the direction of money.
#[test]
fn keeps_every_amount_of_a_reversal_signed() -> Outcome {
    let remittance = decode(&fixture("835-reversal"))?;
    let claims: Vec<_> = remittance
        .claims
        .iter()
        .map(|claim| (claim.status_code.as_str(), claim.charged, claim.paid))
        .collect();

    assert_eq!(claims, [("22", -14_800, -7_400), ("1", 14_800, 10_600)]);
    let responsibility = remittance
        .claims
        .first()
        .map(|claim| claim.patient_responsibility);
    assert_eq!(responsibility, Some(-4_150));
    let first = lines(&remittance)
        .first()
        .map(|line| (line.units, line.adjustments.clone()));
    let (units, adjustments) = first.unwrap_or_default();
    assert_eq!(units, Some(-1.0));
    assert!(adjustments.contains(&adjustment("CO", &[("45", -3_250)])));
    Ok(())
}

/// Without these an ERA posts to the cent and the bank balance still disagrees.
#[test]
fn reconciles_the_deposit_with_the_provider_adjustments() -> Outcome {
    let remittance = decode(&fixture("835-reversal"))?;
    let provider = |reason: &str, reference: &str, amount| ProviderAdjustment {
        provider_identifier: "1902874651".into(),
        fiscal_period_date: Some(day("2026-12-31")),
        reason_code: reason.into(),
        reference_identifier: some(reference),
        amount,
    };

    assert_eq!(
        remittance.provider_adjustments,
        [
            provider("WO", "NWMH20260330002", 1_200),
            provider("L6", "INTEREST", -45),
        ]
    );
    let claims = sum(remittance.claims.iter().map(|claim| claim.paid));
    let withheld = sum(remittance
        .provider_adjustments
        .iter()
        .map(|found| found.amount));
    assert_eq!(claims - withheld, remittance.financials.total_paid);
    Ok(())
}

/// PLB closes the last claim, so what follows it is not about that claim.
#[test]
fn attaches_nothing_to_a_claim_after_the_provider_level() -> Outcome {
    let base = fixture("835-reversal");
    let before = decode(&base)?;
    let trailing = resize(&base, "~SE*", "~AMT*AU*5~DTM*232*20260101~REF*6R*STRAY~SE*");

    assert_eq!(decode(&trailing)?, before);
    let adjusted = resize(&base, "~SE*", "~CAS*CO*45*1~SE*");
    assert_eq!(kind_of(decode(&adjusted)), "unexpected_segment");
    Ok(())
}

#[test]
fn reads_a_secondary_payer_and_its_cheque() -> Outcome {
    let remittance = decode(&fixture("835-secondary-payer"))?;

    assert_eq!(remittance.financials.payment_method, "CHK");
    assert_eq!(remittance.trace.trace_number, "CHK0000044821");
    // The first payer's adjudication arrives as `OA`, not as a write-off.
    let adjustments: Vec<_> = lines(&remittance)
        .into_iter()
        .map(|line| line.adjustments.first().cloned())
        .collect();
    assert_eq!(adjustments, [Some(adjustment("OA", &[("23", 12_490)]))]);
    Ok(())
}

#[test]
fn reads_a_corrected_name_beside_the_patient_and_an_adjustment_quantity() -> Outcome {
    let base = fixture("835-full-payment");
    let patient = "NM1*QC*1*PATIENTSSON*TESTINA*R***MI*NWMH445566~";
    let corrected = resize(&base, patient, &format!("{patient}NM1*74*1*PATIENTSSON~"));
    let names: Vec<_> = decode(&corrected)?
        .claims
        .into_iter()
        .map(|claim| (claim.patient, claim.corrected_patient))
        .map(|(patient, corrected)| (patient.map(|p| p.name), corrected.map(|p| p.name)))
        .collect();
    assert_eq!(names, [(some("PATIENTSSON, TESTINA"), some("PATIENTSSON"))]);

    let stacked = "CAS*CO*45*30*2*59*2.80*3~";
    let counted = decode(&edit(&base, "CAS*CO*45*32.80~", stacked))?;
    let quantities: Vec<_> = lines(&counted)
        .into_iter()
        .flat_map(|line| &line.adjustments)
        .flat_map(|adjustment| &adjustment.details)
        .map(|detail| (detail.amount, detail.quantity))
        .collect();
    assert_eq!(
        quantities,
        [
            (3_000, Some(2.0)),
            (280, Some(3.0)),
            (2_000, None),
            (8, None)
        ]
    );
    Ok(())
}

/// A payer may date or price a line in ways nothing here has a use for.
#[test]
fn takes_only_the_service_date_and_the_allowed_amount_from_a_line() -> Outcome {
    let base = fixture("835-full-payment");
    let line = "AMT*B6*181.20~";
    let other = format!("{line}DTM*151*20260101~AMT*T*9~REF*LU*11~LQ*RX*1~");

    assert_eq!(decode(&resize(&base, line, &other))?, decode(&base)?);
    Ok(())
}

/// A service that ran over several days is dated by a start and an end instead of by one day.
#[test]
fn dates_a_service_of_several_days_by_its_first() -> Outcome {
    let several = resize(
        &fixture("835-full-payment"),
        "DTM*472*20260312~",
        "DTM*150*20260311~DTM*151*20260313~",
    );
    let rows = decode(&several)?.lines();
    assert_eq!(
        rows.first().map(|row| row.service_date),
        Some(Some(day("2026-03-11")))
    );
    Ok(())
}

#[test]
fn projects_one_row_per_service_line() -> Outcome {
    let rows = decode(&fixture("835-full-payment"))?.lines();

    assert_eq!(
        rows.iter().map(|row| row.sequence).collect::<Vec<_>>(),
        [1, 2]
    );
    assert_eq!(
        rows.first(),
        Some(&RemittanceLine {
            sequence: 1,
            payer_control_number: some("NWMH20260330001"),
            patient_control_number: "CLM00000002".into(),
            code: some("99214"),
            charged: 21_400,
            allowed: 18_120,
            paid: 16_120,
            patient_responsibility: 2_000,
            adjustment_group_code: some("CO"),
            adjustment_reason_code: some("45"),
            remark_codes: vec![],
            service_date: Some(day("2026-03-12")),
            line_control_number: some("LN00000011"),
        })
    );
    // The claim owes 20 dollars; its second line owes none of it.
    let owed: Vec<_> = rows.iter().map(|row| row.patient_responsibility).collect();
    assert_eq!(owed, [2_000, 0]);
    let denied = decode(&fixture("835-denial"))?.lines();
    let remarks: Vec<_> = denied
        .iter()
        .map(|row| row.remark_codes.join(" "))
        .collect();
    assert_eq!(remarks, ["N19 M80"]);
    Ok(())
}

/// Dropping a claim answered without service lines would leave it looking unanswered forever.
#[test]
fn numbers_rows_across_claims_and_keeps_one_without_service_lines() -> Outcome {
    let rows = decode(&fixture("835-stacked-adjustments"))?.lines();
    let numbered: Vec<_> = rows
        .iter()
        .map(|row| (row.sequence, row.patient_control_number.as_str()))
        .collect();
    assert_eq!(
        numbered,
        [(1, "CLM00000002"), (2, "CLM00000003"), (3, "CLM00000006")]
    );
    assert_eq!(
        rows.last(),
        Some(&RemittanceLine {
            sequence: 3,
            payer_control_number: some("NWMH20260330013"),
            patient_control_number: "CLM00000006".into(),
            code: None,
            charged: 9_800,
            allowed: 0,
            paid: 0,
            patient_responsibility: 0,
            adjustment_group_code: some("CO"),
            adjustment_reason_code: some("29"),
            remark_codes: vec![],
            service_date: None,
            line_control_number: None,
        })
    );
    Ok(())
}

#[test]
fn takes_a_claim_level_allowed_amount_when_the_payer_reports_one() -> Outcome {
    let mut remittance = decode(&fixture("835-full-payment"))?;
    let allowed = |remittance: &Remittance| -> Vec<Cents> {
        remittance.lines().iter().map(|row| row.allowed).collect()
    };
    let amount = |qualifier: &str, amount| QualifiedAmount {
        qualifier: qualifier.into(),
        amount,
    };
    for claim in &mut remittance.claims {
        claim.lines.clear();
        claim.amounts = vec![amount("I", 5), amount("AU", 26_500)];
    }
    assert_eq!(allowed(&remittance), [26_500]);

    // Without one, what was paid and what the patient owes is what was allowed.
    for claim in &mut remittance.claims {
        claim.amounts.clear();
        claim.patient_responsibility = 1_000;
    }
    assert_eq!(allowed(&remittance), [26_012]);
    Ok(())
}

/// Wrapped around, a sum that does not fit would turn money owed into money due.
#[test]
fn stops_at_the_largest_amount_there_is() -> Outcome {
    let base = fixture("835-full-payment");
    let largest = "92233720368547758.07";
    let allowed = |remittance: &Remittance| -> Vec<Cents> {
        let rows = remittance.lines();
        rows.iter().map(|row| row.allowed).collect()
    };

    // A line without an allowed amount: what was charged, less every write-off.
    let raw = edit(&base, "AMT*B6*181.20~", "AMT*T*181.20~");
    let raw = edit(
        &raw,
        "CAS*CO*45*32.80~",
        &format!("CAS*CO*45*{largest}*1*96*{largest}~"),
    );
    let raw = edit(&raw, "*214*161.20*", &format!("*-{largest}*161.20*"));
    assert_eq!(allowed(&decode(&raw)?), [Cents::MIN, 8_892]);

    // A claim without lines or an allowed amount: what was paid and what the patient owes.
    let mut remittance = decode(&edit(
        &base,
        "*303*250.12*20*",
        &format!("*303*{largest}*{largest}*"),
    ))?;
    for claim in &mut remittance.claims {
        claim.lines.clear();
        claim.amounts.clear();
    }
    assert_eq!(allowed(&remittance), [Cents::MAX]);
    Ok(())
}

/// A payer's file must not cost more than its length to turn into rows.
#[test]
fn projects_a_long_claim_in_linear_time() -> Outcome {
    const MANY: usize = 20_000;
    let mut remittance = decode(&fixture("835-full-payment"))?;
    for claim in &mut remittance.claims {
        claim.amounts = claim.amounts.iter().cycle().take(MANY).cloned().collect();
        claim.lines = claim.lines.iter().cycle().take(MANY).cloned().collect();
        for amount in &mut claim.amounts {
            amount.qualifier = "ZZ".into();
        }
    }

    let started = std::time::Instant::now();
    assert_eq!(remittance.lines().len(), MANY);
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
    Ok(())
}

/// Picking the first would usually surface a one-cent rounding adjustment ahead of a full denial.
#[test]
fn leads_with_the_adjustment_that_explains_most_of_the_difference() -> Outcome {
    let mut remittance = decode(&fixture("835-partial-payment"))?;
    let headline = |remittance: &Remittance| {
        let row = remittance.lines().into_iter().next();
        row.map(|row| (row.adjustment_group_code, row.adjustment_reason_code))
    };
    assert_eq!(headline(&remittance), Some((some("CO"), some("45"))));
    let owed: Vec<_> = remittance
        .lines()
        .iter()
        .map(|row| row.patient_responsibility)
        .collect();
    assert_eq!(owed, [4_150]);

    let mut give = |adjustments: Vec<Adjustment>| {
        for line in remittance
            .claims
            .iter_mut()
            .flat_map(|claim| &mut claim.lines)
        {
            line.adjustments.clone_from(&adjustments);
        }
        headline(&remittance)
    };
    // Size, not sign; and the first of two the same size.
    assert_eq!(
        give(vec![
            adjustment("CO", &[("1", 5), ("2", -9)]),
            adjustment("OA", &[("3", 9)])
        ]),
        Some((some("CO"), some("2")))
    );
    assert_eq!(give(vec![]), Some((None, None)));
    Ok(())
}

#[test]
fn derives_the_allowed_amount_when_the_payer_sent_none() -> Outcome {
    let figures = |name| -> Result<Vec<(Cents, Cents, Cents)>, Error> {
        let rows = decode(&fixture(name))?.lines();
        let figures = |row: RemittanceLine| (row.allowed, row.paid, row.patient_responsibility);
        Ok(rows.into_iter().map(figures).collect())
    };

    assert_eq!(figures("835-denial")?, [(0, 0, 0)]);
    assert_eq!(figures("835-secondary-payer")?, [(11_550, 2_310, 0)]);
    // 148 charged, 62 written off, 20 to the patient.
    assert_eq!(
        figures("835-stacked-adjustments")?.get(1),
        Some(&(8_600, 6_600, 2_000))
    );
    Ok(())
}

#[test]
fn refuses_a_document_that_is_not_a_reconciled_835() {
    assert_eq!(
        kind_of(decode(&fixture("999-accepted"))),
        "unsupported_transaction"
    );
    assert_eq!(
        kind_of(decode(&fixture("malformed-se-count"))),
        "count_mismatch"
    );
}

#[test]
fn names_the_element_it_could_not_read() {
    let base = fixture("835-full-payment");
    for (from, to, expected) in [
        ("BPR*I*250.12*", "BPR*I*LOTS*", refused("BPR", 2, "LOTS")),
        ("BPR*I*250.12*", "BPR*I**", refused("BPR", 2, "")),
        ("*20260330~TRN", "*2026~TRN", refused("BPR", 16, "2026")),
        (
            "DTM*405*20260330~",
            "DTM*405*NOPE~",
            refused("DTM", 2, "NOPE"),
        ),
        ("*303*250.12*", "*NONE*250.12*", refused("CLP", 3, "NONE")),
        (
            "*303*250.12*20*",
            "*303*NONE*20*",
            refused("CLP", 4, "NONE"),
        ),
        (
            "*303*250.12*20*",
            "*303*250.12*NONE*",
            refused("CLP", 5, "NONE"),
        ),
        (
            "DTM*232*20260312~",
            "DTM*232*NOPE~",
            refused("DTM", 2, "NOPE"),
        ),
        ("AMT*AU*270.12~", "AMT*AU*LOTS~", refused("AMT", 2, "LOTS")),
        ("*214*161.20*", "*LOTS*161.20*", refused("SVC", 2, "LOTS")),
        ("*214*161.20*", "*214*LOTS*", refused("SVC", 3, "LOTS")),
        ("*161.20**1~", "*161.20**MANY~", refused("SVC", 5, "MANY")),
        (
            "DTM*472*20260312~",
            "DTM*472*NOTADATE~",
            refused("DTM", 2, "NOTADATE"),
        ),
        (
            "CAS*CO*45*32.80~",
            "CAS*CO*45*SOME~",
            refused("CAS", 3, "SOME"),
        ),
        (
            "CAS*CO*45*32.80~",
            "CAS*CO*45*1*MANY~",
            refused("CAS", 4, "MANY"),
        ),
    ] {
        assert_eq!(invalid(decode(&edit(&base, from, to))), expected, "{to}");
    }

    let reversal = fixture("835-reversal");
    for (from, to, expected) in [
        ("*20261231*", "*NOPE*", refused("PLB", 2, "NOPE")),
        (
            "260330002*12*",
            "260330002*LOTS*",
            refused("PLB", 4, "LOTS"),
        ),
    ] {
        assert_eq!(
            invalid(decode(&edit(&reversal, from, to))),
            expected,
            "{to}"
        );
    }
}

#[test]
fn tolerates_a_date_that_carries_no_value() -> Outcome {
    let blank = edit(
        &fixture("835-full-payment"),
        "DTM*405*20260330~",
        "DTM*405~",
    );
    assert_eq!(decode(&blank)?.production_date, None);
    Ok(())
}

#[test]
fn refuses_a_segment_outside_the_loop_it_belongs_to() {
    let base = fixture("835-full-payment");
    let orphan = resize(
        &base,
        "CLP*CLM00000002*1*303*250.12*20*CI*NWMH20260330001*11*1~",
        "",
    );
    assert_eq!(
        error_of(decode(&orphan)),
        "[unexpected_segment] (segment SVC #17) SVC appeared outside the loop it belongs to"
    );
    let stray = resize(&base, "~BPR", "~CAS*CO*45*1~BPR");
    assert_eq!(
        error_of(decode(&stray)),
        "[unexpected_segment] (segment CAS #3) CAS appeared outside the loop it belongs to"
    );
    assert_eq!(
        error_of(decode(&edit(&base, "CAS*CO*45*32.80~", "CAS*CO~"))),
        "[missing_element] (02 of segment CAS #20) a CAS segment must carry at least one adjustment reason"
    );
}

#[test]
fn names_each_segment_the_standard_requires() {
    let base = fixture("835-full-payment");
    for (removed, tag) in [
        (
            "BPR*I*250.12*C*ACH*CCP*01*021000021*DA*9988776655*NWMH1**01*011000015*DA*5544332211*20260330~",
            "BPR",
        ),
        ("TRN*1*EFT20260330001*1861234567~", "TRN"),
        ("N1*PR*NORTHWIND MUTUAL HEALTH*XV*NWMH1~", "N1*PR"),
        ("N1*PE*CEDAR HOLLOW FAMILY PRACTICE*XX*1902874651~", "N1*PE"),
    ] {
        assert_eq!(
            error_of(decode(&resize(&base, removed, ""))),
            format!("[missing_segment] the remittance has no {tag} segment")
        );
    }
}
