use url::{Host, Url};

/// How far away the computer is that an address on the web leads to, the nearest first.
///
/// Only the address is looked at. What cannot be shown to be inside is taken to be outside. The other way round, a public
/// address could pass for one that needs no https, or no agreement.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Place {
    /// The one that asks.
    ThisComputer,
    /// Another one in the practice's own network.
    OwnNetwork,
    /// Any other.
    Outside,
}

impl Place {
    /// Where this address leads.
    #[must_use]
    pub fn of(address: &Url) -> Self {
        match address.host() {
            Some(Host::Domain("localhost")) => Self::ThisComputer,
            Some(Host::Ipv4(number)) if number.is_loopback() => Self::ThisComputer,
            Some(Host::Ipv6(number)) if number.is_loopback() => Self::ThisComputer,
            Some(Host::Ipv4(number)) if number.is_private() => Self::OwnNetwork,
            // A name without a dot is another container, or another machine in the same building. The two endings are only
            // ever given out inside a network.
            Some(Host::Domain(name))
                if !name.contains('.')
                    || name.ends_with(".local")
                    || name.ends_with(".internal") =>
            {
                Self::OwnNetwork
            }
            _ => Self::Outside,
        }
    }
}

/// Whether nobody beyond this place can read or change what travels to an address and back: it begins with `https://`, or
/// with `http://` and leads no further.
#[must_use]
pub fn is_https_or_within(address: &str, place: Place) -> bool {
    Url::parse(address).is_ok_and(|url| match url.scheme() {
        "https" => true,
        "http" => Place::of(&url) <= place,
        _ => false,
    })
}
