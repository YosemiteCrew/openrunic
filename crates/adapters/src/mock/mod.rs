//! Partners that exist only in memory: for development, for showing the product, and for tests.
//!
//! **They repeat.** The same seed and the same calls give the same answers, to the last byte. The
//! numbers come from a generator that is written out here, and the clock starts at the beginning of
//! 2026 and goes on by a second whenever somebody looks at it. An installation that is to live in
//! the present brings its own clock.
//!
//! **They remember**, as much as it takes to show the product. A claim that was sent is in the next
//! batch of acknowledgements and then in the next remittance. A prescription gets one step further
//! whenever somebody asks about it, and cannot be taken back once it is dispensed.
//!
//! **They do nothing twice for the same key.** Whoever brings an idempotency key again gets the
//! first answer again. A key that comes back with something else is refused with
//! `idempotency_key_reused`. What has no key, such as a claim or a prescription, is done every
//! time.
//!
//! **They fail when they are told to**, and that is what they are for. A partner's own test system
//! will not time out on request, will not take half of a batch on the third call, and will not
//! leave a field out of an answer. Those are the moments in which a practice loses a result or
//! charges a card twice, so each of them can be had with one line in [`Options::failures`].
//!
//! They are meant to be behind a [`Partner`](crate::Partner), as every other adapter is. That is
//! what refuses what the vendor does not offer and what is outside the contract, and they do not do
//! it again.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use jiff::{SignedDuration, Timestamp};
use openrunic_schema::Instant;
use serde_json::{Value, json};

use crate::{
    Adapter, AdapterError, BoxFuture, CallbackRequest, Configuration, Descriptor, Event, Failure,
    Feature, Health, HealthState, Host, ItemOutcome, Level, LogEntry, Operation, Performs, Seam,
    VerifiedCallback, seam::as_json, secrets,
};

mod address_verify;
mod clearinghouse;
mod erx;
mod fax;
mod labs;
mod payments;
mod sms;
mod video;

/// A vendor that checks addresses, in memory.
pub type AddressVerify = Mock<address_verify::Directory>;
/// A clearinghouse in memory.
pub type Clearinghouse = Mock<clearinghouse::Submissions>;
/// A prescription network in memory.
pub type Erx = Mock<erx::Transmissions>;
/// A fax vendor in memory.
pub type Fax = Mock<fax::Machine>;
/// A laboratory in memory.
pub type Labs = Mock<labs::Orders>;
/// A card processor in memory.
pub type Payments = Mock<payments::Accounts>;
/// A vendor of text messages in memory.
pub type Sms = Mock<sms::Carrier>;
/// A telehealth vendor in memory.
pub type Video = Mock<video::Rooms>;

/// When the clock of every mock starts, unless it is given another one.
const EPOCH: Timestamp = Timestamp::constant(1_767_225_600, 0);

/// What tells the time.
pub type Clock = Box<dyn FnMut() -> Instant + Send>;

/// How a mock behaves. Without a word it does the same every time and nothing goes wrong.
pub struct Options {
    /// Where the numbers start. Every reference is made from them.
    pub seed: u32,
    /// The vendor's id, when it is not to be `mock-` and the name of the seam.
    pub vendor_id: Option<String>,
    /// What people read, when it is not to be that it is a mock.
    pub display_name: Option<String>,
    /// The time. This is the only clock there is, so a test that fixes it has fixed all of them.
    pub clock: Clock,
    /// What the vendor offers, when it is not to be everything that the seam has.
    pub features: Option<Vec<Feature>>,
    /// How the partner is. One that is unavailable refuses all work.
    pub health: HealthState,
    /// What goes wrong. The first that fits a call is the one that happens.
    pub failures: Vec<Injection>,
}

impl Default for Options {
    fn default() -> Self {
        let mut next = EPOCH;
        let tick = move || {
            let now = next;
            next += SignedDuration::from_secs(1);
            Instant::from(now)
        };
        Self {
            seed: 20_260_101,
            vendor_id: None,
            display_name: None,
            clock: Box::new(tick),
            features: None,
            health: HealthState::Healthy,
            failures: Vec::new(),
        }
    }
}

/// Something that is to go wrong, and when.
///
/// Both conditions may be left out. A fault with neither happens on every call.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Injection {
    /// What goes wrong.
    pub fault: Fault,
    /// The operation, by the name it has in a call record.
    pub operation: Option<&'static str>,
    /// Which call to that operation, counted from 1.
    pub call: Option<u32>,
}

/// What can go wrong on request. Each is a [`Failure`] that a real partner can bring about.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Fault {
    /// The partner does not answer, and nothing has happened there. Nobody has to wait for it: the
    /// failure is there at once.
    Timeout,
    /// The partner refuses, and nothing has happened there.
    Rejection {
        /// Its code for why. Without one the mock makes up its own.
        reason_code: Option<String>,
    },
    /// The partner takes the first of several items and refuses the others. A single one is
    /// refused. Nothing else changes there.
    PartialSuccess {
        /// Its code for why, `item_rejected` without one.
        reason_code: Option<String>,
    },
    /// The partner does its work and answers with something else than the contract promises.
    MalformedResponse,
}

