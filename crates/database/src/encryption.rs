//! An encrypted way to the database.

use std::{
    io,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};

use rustls::{
    ClientConfig,
    pki_types::{AlgorithmIdentifier, ServerName, alg_id},
};
use sha2::{Digest, Sha256, Sha384, Sha512};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio_postgres::tls::{ChannelBinding, MakeTlsConnect, TlsConnect, TlsStream};
use tokio_rustls::{TlsConnector, client};

/// Encrypts connections.
#[derive(Clone)]
pub(crate) struct Encryption(Arc<ClientConfig>);

impl Encryption {
    pub fn new(config: ClientConfig) -> Self {
        Self(Arc::new(config))
    }
}

impl<S> MakeTlsConnect<S> for Encryption
where
    S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
{
    type Stream = Encrypted<S>;
    type TlsConnect = Handshake;
    type Error = io::Error;

    fn make_tls_connect(&mut self, host: &str) -> io::Result<Handshake> {
        Ok(Handshake {
            connector: Arc::clone(&self.0).into(),
            host: host.to_owned(),
        })
    }
}

/// What it takes to encrypt one connection.
pub(crate) struct Handshake {
    connector: TlsConnector,
    /// Who has to be on the other side.
    host: String,
}

impl<S> TlsConnect<S> for Handshake
where
    S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
{
    type Stream = Encrypted<S>;
    type Error = io::Error;
    type Future = Pin<Box<dyn Future<Output = io::Result<Encrypted<S>>> + Send>>;

    fn connect(self, stream: S) -> Self::Future {
        Box::pin(async move {
            let host = ServerName::try_from(self.host).map_err(io::Error::other)?;
            let stream = self.connector.connect(host, stream).await?;
            Ok(Encrypted(stream))
        })
    }
}

/// An encrypted connection.
pub(crate) struct Encrypted<S>(client::TlsStream<S>);

impl<S> TlsStream for Encrypted<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    fn channel_binding(&self) -> ChannelBinding {
        let (_, session) = self.0.get_ref();
        let shown = session.peer_certificates().and_then(|shown| shown.first());
        let fingerprint = shown.and_then(|certificate| fingerprint(certificate));
        fingerprint.map_or_else(ChannelBinding::none, ChannelBinding::tls_server_end_point)
    }
}

impl<S> AsyncRead for Encrypted<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(context, into)
    }
}

impl<S> AsyncWrite for Encrypted<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(context, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(context)
    }
}

/// The hash of the certificate that goes into the proof of the password, so that the proof is good for this
/// server only. Section 4.1 of RFC 5929 takes the hash that the certificate was signed with. Some are
/// signed without one, and then the proof is made without this.
fn fingerprint(certificate: &[u8]) -> Option<Vec<u8>> {
    let signed_with = signed_with(certificate)?;
    let is_it = |it: &[u8]| it == signed_with || it.strip_suffix(&NULL) == Some(signed_with);
    let is = |one_of: [AlgorithmIdentifier; 3]| one_of.iter().any(|it| is_it(it));
    if is([
        alg_id::ECDSA_SHA256,
        alg_id::RSA_PKCS1_SHA256,
        alg_id::RSA_PSS_SHA256,
    ]) {
        Some(Sha256::digest(certificate).to_vec())
    } else if is([
        alg_id::ECDSA_SHA384,
        alg_id::RSA_PKCS1_SHA384,
        alg_id::RSA_PSS_SHA384,
    ]) {
        Some(Sha384::digest(certificate).to_vec())
    } else if is([
        alg_id::ECDSA_SHA512,
        alg_id::RSA_PKCS1_SHA512,
        alg_id::RSA_PSS_SHA512,
    ]) {
        Some(Sha512::digest(certificate).to_vec())
    } else {
        None
    }
}

/// The parameter of an RSA signature, which says nothing. Some certificates leave it out.
const NULL: [u8; 2] = [5, 0];

/// How a certificate was signed. There are three things in it: what is signed, how, and the signature.
fn signed_with(certificate: &[u8]) -> Option<&[u8]> {
    let (inside, _) = first(certificate)?;
    let (_, after) = first(inside)?;
    let (how, _) = first(after)?;
    Some(how)
}

/// What is in the first thing here, and what comes after it. It starts with a byte that says what it is, and
/// then comes its length. One of 128 bytes or more has the number of bytes that the length takes in its place.
fn first(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let (&[_, length], rest) = bytes.split_first_chunk()?;
    if length < 0x80 {
        return rest.split_at_checked(length.into());
    }
    let (length, rest) = rest.split_at_checked((length & 0x7f).into())?;
    let length = length
        .iter()
        .fold(0, |length, byte| length << 8 | usize::from(*byte));
    rest.split_at_checked(length)
}
