//! A connection that is encrypted, to a server that can prove who it is and to some that cannot.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use base64::prelude::{BASE64_STANDARD, Engine};
use openrunic_database::{Database, testing};
use sha2::{Digest, Sha256, Sha384, Sha512};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional},
    net::{TcpListener, TcpStream},
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        ServerConfig, SignatureScheme,
        crypto::aws_lc_rs::{default_provider, sign::any_supported_type},
        pki_types::{CertificateDer, PrivateKeyDer, alg_id::RSA_PKCS1_SHA256, pem::PemObject},
    },
    server,
};
use uuid::Uuid;

/// The Postgres for tests with encryption in front of it, which it does not have itself.
struct Encrypted {
    /// Where it is, without saying how to connect.
    address: String,
    folder: PathBuf,
}

/// A certificate for this name with its key, made in this folder with this kind of key and signature.
fn certificate(
    folder: &Path,
    name: &str,
    kind: &str,
) -> (CertificateDer<'static>, PrivateKeyDer<'static>) {
    let request = format!(
        "[req]\nprompt = no\ndistinguished_name = who\nx509_extensions = what\n\
         [who]\nCN = {name}\n[what]\nsubjectAltName = DNS:{name}\n"
    );
    fs::write(folder.join("request"), request).unwrap();
    let made = Command::new("openssl")
        .args("req -x509 -config request -nodes -days 1 -keyout key -out certificate".split(' '))
        .args(kind.split(' '))
        .current_dir(folder)
        .output()
        .expect("this test makes its certificates with the openssl command");
    let said = String::from_utf8_lossy(&made.stderr);
    assert!(made.status.success(), "{said}");
    (
        CertificateDer::from_pem_file(folder.join("certificate")).unwrap(),
        PrivateKeyDer::from_pem_file(folder.join("key")).unwrap(),
    )
}

/// The same certificate, signed anew without the parameter of its signature. It says nothing, and some leave it out.
fn without_parameter(
    certificate: &CertificateDer<'_>,
    key: &PrivateKeyDer<'_>,
) -> CertificateDer<'static> {
    let of = |length: u8| [&[0x30, length], &RSA_PKCS1_SHA256[..length.into()]].concat();
    let (with, without) = (of(13), of(11));
    let length = u16::from_be_bytes([certificate[6], certificate[7]]);
    let inside = &certificate[8..][..length.into()];
    let at = inside.windows(with.len()).position(|part| part == with);
    let (before, after) = inside.split_at(at.unwrap());
    let inside = long(0x30, &[before, &without, &after[with.len()..]].concat());
    let key = any_supported_type(key).unwrap();
    let signer = key.choose_scheme(&[SignatureScheme::RSA_PKCS1_SHA256]);
    let signature = signer.unwrap().sign(&inside).unwrap();
    let signature = long(3, &[&[0], &*signature].concat());
    long(0x30, &[inside, without, signature].concat()).into()
}

/// One thing in a certificate, of a length that takes two bytes.
fn long(kind: u8, inside: &[u8]) -> Vec<u8> {
    let [high, low] = u16::try_from(inside.len()).unwrap().to_be_bytes();
    [&[kind, 0x82, high, low], inside].concat()
}

fn acceptor(certificate: CertificateDer<'static>, key: PrivateKeyDer<'static>) -> TlsAcceptor {
    let config = ServerConfig::builder_with_provider(Arc::new(default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key)
        .unwrap();
    TlsAcceptor::from(Arc::new(config))
}

/// Whoever wants encryption says so first, in the clear, and waits for a yes.
async fn encrypt(
    mut client: TcpStream,
    acceptor: &TlsAcceptor,
) -> io::Result<server::TlsStream<TcpStream>> {
    let mut question = [0; 8];
    client.read_exact(&mut question).await?;
    client.write_all(b"S").await?;
    acceptor.accept(client).await
}

fn folder() -> PathBuf {
    let folder = env::temp_dir().join(format!("openrunic {}", Uuid::now_v7()));
    fs::create_dir(&folder).unwrap();
    folder
}

impl Encrypted {
    /// Starts one that shows a certificate for this name.
    async fn named(name: &str) -> Self {
        let folder = folder();
        let (certificate, key) = certificate(&folder, name, "-newkey rsa:2048");
        let acceptor = acceptor(certificate, key);
        let address = testing::address(testing::APPLICATION).await.unwrap();
        let (login, rest) = address.split_once('@').unwrap();
        let (server, database) = rest.split_once('/').unwrap();
        let (server, listener) = (
            server.to_owned(),
            TcpListener::bind("127.0.0.1:0").await.unwrap(),
        );
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                let (acceptor, server) = (acceptor.clone(), server.clone());
                tokio::spawn(async move {
                    let mut client = encrypt(client, &acceptor).await?;
                    let mut server = TcpStream::connect(server).await?;
                    copy_bidirectional(&mut client, &mut server).await
                });
            }
        });
        Self {
            address: format!("{login}@localhost:{port}/{database}"),
            folder,
        }
    }

    /// Asks a client to believe the certificate of this one. A space has to be written this way in an
    /// address.
    fn authority(&self) -> String {
        let file = self.folder.join("certificate").display().to_string();
        format!("&sslrootcert={}", file.replace(' ', "%20"))
    }

    async fn ping(&self, options: &str) -> Result<(), String> {
        let database = Database::at(&format!("{}{options}", self.address)).unwrap();
        database.ping().await.map_err(|error| error.to_string())
    }
}