/// A partner in memory. What it knows is in the [`Simulation`], and how it fails is here for all
/// eight, so that no two of them come to fail in different ways.
pub struct Mock<S: Simulation> {
    descriptor: Descriptor,
    callback_secret: Option<String>,
    timeout_ms: u32,
    health: HealthState,
    failures: Vec<Injection>,
    host: Arc<dyn Host>,
    state: Mutex<State<S>>,
}

struct State<S> {
    simulation: S,
    world: World,
    calls: HashMap<&'static str, u32>,
    /// Every request that had a key and its answer, by the operation and the key.
    done: HashMap<(&'static str, Value), (Value, Value)>,
}

impl<S> State<S> {
    /// Does what is asked, and only once for each key.
    ///
    /// Whoever brings a key again did not hear what came of the first attempt, and hears it now.
    /// When something else comes with the key it is refused, because the first answer would hide
    /// that mistake. What was refused was not done, and leaves its key free.
    fn work<O: Operation>(&mut self, operation: O) -> Result<Value, Failure>
    where
        S: Answers<O>,
    {
        let request = as_json(&operation);
        let key = request.get("idempotencyKey");
        let key = key.map(|key| (O::NAME, key.clone()));
        if let Some((first, answer)) = key.as_ref().and_then(|key| self.done.get(key)) {
            return if *first == request {
                Ok(answer.clone())
            } else {
                Err(Failure::rejected("idempotency_key_reused"))
            };
        }
        let answer = as_json(&self.simulation.answer(operation, &mut self.world)?);
        if let Some(key) = key {
            self.done.insert(key, (request, answer.clone()));
        }
        Ok(answer)
    }
}

/// What a partner in memory knows. Whoever writes another mock writes this, and [`Answers`] for
/// every operation of the seam.
pub trait Simulation: Default + Send + 'static {
    /// The seam that the partner is at.
    type Seam: Seam + ?Sized;
}

/// How a partner in memory answers one operation.
pub trait Answers<O: Operation> {
    /// What the operation is about, by references that say nothing about a patient. A partner that
    /// takes the first and refuses the others says so by these.
    fn items(&mut self, operation: &O, world: &mut World) -> Vec<String>;

    /// The answer. Whatever changes at the partner has changed with it. A second attempt with the
    /// same key does not get this far.
    ///
    /// # Errors
    ///
    /// When the partner refuses.
    fn answer(&mut self, operation: O, world: &mut World) -> Result<O::Answer, Failure>;
}

/// Everything that a simulation may use besides what it knows.
pub struct World {
    seed: u32,
    clock: Clock,
    features: Vec<Feature>,
}

impl World {
    /// The time. Looking at it is what makes it pass, unless the mock was given another clock.
    pub fn now(&mut self) -> Instant {
        (self.clock)()
    }

    /// Whether the vendor offers something optional.
    #[must_use]
    pub fn supports(&self, feature: Feature) -> bool {
        self.features.contains(&feature)
    }

    /// A whole number from zero up to this one, and without it.
    pub fn number(&mut self, below: i32) -> i32 {
        // This is mulberry32. It is written out because a sequence that has to stay the same for
        // good cannot be left to a package that may improve it, and it is no use for anything
        // secret.
        self.seed = self.seed.wrapping_add(0x6d2b_79f5);
        let mut value = self.seed;
        value = (value ^ (value >> 15)).wrapping_mul(value | 1);
        value ^= value.wrapping_add((value ^ (value >> 7)).wrapping_mul(value | 61));
        value ^= value >> 14;
        ((i64::from(value) * i64::from(below)) >> 32) as i32
    }

    /// Hexadecimal digits, in this many groups of four.
    pub fn digits(&mut self, groups: usize) -> String {
        let group = |_| format!("{:04x}", self.number(0x1_0000));
        (0..groups).map(group).collect()
    }

    /// What the partner calls something new.
    pub fn reference(&mut self, prefix: &str) -> String {
        format!("{prefix}_{}", self.digits(3))
    }

    /// The telephone number of somebody who does not exist.
    pub fn telephone_number(&mut self) -> String {
        format!("+1555010{}", self.number(9000) + 1000)
    }
}

/// How many of the things that have arrived are fetched at once.
fn at_most(limit: Option<i32>) -> usize {
    usize::try_from(limit.unwrap_or(100)).unwrap_or_default()
}

/// The refusal of a partner that has never heard of a reference.
fn unknown_reference() -> Failure {
    Failure::rejected("unknown_reference")
}

