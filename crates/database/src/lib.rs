//! Every table, and the one way to reach a practice's rows.
//!
//! ```no_run
//! use openrunic_database::{Database, Filter, Order, tables::scheduling::Appointment};
//! use uuid::Uuid;
//!
//! # async fn today(address: &str, id: Uuid, patient: Uuid) -> Result<(), openrunic_database::Error> {
//! let database = Database::at(address)?;
//! let practice = database.practice(id).await?;
//! let theirs = Filter::default().is("patientId", patient);
//! let next: Vec<Appointment> = practice.list(&theirs, &[Order::Rising("start")], 0..5).await?;
//! practice.commit().await?;
//! # Ok(())
//! # }
//! ```

mod address;
pub mod audit;
mod day;
pub mod demo;
mod encryption;
mod error;
mod filter;
mod migrate;
mod session;
pub mod tables;
#[cfg(feature = "testing")]
pub mod testing;

pub use error::Error;
pub use filter::{Filter, Order};
pub use migrate::Migrated;
pub use session::{Database, Practice};

/// Bytes as lower case hexadecimal, which is how a hash is written everywhere here.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
