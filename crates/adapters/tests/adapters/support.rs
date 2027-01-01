//! A practice with a partner in memory at every seam, and what its partners are asked.

use std::{
    hash::{BuildHasher, RandomState},
    pin::pin,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    task::{Context, Poll, Waker},
};

use jiff::SignedDuration;
use openrunic_adapters::{
    AdapterError, AddressVerify, BoxFuture, CallRecord, Capability, Clearinghouse, Descriptor, Erx,
    Event, Failure, Fax, Feature, Host, Labs, LogEntry, Operation, Partner, Partners, Payments,
    Recorder, Seam, Sms, Video,
    address_verify::{SuggestAddresses, VerifyAddress},
    clearinghouse::{CheckEligibility, FetchAcknowledgements, FetchRemittances, SubmitClaim},
    erx::{
        CancelPrescription, CheckFormulary, ErxConfig, GetTransmissionStatus, TransmitPrescription,
    },
    fax::{FetchInboundFaxes, GetFaxStatus, SendFax},
    labs::{CancelOrder, FetchResults, GetOrderStatus, PlaceOrder},
    mock::{self, Options},
    payments::{Authorize, Capture, CreatePaymentPlan, Refund, StoreCardOnFile},
    sms::{FetchInboundMessages, GetMessageStatus, SendMessage},
    video::{CreateVisitRoom, EndVisitRoom, IssueJoinToken},
};
use openrunic_schema::{Instant, document, read};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::runtime::{Builder, Runtime};

/// The largest amount there is.
pub const MOST: i64 = 9_007_199_254_740_991;

/// When the partners in memory begin.
pub const EPOCH: &str = "2026-01-01T00:00:00.000Z";
/// What every partner in memory signs its callbacks with.
pub static CALLBACK_SECRET: LazyLock<String> = LazyLock::new(new_secret);

/// Something to sign with that nobody else has.
pub fn new_secret() -> String {
    format!("{:016x}", RandomState::new().hash_one(()))
}

/// Runs a future that never waits, which is every future of a partner in memory.
pub fn now<F: Future>(future: F) -> F::Output {
    // Whoever waits for a partner looks at the time.
    static RUNTIME: LazyLock<Runtime> =
        LazyLock::new(|| Builder::new_current_thread().enable_time().build().unwrap());
    let _context = RUNTIME.enter();
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(output) => output,
        Poll::Pending => panic!("a partner in memory answers at once"),
    }
}

/// One thing that a partner is asked, and what it answers.
#[derive(Deserialize)]
pub struct Exchange {
    pub operation: String,
    pub request: Value,
    pub answer: Value,
}

/// The conversation that is written down in `demo.json`.
pub static DEMO: LazyLock<Vec<Exchange>> =
    LazyLock::new(|| serde_json::from_str(include_str!("demo.json")).unwrap());

/// What a partner is asked in `demo.json` when it is asked for this for the first time.
pub fn request(operation: &str) -> Value {
    let first = DEMO.iter().find(|exchange| exchange.operation == operation);
    first.unwrap().request.clone()
}

/// Changes some of the fields of a value. A field that is changed to null is taken out.
pub fn change(value: &mut Value, changes: Value) {
    match (value, changes) {
        (Value::Object(fields), Value::Object(changes)) => {
            for (name, new) in changes {
                if new.is_null() {
                    fields.remove(&name);
                } else {
                    change(fields.entry(name).or_insert(Value::Null), new);
                }
            }
        }
        (value, new) => *value = new,
    }
}

/// A value as it is sent.
pub fn sent(value: &impl Serialize) -> Value {
    serde_json::from_slice(&openrunic_schema::json::write(value).unwrap()).unwrap()
}

