//! Where the database is, and whether the way to it is encrypted.

use std::{path::Path, sync::Arc};

use percent_encoding::percent_decode_str;
use rustls::{ClientConfig, RootCertStore, crypto::aws_lc_rs::default_provider};
use rustls_native_certs::{load_certs_from_paths, load_native_certs};
use tokio_postgres::config::{Config, SslMode};
use tokio_postgres_rustls::MakeRustlsConnect;

use crate::Error;

/// An address, read into what it takes to connect.
pub(crate) struct Address {
    pub config: Config,
    /// How to encrypt the connection, when the address asks for that.
    pub tls: Option<MakeRustlsConnect>,
}

impl Address {
    /// Reads the address.
    ///
    /// The connection is encrypted when the address says so with `sslmode` or `sslrootcert`, and
    /// then the server has to prove who it is. There is no way to ask for encryption without that:
    /// it would look safe and stop nobody. A certificate from a private authority is named with
    /// `sslrootcert`, which is a file.
    ///
    /// No message repeats any part of the address, because there is a password in it.
    pub fn read(address: &str) -> Result<Self, Error> {
        let refuse = |problem: &str| Err(Error::Address(problem.to_owned()));
        let (server, options) = address.split_once('?').unwrap_or((address, ""));
        if !["postgres://", "postgresql://"]
            .iter()
            .any(|scheme| server.starts_with(scheme))
        {
            return refuse("has to start with postgres:// or postgresql://");
        }

        let (mut kept, mut mode, mut authority) = (Vec::new(), None, None);
        for option in options.split('&').filter(|option| !option.is_empty()) {
            match option.split_once('=') {
                Some(("sslmode", value)) => mode = Some(value),
                Some(("sslrootcert", value)) => authority = Some(value),
                // The tables are always in this one.
                Some(("schema", "public")) => {}
                Some(("application_name" | "connect_timeout" | "options", _)) => kept.push(option),
                _ => {
                    return refuse(
                        "has an option that is not known; those that are: application_name, \
                         connect_timeout, options, schema=public, sslmode, sslrootcert",
                    );
                }
            }
        }
        let tls = match mode {
            None if authority.is_none() => None,
            Some("disable") => None,
            None | Some("prefer" | "require" | "verify-ca" | "verify-full") => {
                Some(encrypted(authority)?)
            }
            Some(_) => {
                return refuse("has an sslmode that is not known; use disable or verify-full");
            }
        };

        // The host comes after the last `@`. Those before it are part of a password that was pasted in
        // as it is, and the driver would stop at the first.
        let mut parts: Vec<_> = server.splitn(4, '/').map(str::to_owned).collect();
        if let Some(server) = parts.get_mut(2) {
            let extra = server.matches('@').count().saturating_sub(1);
            *server = server.replacen('@', "%40", extra);
        }
        let address = format!("{}?{}", parts.join("/"), kept.join("&"));
        let Ok(mut config) = address.parse::<Config>() else {
            return refuse("is not one");
        };
        config.ssl_mode(if tls.is_some() {
            SslMode::Require
        } else {
            SslMode::Disable
        });
        Ok(Self { config, tls })
    }
}

/// What it takes to encrypt: the authorities to believe about who a server is.
fn encrypted(authority: Option<&str>) -> Result<MakeRustlsConnect, Error> {
    let refuse = |problem: &str| Error::Address(problem.to_owned());
    let found = match authority {
        Some(file) => {
            let file = percent_decode_str(file).decode_utf8_lossy();
            load_certs_from_paths(Some(Path::new(file.as_ref())), None)
        }
        None => load_native_certs(),
    };
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(found.certs);
    if roots.is_empty() {
        return Err(refuse(match authority {
            Some(_) => "names a sslrootcert without a certificate in it",
            None => "asks for encryption, and this machine has no certificates to check against",
        }));
    }
    let config = ClientConfig::builder_with_provider(Arc::new(default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|_| refuse("asks for encryption, which is not available"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(MakeRustlsConnect::new(config))
}
