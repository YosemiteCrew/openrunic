//! Stock quantities, carried exactly.
//!
//! Some units are fractional. Receive 0.3 mL and remove 0.1 and 0.2, and binary floating point
//! leaves -2.78e-17 rather than zero - which reads as a loss, as a variance against a shelf that is
//! correct, and as a reason to reorder. A stockroom chasing a discrepancy of minus two hundred and
//! seventy-eight quintillionths of a millilitre is a stockroom that stops believing the reports.
//!
//! So a quantity is a whole number of millionths of a unit, which is also what the column it is
//! stored in holds. Six places is far below any real dispensing precision - the smallest thing
//! anyone measures here is a hundredth of a millilitre - and integers add up the same in any order.

use std::{fmt, iter::Sum};

use serde::{Serialize, Serializer};

/// Millionths in one unit.
const PER_UNIT: u64 = 1_000_000;

/// How much of something, in its stock unit. Never negative, and exact to six decimal places.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Quantity(u64);

/// Why a figure is not a stock quantity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuantityError {
    /// Below zero, or not a number at all.
    NotAnAmount,
    /// Finer than six decimal places, so it would become something else in the column.
    TooFine,
    /// More than can be carried exactly.
    TooLarge,
}

impl fmt::Display for QuantityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotAnAmount => "must be zero or more",
            Self::TooFine => "must be a whole number of six-decimal stock units",
            Self::TooLarge => "is too large to carry as a stock quantity at six decimal places",
        })
    }
}

impl std::error::Error for QuantityError {}

impl Quantity {
    /// Nothing.
    pub const ZERO: Self = Self(0);

    /// The most this system carries: about nine billion units.
    ///
    /// The column would take a hundred times more. A browser would not: it counts in floating point,
    /// and this many millionths is the last whole number it can tell from the next.
    pub const MAX: Self = Self((1 << 53) - 1);

    /// A whole number of units.
    #[must_use]
    pub const fn units(units: u32) -> Self {
        Self(units as u64 * PER_UNIT)
    }

    /// A stored quantity, as a whole number of millionths.
    ///
    /// # Errors
    ///
    /// [`QuantityError`] when it is negative or more than [`Quantity::MAX`].
    pub fn from_millionths(millionths: i64) -> Result<Self, QuantityError> {
        let millionths = u64::try_from(millionths).map_err(|_| QuantityError::NotAnAmount)?;
        Self(millionths).bounded()
    }

    /// The quantity as a whole number of millionths, for storing.
    #[must_use]
    pub const fn millionths(self) -> i64 {
        // Always in range: even a sum is no more than a `Balance` holds.
        self.0.cast_signed()
    }

    /// A figure exactly as given.
    ///
    /// # Errors
    ///
    /// [`QuantityError`] when it could not be stored unchanged. A figure somebody can still correct
    /// is refused rather than rounded.
    pub fn exact(figure: f64) -> Result<Self, QuantityError> {
        let nearest = Self::nearest(figure)?;
        if nearest.as_f64() == figure {
            Ok(nearest)
        } else {
            Err(QuantityError::TooFine)
        }
    }

    /// A figure rounded to the nearest millionth.
    ///
    /// # Errors
    ///
    /// [`QuantityError`] when it is negative, not a number, or more than [`Quantity::MAX`].
    pub fn nearest(figure: f64) -> Result<Self, QuantityError> {
        if figure.is_nan() || figure < 0.0 {
            return Err(QuantityError::NotAnAmount);
        }
        // A cast saturates, so an infinite figure is refused by the bound like any other.
        Self((figure * PER_UNIT as f64).round() as u64).bounded()
    }

    /// This much, that many times.
    ///
    /// # Errors
    ///
    /// [`QuantityError`] when the answer could not be stored unchanged.
    pub fn times(self, count: Self) -> Result<Self, QuantityError> {
        let product = u128::from(self.0) * u128::from(count.0);
        if product % u128::from(PER_UNIT) != 0 {
            return Err(QuantityError::TooFine);
        }
        Self::from_wide(product / u128::from(PER_UNIT))
    }

    pub(crate) fn from_wide(millionths: u128) -> Result<Self, QuantityError> {
        let millionths = u64::try_from(millionths).map_err(|_| QuantityError::TooLarge)?;
        Self(millionths).bounded()
    }

    pub(crate) const fn wide(self) -> u128 {
        self.0 as u128
    }

    /// What is left after taking some away, and nothing rather than less than nothing.
    #[must_use]
    pub const fn less(self, taken: Self) -> Self {
        Self(self.0.saturating_sub(taken.0))
    }

    fn bounded(self) -> Result<Self, QuantityError> {
        if self > Self::MAX {
            Err(QuantityError::TooLarge)
        } else {
            Ok(self)
        }
    }

    fn as_f64(self) -> f64 {
        self.0 as f64 / PER_UNIT as f64
    }
}

impl Sum for Quantity {
    fn sum<I: Iterator<Item = Self>>(quantities: I) -> Self {
        quantities.map(Balance::from).sum::<Balance>().available()
    }
}

/// What a ledger adds up to, which a back-dated entry can take below zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Balance(i64);

impl Balance {
    /// Adds what arrived.
    #[must_use]
    pub const fn plus(self, quantity: Quantity) -> Self {
        Self(self.0.saturating_add(quantity.millionths()))
    }

    /// Takes away what left.
    #[must_use]
    pub const fn minus(self, quantity: Quantity) -> Self {
        Self(self.0.saturating_sub(quantity.millionths()))
    }

    /// True when more left than arrived.
    #[must_use]
    pub const fn is_negative(self) -> bool {
        self.0 < 0
    }

    /// How far this balance is above another, and nothing when it is not.
    pub(crate) fn since(self, other: Self) -> Quantity {
        Self(self.0.saturating_sub(other.0)).available()
    }

    /// What is there to take, which is nothing when the balance is below zero.
    #[must_use]
    pub fn available(self) -> Quantity {
        u64::try_from(self.0).map_or(Quantity::ZERO, Quantity)
    }
}

impl From<Quantity> for Balance {
    fn from(quantity: Quantity) -> Self {
        Self::default().plus(quantity)
    }
}

impl Sum for Balance {
    fn sum<I: Iterator<Item = Self>>(balances: I) -> Self {
        Self(balances.fold(0, |total, balance| total.saturating_add(balance.0)))
    }
}

/// Written the way a person writes it: `20`, `0.3`, `-4`.
fn write(f: &mut fmt::Formatter<'_>, sign: &str, millionths: u64) -> fmt::Result {
    let (units, rest) = (millionths / PER_UNIT, millionths % PER_UNIT);
    if rest == 0 {
        return write!(f, "{sign}{units}");
    }
    write!(
        f,
        "{sign}{units}.{}",
        format!("{rest:06}").trim_end_matches('0')
    )
}

impl fmt::Display for Quantity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write(f, "", self.0)
    }
}

impl fmt::Display for Balance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write(f, if self.0 < 0 { "-" } else { "" }, self.0.unsigned_abs())
    }
}

/// A JSON number, and a whole one when it is whole.
fn number<S: Serializer>(serializer: S, millionths: i64) -> Result<S::Ok, S::Error> {
    let per_unit = PER_UNIT.cast_signed();
    if millionths % per_unit == 0 {
        serializer.serialize_i64(millionths / per_unit)
    } else {
        serializer.serialize_f64(millionths as f64 / per_unit as f64)
    }
}

impl Serialize for Quantity {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        number(serializer, self.millionths())
    }
}

impl Serialize for Balance {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        number(serializer, self.0)
    }
}
