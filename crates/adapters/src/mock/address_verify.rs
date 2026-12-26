//! A vendor that checks addresses, in memory.
//!
//! What it goes by is simple on purpose. A postal code with five digits is right, one with fewer is
//! completed, and with any other the address cannot be placed. What matters is not how an address
//! is found but what the practice does with each of the three answers, and all of them have to be
//! within reach of a test: a question for somebody when it was corrected, and a stop when it could
//! not be placed.

use super::{Answers, Simulation, World};
use crate::{
    Failure, Feature,
    address_verify::{
        AddressSuggestion, AddressSuggestions, AddressVerificationResult,
        AddressVerificationStatus, AddressVerify, PostalAddress, SuggestAddresses, VerifyAddress,
    },
};

/// Every address there is. It goes by the postal code alone, so there is nothing to remember.
#[derive(Default)]
pub struct Directory;

/// Whether a text is that many digits.
fn digits(text: &str, few: usize, many: usize) -> bool {
    (few..=many).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// What becomes of a postal code, or nothing when no address has one like it.
fn postal_code(code: &str) -> Option<(AddressVerificationStatus, String)> {
    let (area, street) = code.split_once('-').unwrap_or((code, "0000"));
    if digits(area, 5, 5) && digits(street, 4, 4) {
        return Some((AddressVerificationStatus::Verified, code.to_owned()));
    }
    // Post arrives there, and not as it was typed. Nothing is written into the record before
    // somebody has agreed to it.
    digits(code, 1, 4).then(|| (AddressVerificationStatus::Corrected, format!("{code:0>5}")))
}

impl Simulation for Directory {
    type Seam = dyn AddressVerify;
}

impl Answers<VerifyAddress> for Directory {
    /// An address has no reference of its own, and to quote it would say where the patient lives.
    /// How long the postal code is says nothing about anybody.
    fn items(&mut self, operation: &VerifyAddress, _: &mut World) -> Vec<String> {
        vec![operation.0.postal_code.len().to_string()]
    }

    fn answer(
        &mut self,
        VerifyAddress(address): VerifyAddress,
        world: &mut World,
    ) -> Result<AddressVerificationResult, Failure> {
        let Some((status, postal_code)) = postal_code(&address.postal_code) else {
            return Ok(AddressVerificationResult {
                status: AddressVerificationStatus::Unverifiable,
                normalized: None,
                delivery_point_code: None,
                latitude: None,
                longitude: None,
            });
        };
        let as_post_writes_it = |text: String| text.trim().to_uppercase();
        let located = world.supports(Feature::Geocode);
        let to_the_door = world.supports(Feature::DeliveryPoint);
        Ok(AddressVerificationResult {
            status,
            normalized: Some(PostalAddress {
                line1: as_post_writes_it(address.line1),
                line2: address.line2.map(as_post_writes_it),
                city: as_post_writes_it(address.city),
                state: as_post_writes_it(address.state),
                postal_code,
                country_code: address.country_code.to_uppercase(),
            }),
            delivery_point_code: to_the_door.then(|| "01".to_owned()),
            latitude: located.then_some(37.75),
            longitude: located.then_some(-122.45),
        })
    }
}

impl Answers<SuggestAddresses> for Directory {
    /// What was typed is the beginning of an address, so it is not quoted either.
    fn items(&mut self, operation: &SuggestAddresses, _: &mut World) -> Vec<String> {
        vec![operation.query.len().to_string()]
    }

    fn answer(
        &mut self,
        operation: SuggestAddresses,
        world: &mut World,
    ) -> Result<AddressSuggestions, Failure> {
        let suggestion = |position: i32| AddressSuggestion {
            suggestion_ref: Some(world.reference("sug")),
            address: PostalAddress {
                line1: format!("{}00 SYNTHETIC WAY", position + 1),
                line2: None,
                city: "TESTVILLE".to_owned(),
                state: "ZZ".to_owned(),
                postal_code: format!("9900{position}"),
                country_code: operation.country_code.to_uppercase(),
            },
            // Every one is a little less likely than the one before it, and none is less than
            // impossible.
            score: f64::from((10 - position).max(0)) / 10.0,
        };
        let suggestions = (0..operation.limit.unwrap_or(3)).map(suggestion).collect();
        Ok(AddressSuggestions { suggestions })
    }
}
