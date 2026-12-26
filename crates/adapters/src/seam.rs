//! What a seam is: the operations of one kind of partner, said once for every vendor.

use openrunic_schema::{Issue, Reader};
use schemars::JsonSchema;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{Adapter, BoxFuture, Configuration, Failure, issue_paths};

/// The seams there are. A ninth one is a change to the product and never a setting.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Capability {
    /// Prescriptions to a pharmacy.
    Erx,
    /// Claims to payers, and what they answer.
    Clearinghouse,
    /// Orders to a laboratory, and its results.
    Labs,
    /// Payments by patients.
    Payments,
    /// Faxes.
    Fax,
    /// Text messages.
    Sms,
    /// Visits by video.
    Video,
    /// Whether post will arrive at an address.
    AddressVerify,
}

/// Something that a vendor may offer and does not have to.
///
/// Ask for the feature and never for the vendor. Another vendor that has it then needs no change
/// here.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[expect(missing_docs, reason = "most are their own name")]
pub enum Feature {
    /// Prescriptions of controlled substances.
    Epcs,
    Cancel,
    Formulary,
    Eligibility,
    Remittance,
    Acknowledgement,
    Attachments,
    /// The questions that a laboratory wants answered with an order.
    Aoe,
    PdfReport,
    /// Further tests that the laboratory adds by itself when a result calls for them.
    Reflex,
    CardOnFile,
    PaymentPlans,
    Refunds,
    CardPresent,
    Inbound,
    CoverPage,
    StatusCallback,
    DeliveryReceipts,
    Unicode,
    Shortcode,
    Recording,
    WaitingRoom,
    DialIn,
    Suggestions,
    Geocode,
    DeliveryPoint,
}

/// What is known about a seam before a vendor is chosen. The trait of a seam has it, so
/// `<dyn Video as Seam>::FEATURES` is everything optional that a telehealth vendor may offer.
pub trait Seam: Adapter {
    /// What an installation says to set it up.
    type Config: Configuration;
    /// Which seam it is.
    const CAPABILITY: Capability;
    /// The version of the contract. It is not the version of anything that a vendor sells.
    const CONTRACT_VERSION: &'static str;
    /// Everything optional about it.
    const FEATURES: &'static [Feature];
}

/// Something that a partner can be asked to do. The type says what, and with that also how the
/// answer looks.
///
/// All of them are in the modules of the seams. A vendor performs them and does not add to them.
pub trait Operation: DeserializeOwned + JsonSchema + Serialize + Send + 'static {
    /// What the partner answers.
    type Answer: DeserializeOwned + JsonSchema + Serialize + Send + 'static;
    /// What it is called in a call record and in an error.
    const NAME: &'static str;

    /// The feature without which a vendor cannot do this, when there is one.
    fn needs(&self) -> Option<Feature> {
        None
    }

    /// Reads what a partner sent as the answer.
    ///
    /// # Errors
    ///
    /// [`Failure::MalformedResponse`] with every field that is not as the contract promises. A
    /// field that the contract does not know is one of them, because that is how a change on the
    /// partner's side is noticed here and not three layers further in.
    fn read(sent: Value) -> Result<Self::Answer, Failure> {
        Self::readers().answer.read(sent).map_err(|issues| {
            let issue_paths = issue_paths(&issues);
            Failure::MalformedResponse { issue_paths }
        })
    }

    #[doc(hidden)]
    fn readers() -> &'static Readers<Self>;
}

/// Performs one operation. A vendor's adapter has this for every operation of its seam.
pub trait Performs<O: Operation>: Send + Sync {
    /// Asks the partner, and says what came of it. Several calls can be on their way at once.
    ///
    /// Nobody has to look at the time here, because a [`Partner`](crate::Partner) does. It drops
    /// the call where it stands when the time is over, and also when nobody waits for the answer
    /// any longer.
    fn perform(&self, operation: O) -> BoxFuture<'_, Result<O::Answer, Failure>>;
}