impl Drop for Encrypted {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

#[tokio::test]
async fn a_server_that_proves_who_it_is_gets_a_connection() {
    let server = Encrypted::named("localhost").await;
    let authority = server.authority();
    // Naming the authority is asking for encryption.
    assert_eq!(server.ping(&authority).await, Ok(()));
    for mode in ["prefer", "require", "verify-ca", "verify-full"] {
        let options = format!("{authority}&sslmode={mode}");
        assert_eq!(server.ping(&options).await, Ok(()), "{mode}");
    }
}

#[tokio::test]
async fn a_server_that_does_not_gets_none() {
    let server = Encrypted::named("localhost").await;
    let another = Encrypted::named("db.example.com").await;
    for (what, server, options) in [
        ("a stranger", &server, "&sslmode=require".to_owned()),
        ("somebody else's certificate", &server, another.authority()),
        (
            "a certificate for another name",
            &another,
            another.authority(),
        ),
    ] {
        let refused = server.ping(&options).await.unwrap_err();
        assert!(
            refused.contains("invalid peer certificate"),
            "{what}: {refused}"
        );
    }
}

/// Reads what a client says next. Only the first thing it says has no letter in front.
async fn hear(client: &mut server::TlsStream<TcpStream>, is_first: bool) -> io::Result<String> {
    if !is_first {
        assert_eq!(client.read_u8().await?, b'p');
    }
    let mut said = vec![0; client.read_u32().await? as usize - 4];
    client.read_exact(&mut said).await?;
    Ok(String::from_utf8_lossy(&said).into_owned())
}

/// Goes on with the question for the password: with step 10 or 11.
async fn ask(client: &mut server::TlsStream<TcpStream>, step: u32, words: &str) -> io::Result<()> {
    client.write_u8(b'R').await?;
    client.write_u32(words.len() as u32 + 8).await?;
    client.write_u32(step).await?;
    client.write_all(words.as_bytes()).await?;
    client.flush().await
}

/// What a client binds the proof of its password to when the server shows this certificate. This is the first half of what
/// Postgres and its clients say to each other.
async fn bound_to(certificate: &CertificateDer<'static>, key: PrivateKeyDer<'static>) -> Vec<u8> {
    let folder = folder();
    let shown = BASE64_STANDARD.encode(certificate);
    let shown = format!("-----BEGIN CERTIFICATE-----\n{shown}\n-----END CERTIFICATE-----\n");
    fs::write(folder.join("certificate"), shown).unwrap();
    let acceptor = acceptor(certificate.clone(), key);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (client, _) = listener.accept().await?;
        let client = &mut encrypt(client, &acceptor).await?;
        hear(client, true).await?;
        ask(client, 10, "SCRAM-SHA-256-PLUS\0SCRAM-SHA-256\0\0").await?;
        let answer = hear(client, false).await?;
        let (_, number) = answer.split_once(",r=").unwrap();
        ask(client, 11, &format!("r={number}1,s=c2FsdA==,i=1")).await?;
        hear(client, false).await
    });

    let authority = folder.join("certificate").display().to_string();
    let (word, authority) = (Uuid::now_v7(), authority.replace(' ', "%20"));
    let address = format!("postgres://me:{word}@localhost:{port}/any?sslrootcert={authority}");
    let refused = Database::at(&address).unwrap().ping().await;
    refused.expect_err("this server says nothing about the proof");
    fs::remove_dir_all(&folder).unwrap();

    let proof = server.await.unwrap().unwrap();
    let bound = proof.split(',').next().unwrap().strip_prefix("c=").unwrap();
    BASE64_STANDARD.decode(bound).unwrap()
}

/// A certificate of this kind for the server of these tests.
fn of_this_computer(kind: &str) -> (CertificateDer<'static>, PrivateKeyDer<'static>) {
    let folder = folder();
    let made = certificate(&folder, "localhost", kind);
    fs::remove_dir_all(&folder).unwrap();
    made
}

/// Somebody in between who shows another certificate can do nothing with the proof.
#[tokio::test]
async fn the_proof_of_the_password_is_good_for_the_certificate_of_the_server_only() {
    type Hash = fn(&[u8]) -> Vec<u8>;
    let hashes: [(&str, Hash); 3] = [
        ("sha256", |it| Sha256::digest(it).to_vec()),
        ("sha384", |it| Sha384::digest(it).to_vec()),
        ("sha512", |it| Sha512::digest(it).to_vec()),
    ];
    for (name, hash) in hashes {
        for key in [
            "-newkey rsa:2048",
            "-newkey rsa:2048 -sigopt rsa_padding_mode:pss -sigopt rsa_pss_saltlen:-1",
            "-newkey ec -pkeyopt ec_paramgen_curve:P-256",
        ] {
            let (certificate, its_key) = of_this_computer(&format!("{key} -{name}"));
            let bound = bound_to(&certificate, its_key).await;
            let expected = [b"p=tls-server-end-point,,", &*hash(&certificate)].concat();
            assert_eq!(bound, expected, "{key} -{name}");
        }
    }
}

#[tokio::test]
async fn a_certificate_that_leaves_out_the_parameter_of_its_signature_is_part_of_the_proof() {
    let (certificate, key) = of_this_computer("-newkey rsa:2048 -sha256");
    let certificate = without_parameter(&certificate, &key);
    let bound = bound_to(&certificate, key).await;
    let hash = Sha256::digest(&certificate);
    assert_eq!(bound, [b"p=tls-server-end-point,,", &*hash].concat());
}

#[tokio::test]
async fn a_certificate_that_is_signed_without_a_hash_is_no_part_of_the_proof() {
    let (certificate, key) = of_this_computer("-newkey ed25519");
    assert_eq!(bound_to(&certificate, key).await, b"n,,");
}
