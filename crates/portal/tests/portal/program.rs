//! The program itself: how it starts, says that it is well, and ends.

use std::env;
use std::io::{BufRead, BufReader};
use std::process::{Command, Output, Stdio};

/// The program with this argument and these settings. Of what is set around the tests it only knows where a
/// measurement of them writes what has run.
fn program(argument: Option<&str>, settings: &[(&str, &str)]) -> Command {
    const MEASURED: &str = "LLVM_PROFILE_FILE";
    let mut program = Command::new(env!("CARGO_BIN_EXE_openrunic-portal"));
    program
        .env_clear()
        .args(argument)
        .envs(env::var_os(MEASURED).map(|file| (MEASURED, file)))
        .envs(settings.iter().copied());
    program
}

fn says(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[test]
fn it_serves_and_says_that_it_is_well_until_it_is_told_to_end() {
    let desk = ("OPENRUNIC_ENV", "development");
    let settings = [desk, ("HOSTNAME", "127.0.0.1"), ("PORT", "0")];
    let mut server = program(None, &settings)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut log = BufReader::new(server.stderr.take().unwrap())
        .lines()
        .map(Result::unwrap);
    // On somebody's own desk it starts without a key, and says what comes of that.
    let remark = log.next().unwrap();
    assert!(
        remark.starts_with("SESSION_COOKIE_SECRET is not set, so this server has made up a key"),
        "{remark}"
    );
    let address = log.next().unwrap();
    let port = address.strip_prefix("listening on 127.0.0.1:").unwrap();

    let health = || {
        let settings = [desk, ("PORT", port)];
        program(Some("health"), &settings).output().unwrap()
    };
    let well = health();
    assert!(well.status.success(), "{}", says(&well));

    let told = Command::new("kill")
        .args(["-TERM", &server.id().to_string()])
        .status()
        .unwrap();
    assert!(told.success());
    assert!(
        server.wait().unwrap().success(),
        "a container that is stopped has not failed"
    );
    let gone = health();
    assert_eq!(gone.status.code(), Some(1));
    assert!(!says(&gone).is_empty());
}

#[test]
fn it_does_not_start_with_something_it_cannot_use() {
    for (argument, settings, why) in [
        (None, &[][..], "SESSION_COOKIE_SECRET"),
        (None, &[("PORT", "many")][..], "PORT"),
        (
            None,
            &[
                ("OPENRUNIC_ENV", "test"),
                ("OPENRUNIC_API_INTERNAL_URL", "api"),
            ][..],
            "OPENRUNIC_API_INTERNAL_URL",
        ),
        (
            Some("--health"),
            &[("OPENRUNIC_ENV", "development")][..],
            "The only argument there is is `health`.",
        ),
    ] {
        let output = program(argument, settings).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{why}");
        assert!(says(&output).contains(why), "{}", says(&output));
    }
}