/// What checks an operation and its answer. Making one is expensive, so there is one of each.
#[doc(hidden)]
pub struct Readers<O: Operation> {
    operation: Reader<O>,
    answer: Reader<O::Answer>,
}

impl<O: Operation> Default for Readers<O> {
    fn default() -> Self {
        Self {
            operation: Reader::default(),
            answer: Reader::default(),
        }
    }
}

/// The largest amount that everybody who reads JSON has exactly. Of a larger one, two of them can
/// have two versions.
pub(crate) const LARGEST_EXACT: i64 = 9_007_199_254_740_991;

/// The JSON of a value, which is what a contract describes.
///
/// An amount that is not a number has no form in JSON and comes out as null. No field of a contract
/// may be null, so what checks it next refuses it.
pub(crate) fn as_json(value: &impl Serialize) -> Value {
    serde_json::to_value(value).unwrap_or_default()
}

/// The operation, when it is within its contract.
pub(crate) fn within_contract<O: Operation>(operation: &O) -> Result<O, Failure> {
    let refuse = |issues: Vec<Issue>| {
        let issue_paths = issue_paths(&issues);
        Failure::InvalidRequest { issue_paths }
    };
    let reader = &O::readers().operation;
    reader.read(as_json(operation)).map_err(refuse)
}

/// Declares a seam: its trait, what is optional about it, and what it can be asked.
///
/// The trait asks for every operation, and whatever performs them all has it without another word.
/// An adapter that leaves one out does not compile, and neither does one that was written for a
/// contract with other shapes, so there is nothing left to compare when it is installed.
macro_rules! seam {
    (
        $(#[$about:meta])*
        pub trait $seam:ident: $config:ident, $version:literal;
        features: $($feature:ident),+;
        $($name:literal: $operation:ident => $answer:ident $(, needs $needs:expr)?;)+
    ) => {
        $(#[$about])*
        pub trait $seam: $crate::Adapter $(+ $crate::Performs<$operation>)+ {}

        impl<T: $crate::Adapter $(+ $crate::Performs<$operation>)+> $seam for T {}

        // For every lifetime, or a route could not wait for a partner: the compiler forgets there
        // how long the adapter lives.
        impl $crate::Seam for dyn $seam + '_ {
            type Config = $config;
            const CAPABILITY: $crate::Capability = $crate::Capability::$seam;
            const CONTRACT_VERSION: &'static str = $version;
            const FEATURES: &'static [$crate::Feature] = &[$($crate::Feature::$feature),+];
        }

        $(
            impl $crate::Operation for $operation {
                type Answer = $answer;
                const NAME: &'static str = $name;

                $(fn needs(&self) -> Option<$crate::Feature> {
                    let needs: fn(&Self) -> Option<$crate::Feature> = $needs;
                    needs(self)
                })?

                fn readers() -> &'static $crate::seam::Readers<Self> {
                    static READERS: std::sync::LazyLock<$crate::seam::Readers<$operation>> =
                        std::sync::LazyLock::new(Default::default);
                    &READERS
                }
            }
        )+
    };
}

/// Declares an operation that fetches what has arrived at a partner, and how much of it at once.
macro_rules! fetch {
    ($(#[$about:meta])* pub struct $fetch:ident, $limit:literal) => {
        $(#[$about])*
        #[derive(
            Clone, Debug, serde::Deserialize, Eq, schemars::JsonSchema, PartialEq, serde::Serialize,
        )]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        pub struct $fetch {
            /// The earliest that is wanted, by the partner's clock. What has exactly this time is
            /// wanted too. Whoever goes on from the last one therefore misses nothing, and may get
            /// that one again: it has to be known by its reference, and not be posted twice.
            pub since: openrunic_schema::Instant,
            /// How many are wanted at most.
            #[serde(skip_serializing_if = "Option::is_none")]
            #[schemars(range(min = 1, max = $limit))]
            pub limit: Option<i32>,
        }
    };
}

pub(crate) use fetch;
pub(crate) use seam;
