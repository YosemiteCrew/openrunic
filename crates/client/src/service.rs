//! A service of the practice that hears or speaks in place of the device.

use crate::text::trimmed;

/// Where what is said goes, and what the practice has agreed about it.
///
/// Speech about a patient only leaves the device to a service whose address is known and for which
/// an agreement is named. Without both there is no [`Service`], and the device does the work or
/// nobody does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    /// The address of the service.
    pub endpoint: String,
    /// The agreement that covers it, and who answers for it.
    pub agreement: String,
    /// The languages it was set up for.
    pub languages: Vec<String>,
}

impl Service {
    /// Reads what the page says about the service. `languages` are tags with commas between them.
    #[must_use]
    pub fn read(endpoint: &str, agreement: &str, languages: &str) -> Option<Self> {
        let languages: Vec<String> = languages
            .split(',')
            .map(trimmed)
            .filter(|tag| !tag.is_empty())
            .map(str::to_owned)
            .collect();
        let is_named = !trimmed(endpoint).is_empty() && !trimmed(agreement).is_empty();
        (is_named && !languages.is_empty()).then(|| Self {
            endpoint: endpoint.to_owned(),
            agreement: agreement.to_owned(),
            languages,
        })
    }
}