/// What an installation says about its partner at a seam.
pub fn config<S: Seam + ?Sized>() -> S::Config {
    let mut config = json!({
        "vendorId": "mock-vendor",
        "environment": "sandbox",
        "credentialRef": "secret://partner-credential",
        "callbackSecretRef": "secret://callback-signing",
        "timeoutMs": 15_000,
    });
    let extra = match S::CAPABILITY {
        Capability::Erx => json!({ "networkAccountId": "net-acct-4471", "epcs": true }),
        Capability::Clearinghouse => {
            json!({ "submitterId": "SUB4471", "receiverId": "RCV0091", "testMode": true })
        }
        Capability::Labs => {
            json!({ "accountNumber": "LAB-88213", "compendiumVersion": "2026.1" })
        }
        Capability::Payments => json!({ "merchantId": "MERCH-5502", "currency": "USD" }),
        Capability::Fax => {
            json!({ "callerNumber": "+15550101234", "inboundNumber": "+15550105678" })
        }
        Capability::Sms => json!({ "senderId": "OPENRUNIC", "inboundNumber": "+15550109999" }),
        Capability::Video => json!({ "region": "synthetic-region-1", "maxParticipants": 6 }),
        Capability::AddressVerify => json!({ "defaultCountryCode": "US" }),
    };
    change(&mut config, extra);
    read(config).unwrap()
}

/// Whoever runs the adapters. It has two secrets and keeps everything that it is told.
///
/// Its clock goes on by five milliseconds whenever somebody looks at it, and its calls are
/// numbered.
#[derive(Default)]
pub struct Memory {
    pub events: Mutex<Vec<Event>>,
    pub log: Mutex<Vec<LogEntry>>,
    pub calls: Mutex<Vec<CallRecord>>,
    looks: Mutex<i64>,
    ids: Mutex<u32>,
}

impl Memory {
    /// The calls that were recorded, as they are sent.
    pub fn calls(&self) -> Value {
        sent(&*self.calls.lock().unwrap())
    }
}

impl Host for Memory {
    fn secret<'a>(&'a self, reference: &'a str) -> BoxFuture<'a, Option<String>> {
        let secret = match reference {
            "secret://partner-credential" => Some("synthetic-credential"),
            "secret://callback-signing" => Some(CALLBACK_SECRET.as_str()),
            "secret://empty" => Some(""),
            _ => None,
        };
        Box::pin(async move { secret.map(str::to_owned) })
    }

    fn emit(&self, event: Event) {
        self.events.lock().unwrap().push(event);
    }

    fn log(&self, entry: LogEntry) {
        self.log.lock().unwrap().push(entry);
    }
}

impl Recorder for Memory {
    fn record(&self, call: &CallRecord) {
        self.calls.lock().unwrap().push(call.clone());
    }

    fn now(&self) -> Instant {
        let mut looks = self.looks.lock().unwrap();
        let passed = SignedDuration::from_millis(5 * *looks);
        *looks += 1;
        Instant::from(*EPOCH.parse::<Instant>().unwrap() + passed)
    }

    fn correlation_id(&self) -> String {
        let mut ids = self.ids.lock().unwrap();
        *ids += 1;
        format!("corr-{ids}")
    }
}

/// A prescription network in memory that is set up like this.
pub fn network(config: ErxConfig) -> Partner<dyn Erx> {
    let host = Arc::new(Memory::default());
    let mock = now(mock::Erx::start(&config, host.clone(), Options::default()));
    Partner::new(Arc::new(mock.unwrap()), config, host)
}

/// An installation with a partner in memory at every seam.
pub struct Practice {
    pub partners: Partners,
    pub host: Arc<Memory>,
    keys: AtomicU32,
}

/// What may be said at a seam.
pub struct Contract {
    pub capability: Capability,
    pub version: &'static str,
    pub features: &'static [Feature],
    pub config: Value,
    pub operations: Vec<Asked>,
}

/// What may be said in one operation.
pub struct Asked {
    pub name: &'static str,
    pub request: Value,
    pub answer: Value,
    /// What is wrong with something that a partner sent as the answer.
    pub complaint: fn(Value) -> Option<Failure>,
}

