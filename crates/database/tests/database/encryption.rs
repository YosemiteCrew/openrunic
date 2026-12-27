//! A connection that is encrypted, to a server that can prove who it is and to some that cannot.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use openrunic_database::{Database, testing};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional},
    net::{TcpListener, TcpStream},
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        ServerConfig,
        crypto::aws_lc_rs::default_provider,
        pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    },
};
use uuid::Uuid;

/// The Postgres for tests with encryption in front of it, which it does not have itself.
struct Encrypted {
    /// Where it is, without saying how to connect.
    address: String,
    folder: PathBuf,
}

/// A certificate for this name with its key, made in this folder.
fn certificate(folder: &Path, name: &str) -> (CertificateDer<'static>, PrivateKeyDer<'static>) {
    let request = format!(
        "[req]\nprompt = no\ndistinguished_name = who\nx509_extensions = what\n\
         [who]\nCN = {name}\n[what]\nsubjectAltName = DNS:{name}\n"
    );
    fs::write(folder.join("request"), request).unwrap();
    let made = Command::new("openssl")
        .args("req -x509 -config request -newkey rsa:2048 -nodes -days 1".split(' '))
        .args(["-keyout", "key", "-out", "certificate"])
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

impl Encrypted {
    /// Starts one that shows a certificate for this name.
    async fn named(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("openrunic {}", Uuid::now_v7()));
        fs::create_dir(&folder).unwrap();
        let (certificate, key) = certificate(&folder, name);
        let config = ServerConfig::builder_with_provider(Arc::new(default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate], key)
            .unwrap();
        let acceptor = TlsAcceptor::from(Arc::new(config));

        let address = testing::address(testing::APPLICATION).await.unwrap();
        let (login, rest) = address.split_once('@').unwrap();
        let (server, database) = rest.split_once('/').unwrap();
        let (server, listener) = (
            server.to_owned(),
            TcpListener::bind("127.0.0.1:0").await.unwrap(),
        );
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut client, _)) = listener.accept().await {
                let (acceptor, server) = (acceptor.clone(), server.clone());
                tokio::spawn(async move {
                    // Whoever wants encryption says so first, in the clear, and waits for a yes.
                    let mut question = [0; 8];
                    client.read_exact(&mut question).await?;
                    client.write_all(b"S").await?;
                    let mut client = acceptor.accept(client).await?;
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