impl<S: Simulation> Mock<S> {
    /// Starts the mock, in the way that every adapter starts.
    ///
    /// # Errors
    ///
    /// When the configuration breaks a rule of the seam, or a secret that it refers to is not
    /// there.
    pub async fn start(
        config: &<S::Seam as Seam>::Config,
        host: Arc<dyn Host>,
        options: Options,
    ) -> Result<Self, AdapterError> {
        let capability = <S::Seam as Seam>::CAPABILITY;
        let secrets = secrets::<S::Seam>(config, &*host).await?;
        host.log(LogEntry {
            level: Level::Info,
            code: "adapter.initialized",
            capability,
            operation: None,
        });
        let Options {
            seed,
            vendor_id,
            display_name,
            clock,
            features,
            health,
            failures,
        } = options;
        let features = features.unwrap_or_else(|| <S::Seam as Seam>::FEATURES.to_vec());
        let world = World {
            seed,
            clock,
            features: features.clone(),
        };
        Ok(Self {
            descriptor: Descriptor {
                vendor_id: vendor_id.unwrap_or_else(|| format!("mock-{capability}")),
                display_name: display_name
                    .unwrap_or_else(|| format!("In-process {capability} mock")),
                features,
            },
            callback_secret: secrets.callback,
            timeout_ms: config.timeout_ms(),
            health,
            failures,
            host,
            state: Mutex::new(State {
                simulation: S::default(),
                world,
                calls: HashMap::new(),
                done: HashMap::new(),
            }),
        })
    }

    /// What the partner knows. A call that panicked while it had this is no reason to refuse the
    /// next.
    fn state(&self) -> MutexGuard<'_, State<S>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn answer<O: Operation>(&self, operation: O, state: &mut State<S>) -> Result<O::Answer, Failure>
    where
        S: Answers<O>,
    {
        let items = state.simulation.items(&operation, &mut state.world);
        if self.health == HealthState::Unavailable {
            let retry_after_ms = Some(30_000);
            return Err(Failure::Unavailable { retry_after_ms });
        }
        let call = state.calls.entry(O::NAME).or_default();
        *call += 1;
        let happens = |injection: &&Injection| {
            injection.operation.is_none_or(|name| name == O::NAME)
                && injection.call.is_none_or(|number| number == *call)
        };
        let sent = match self.failures.iter().find(happens).map(|found| &found.fault) {
            None => state.work(operation)?,
            // It is no real answer with a piece missing, because that would still be somebody's
            // answer.
            Some(Fault::MalformedResponse) => {
                state.work(operation)?;
                json!({ "corrupted": true })
            }
            Some(Fault::Timeout) => {
                let after_ms = self.timeout_ms;
                return Err(Failure::Timeout { after_ms });
            }
            Some(Fault::Rejection { reason_code }) => {
                let reason_code = reason_code.as_deref();
                let reason_code = reason_code.unwrap_or_else(|| refusal(&mut state.world));
                return Err(Failure::rejected(reason_code));
            }
            Some(Fault::PartialSuccess { reason_code }) => {
                let reason_code = reason_code.as_deref().unwrap_or("item_rejected");
                let outcomes = verdicts(items, reason_code);
                return Err(Failure::Partial { outcomes });
            }
        };
        // Like every adapter, a mock gets something that was sent and has the contract judge it. So
        // it cannot answer what its own contract refuses, and what is broken is found out in the
        // same place as with a vendor that has changed a field without a word.
        O::read(sent)
    }
}

/// Why a partner refuses, when nobody has said.
fn refusal(world: &mut World) -> &'static str {
    match world.number(4) {
        0 => "partner_rejected",
        1 => "duplicate_submission",
        2 => "invalid_identifier",
        _ => "quota_exceeded",
    }
}

/// What a partner says that takes the first item and refuses the others. When there is only one it
/// refuses that one, and still says so item by item, so that a caller needs one way to read it.
fn verdicts(items: Vec<String>, reason_code: &str) -> Vec<ItemOutcome> {
    let several = items.len() > 1;
    let verdict = |(position, item_ref)| {
        let accepted = several && position == 0;
        ItemOutcome {
            item_ref,
            accepted,
            reason_code: (!accepted).then(|| reason_code.to_owned()),
        }
    };
    items.into_iter().enumerate().map(verdict).collect()
}

impl<S: Simulation> Adapter for Mock<S> {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn health(&self) -> BoxFuture<'_, Health> {
        Box::pin(async {
            Health {
                state: self.health,
                checked_at: self.state().world.now(),
                detail: None,
            }
        })
    }

    fn verify_callback(&self, request: &CallbackRequest) -> Result<VerifiedCallback, Failure> {
        request.verify(self.callback_secret.as_deref())
    }
}

impl<O: Operation, S: Simulation + Answers<O>> Performs<O> for Mock<S> {
    fn perform(&self, operation: O) -> BoxFuture<'_, Result<O::Answer, Failure>> {
        Box::pin(async move {
            let mut state = self.state();
            let answer = self.answer(operation, &mut state)?;
            let occurred_at = state.world.now();
            drop(state);
            let capability = <S::Seam as Seam>::CAPABILITY;
            self.host.emit(Event {
                event_type: format!("{capability}.{}.succeeded", O::NAME),
                occurred_at,
                subject_ref: None,
            });
            Ok(answer)
        })
    }
}