/// Writes out for every seam what cannot be written once, because each has types of its own.
macro_rules! practice {
    ($($partner:ident: $seam:ident { $($operation:ident)+ })+) => {
        /// What may be said at every seam.
        pub fn contracts() -> Vec<Contract> {
            vec![$(Contract {
                capability: <dyn $seam>::CAPABILITY,
                version: <dyn $seam>::CONTRACT_VERSION,
                features: <dyn $seam>::FEATURES,
                config: document::<<dyn $seam as Seam>::Config>(),
                operations: vec![$(Asked {
                    name: $operation::NAME,
                    request: document::<$operation>(),
                    answer: document::<<$operation as Operation>::Answer>(),
                    complaint: |sent| $operation::read(sent).err(),
                }),+],
            }),+]
        }

        impl Practice {
            /// A practice with partners that behave like this.
            pub fn with(options: impl Fn() -> Options) -> Self {
                let host = Arc::new(Memory::default());
                let partners = Partners {
                    $($partner: {
                        let config = config::<dyn $seam>();
                        let mock = now(mock::$seam::start(&config, host.clone(), options()));
                        Some(Partner::new(Arc::new(mock.unwrap()), config, host.clone()))
                    },)+
                };
                let keys = AtomicU32::default();
                Self {
                    partners,
                    host,
                    keys,
                }
            }

            /// Asks whichever partner does this.
            pub fn send(&self, operation: &str, request: Value) -> Result<Value, AdapterError> {
                $($(if operation == $operation::NAME {
                    let operation: $operation = serde_json::from_value(request).unwrap();
                    let partner = self.partners.$partner.as_ref().unwrap();
                    return now(partner.perform(operation)).map(|answer| sent(&answer));
                })+)+
                panic!("no partner does {operation}");
            }

            /// Who the partners are.
            pub fn descriptors(&self) -> Vec<&Descriptor> {
                vec![$(self.partners.$partner.as_ref().unwrap().descriptor()),+]
            }
        }
    };
}

practice! {
    erx: Erx { TransmitPrescription CheckFormulary GetTransmissionStatus CancelPrescription }
    clearinghouse: Clearinghouse {
        SubmitClaim CheckEligibility FetchRemittances FetchAcknowledgements
    }
    labs: Labs { PlaceOrder CancelOrder FetchResults GetOrderStatus }
    payments: Payments { Authorize Capture Refund StoreCardOnFile CreatePaymentPlan }
    fax: Fax { SendFax GetFaxStatus FetchInboundFaxes }
    sms: Sms { SendMessage GetMessageStatus FetchInboundMessages }
    video: Video { CreateVisitRoom IssueJoinToken EndVisitRoom }
    address_verify: AddressVerify { VerifyAddress SuggestAddresses }
}

impl Practice {
    /// A practice with partners that do what they are asked.
    pub fn new() -> Self {
        Self::with(Options::default)
    }

    /// Asks for something as in `demo.json`, apart from what is changed. It is something new every
    /// time, unless the changes bring the key of something that was asked before.
    pub fn ask(&self, operation: &str, changes: Value) -> Result<Value, AdapterError> {
        let mut request = request(operation);
        if let Some(key) = request.get_mut("idempotencyKey") {
            let number = self.keys.fetch_add(1, Ordering::Relaxed);
            *key = json!(format!("idem-new-{number}"));
        }
        change(&mut request, changes);
        self.send(operation, request)
    }

    /// What a partner answers.
    pub fn answer(&self, operation: &str, changes: Value) -> Value {
        self.ask(operation, changes).unwrap()
    }

    /// The code that a partner refuses with.
    pub fn refusal(&self, operation: &str, changes: Value) -> String {
        match self.ask(operation, changes).unwrap_err().failure {
            Failure::Rejected { reason_code } => reason_code,
            other => panic!("{operation}: {other}"),
        }
    }
}
