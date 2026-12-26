//! A card processor in memory.
//!
//! Money goes in a fixed order: it is authorised, then captured, then perhaps refunded. The
//! mistakes worth finding are in between, such as taking more than was authorised, giving the same
//! money back twice, or capturing what was never granted. Each of them is refused here with a code
//! of its own, so the fee sheet and the ledger can be tested against them without an account at a
//! processor.
//!
//! No number of a card gets here either. The four digits of a card that is kept are made up, and
//! nothing can be concluded from them.

use std::collections::{HashMap, HashSet};

use super::{Answers, Simulation, World};
use crate::{
    Failure,
    payments::{
        AuthorizationResult, AuthorizationStatus, Authorize, Capture, CaptureResult,
        CreatePaymentPlan, PaymentPlan, PaymentPlanStatus, Payments, Refund, RefundResult,
        StoreCardOnFile, StoredCard,
    },
};

/// What a card can be charged at most, so that one that is declined can be had without setting
/// anything.
const LIMIT_MINOR_UNITS: i64 = 500_000;

/// Every authorisation, payment and card, by its reference.
#[derive(Default)]
pub struct Accounts {
    authorizations: HashMap<String, Authorization>,
    payments: HashMap<String, Payment>,
    cards: HashSet<String>,
}

struct Authorization {
    amount_minor_units: i64,
    currency: String,
    captured: bool,
}

struct Payment {
    /// What has not been given back.
    left_minor_units: i64,
    currency: String,
}

impl Simulation for Accounts {
    type Seam = dyn Payments;
}

impl Answers<Authorize> for Accounts {
    fn items(&mut self, operation: &Authorize, _: &mut World) -> Vec<String> {
        vec![operation.idempotency_key.clone()]
    }

    fn answer(
        &mut self,
        operation: Authorize,
        world: &mut World,
    ) -> Result<AuthorizationResult, Failure> {
        let Authorize {
            amount_minor_units,
            currency,
            ..
        } = operation;
        let mut result = AuthorizationResult {
            authorization_ref: world.reference("auth"),
            status: AuthorizationStatus::Authorized,
            decline_code: None,
            amount_minor_units,
            currency: currency.clone(),
            authorized_at: world.now(),
        };
        if amount_minor_units > LIMIT_MINOR_UNITS {
            // Declined is an answer. Whoever is at the desk needs the code to know whether to ask
            // for another card or to split the amount.
            result.status = AuthorizationStatus::Declined;
            result.decline_code = Some("limit_exceeded".to_owned());
        } else {
            let authorization = Authorization {
                amount_minor_units,
                currency,
                captured: false,
            };
            self.authorizations
                .insert(result.authorization_ref.clone(), authorization);
        }
        Ok(result)
    }
}

impl Answers<Capture> for Accounts {
    fn items(&mut self, operation: &Capture, _: &mut World) -> Vec<String> {
        vec![operation.authorization_ref.clone()]
    }

    fn answer(&mut self, operation: Capture, world: &mut World) -> Result<CaptureResult, Failure> {
        let Capture {
            authorization_ref,
            amount_minor_units,
            ..
        } = operation;
        let authorization = self.authorizations.get_mut(&authorization_ref);
        let authorization =
            authorization.ok_or_else(|| Failure::rejected("unknown_authorization"))?;
        if authorization.captured {
            return Err(Failure::rejected("already_captured"));
        }
        if amount_minor_units > authorization.amount_minor_units {
            return Err(Failure::rejected("capture_exceeds_authorization"));
        }
        authorization.captured = true;
        let payment_ref = world.reference("pay");
        let currency = authorization.currency.clone();
        let payment = Payment {
            left_minor_units: amount_minor_units,
            currency: currency.clone(),
        };
        self.payments.insert(payment_ref.clone(), payment);
        Ok(CaptureResult {
            payment_ref,
            authorization_ref,
            amount_minor_units,
            currency,
            captured_at: world.now(),
        })
    }
}

impl Answers<Refund> for Accounts {
    fn items(&mut self, operation: &Refund, _: &mut World) -> Vec<String> {
        vec![operation.payment_ref.clone()]
    }

    fn answer(&mut self, operation: Refund, world: &mut World) -> Result<RefundResult, Failure> {
        let Refund {
            payment_ref,
            amount_minor_units,
            ..
        } = operation;
        let payment = self.payments.get_mut(&payment_ref);
        let payment = payment.ok_or_else(|| Failure::rejected("unknown_payment"))?;
        if amount_minor_units > payment.left_minor_units {
            return Err(Failure::rejected("refund_exceeds_payment"));
        }
        payment.left_minor_units -= amount_minor_units;
        Ok(RefundResult {
            refund_ref: world.reference("ref"),
            payment_ref,
            amount_minor_units,
            currency: payment.currency.clone(),
            refunded_at: world.now(),
        })
    }
}

impl Answers<StoreCardOnFile> for Accounts {
    fn items(&mut self, operation: &StoreCardOnFile, _: &mut World) -> Vec<String> {
        vec![operation.consent_ref.clone()]
    }

    fn answer(&mut self, _: StoreCardOnFile, world: &mut World) -> Result<StoredCard, Failure> {
        let card_on_file_ref = world.reference("cof");
        self.cards.insert(card_on_file_ref.clone());
        let brand = if world.number(2) == 0 { 'a' } else { 'b' };
        Ok(StoredCard {
            card_on_file_ref,
            brand_code: format!("synthetic_network_{brand}"),
            last4: format!("{:04}", world.number(10_000)),
            expiry_month: world.number(12) + 1,
            expiry_year: world.number(3) + 2029,
            stored_at: world.now(),
        })
    }
}

impl Answers<CreatePaymentPlan> for Accounts {
    /// A plan has no reference before it is made, and the one of the card has no place in a
    /// failure. How many instalments there are says nothing about anybody.
    fn items(&mut self, operation: &CreatePaymentPlan, _: &mut World) -> Vec<String> {
        vec![operation.installments.to_string()]
    }

    fn answer(
        &mut self,
        operation: CreatePaymentPlan,
        world: &mut World,
    ) -> Result<PaymentPlan, Failure> {
        if !self.cards.contains(&operation.card_on_file_ref) {
            return Err(Failure::rejected("unknown_card_reference"));
        }
        let installments = i64::from(operation.installments);
        let planned = operation.installment_minor_units.checked_mul(installments);
        if planned != Some(operation.total_minor_units) {
            // Instalments that do not add up to the balance leave a rest that is nobody's, and
            // months later somebody finds an amount that nobody can explain.
            return Err(Failure::rejected("plan_does_not_balance"));
        }
        Ok(PaymentPlan {
            plan_ref: world.reference("plan"),
            status: PaymentPlanStatus::Active,
            remaining_minor_units: operation.total_minor_units,
            installments_remaining: operation.installments,
            next_charge_on: operation.first_charge_on,
            created_at: world.now(),
        })
    }
}
