//! What a page asks for, what it is answered, and what goes wrong on it.

use crate::support::{hasty, on, on_server, page, site, why};
use openrunic_browser_tests::{
    Answer, Request, Situation, StandIn, button, exactly, matching, selector, text,
};
use serde_json::json;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};

#[test]
fn whatever_goes_wrong_on_a_page_is_a_failure() {
    let nobody = StandIn::start(|_| Answer::BreaksOff).unwrap().address();
    for (markup, problem) in [
        (
            "<script>throw new Error('no such patient')</script>".to_owned(),
            "a script failed: Error: no such patient",
        ),
        (
            "<script>Promise.reject(new Error('too late'))</script>".to_owned(),
            "a script failed: Error: too late",
        ),
        (
            "<script>throw 'only words'</script>".to_owned(),
            "a script failed: only words",
        ),
        (
            "<script>console.error('no',{a:1},7,null,new Error('x'))</script>".to_owned(),
            "an error in the console: no Object 7 null Error: x",
        ),
        (
            "<script>console.assert(1==2,'not the same')</script>".to_owned(),
            "an error in the console: not the same",
        ),
        (
            "<script>alert('Sure?')</script>".to_owned(),
            "the browser asked in the page's place: Sure?",
        ),
        (
            "<img src=/missing.png>".to_owned(),
            "/missing.png answered 404",
        ),
        (
            format!("<img src={nobody}/x.png>"),
            "/x.png was not answered: net::ERR_CONNECTION_REFUSED",
        ),
        (
            "<meta http-equiv=content-security-policy content=\"script-src 'none'\"><script>1</script>"
                .to_owned(),
            "the browser reports an error: ",
        ),
    ] {
        let pages = StandIn::start(move |request: &Request| match request.address.as_str() {
            "/" => page(&markup),
            _ => Answer::json(404, &json!({})),
        });
        on_server(&pages.unwrap(), Situation::default(), |page| {
            page.open("/").unwrap();
            let why = why(page.is_well());
            assert!(why.contains(problem), "{problem}: {why}");
            // It is told once.
            page.is_well().unwrap();
        });
    }
}

#[test]
fn a_page_without_a_problem_is_well() {
    let markup =
        "<button onclick=\"console.log('x');console.warn('y');location='/two'\">On</button>
        <script>onbeforeunload=event=>event.preventDefault();fetch('/slow').catch(()=>{})</script>";
    let pages = StandIn::start(move |request: &Request| match request.address.as_str() {
        "/" => page(markup),
        "/two" => page("<h1>Two</h1>"),
        _ => {
            std::thread::sleep(std::time::Duration::from_secs(1));
            Answer::json(200, &json!({}))
        }
    });
    on_server(&pages.unwrap(), Situation::default(), |page| {
        page.open("/").unwrap();
        // The page asks whether to leave, and what it was still waiting for is taken back.
        page.press(&button("On")).unwrap();
        page.sees(&text("Two")).unwrap();
        page.is_well().unwrap();
    });
}

#[test]
fn whoever_is_asked_before_they_leave_a_page_can_stay() {
    const PAGES: &[(&str, &str)] = &[
        (
            "/",
            "<button onclick=\"location='/two'\">On</button>
             <script>asked=0;onbeforeunload=event=>{asked++;event.preventDefault()}</script>",
        ),
        ("/two", "<h1>Two</h1>"),
    ];
    on_server(&site(PAGES), Situation::default(), |page| {
        page.open("/").unwrap();
        page.stays_when_asked(true);
        page.press(&button("On")).unwrap();
        page.wait_until("the browser has asked", |page| {
            Ok(page.evaluate("asked")? == 1)
        })
        .unwrap();
        page.sees(&button("On")).unwrap();
        page.stays_when_asked(false);
        page.press(&button("On")).unwrap();
        page.sees(&text("Two")).unwrap();
        page.is_well().unwrap();
    });
}

#[test]
fn a_problem_a_test_expects_is_none() {
    let markup = "<script>console.error('known 1');console.error('known 2')</script>";
    on(markup, |page| {
        page.tolerates("KNOWN 1").unwrap();
        assert_eq!(why(page.is_well()), "an error in the console: known 2");
    });
    on(markup, |page| {
        page.tolerates(matching(r"known \d")).unwrap();
        page.is_well().unwrap();
    });
}

/// Asks this address and shows what comes back.
const ASKING: &str = "<button onclick=\"fetch('/api/visits',{method:'POST',headers:{'X-Who':'Tess'},\
    body:'at 9'}).then(async answer=>p.textContent=`${answer.status} ${await answer.text()}`)\
    .catch(error=>p.textContent=error)\">Ask</button><p id=p></p>";

#[test]
fn a_test_answers_in_place_of_whoever_would() {
    let there = site(&[("/", ASKING)]);
    on_server(&there, Situation::default(), |page| {
        page.open("/").unwrap();
        page.prepare("/api/", Answer::json(200, &json!("early")))
            .unwrap();
        // Of two that fit, the later one counts.
        let taken = Answer::json(409, &json!({ "title": "taken" }));
        page.prepare("/api/visits", taken).unwrap();
        page.press(&button("Ask")).unwrap();
        page.says(&selector("p"), exactly("409 {\"title\":\"taken\"}"))
            .unwrap();
        let [asked] = page.asked() else {
            panic!("it asked {:?}", page.asked());
        };
        assert_eq!(asked.method, "POST");
        assert_eq!(asked.address, format!("{}/api/visits", there.address()));
        assert_eq!(asked.header("x-who"), Some("Tess"));
        assert_eq!(asked.header("x-what"), None);
        assert_eq!(asked.body, "at 9");
        // What a test answers with is no problem, whatever it is.
        page.prepare("/api/visits", Answer::BreaksOff).unwrap();
        page.press(&button("Ask")).unwrap();
        page.says(&selector("p"), "TypeError: Failed to fetch")
            .unwrap();
        page.is_well().unwrap();
        // Everything else goes where it always goes.
        page.open("/").unwrap();
        page.sees(&button("Ask")).unwrap();
        assert_eq!(page.asked().len(), 2);
    });
}

#[test]
fn it_is_waited_for_an_answer_and_each_is_given_once() {
    let pages = StandIn::start(|request: &Request| match request.address.as_str() {
        "/" => page(ASKING),
        _ => Answer::Gives {
            status: 201,
            kind: "application/octet-stream".to_owned(),
            body: format!("{} {}", request.method, request.body),
        },
    });
    on_server(&pages.unwrap(), hasty(), |page| {
        page.open("/").unwrap();
        page.press(&button("Ask")).unwrap();
        page.says(&selector("p"), "201 POST at 9").unwrap();
        let received = page.receives("/api/visits").unwrap();
        assert!(received.address.ends_with("/api/visits"), "{received:?}");
        assert_eq!(
            (received.status, received.body.as_str()),
            (201, "POST at 9")
        );
        assert_eq!(
            why(page.receives("/api/visits")),
            "receive an answer from \"/api/visits\": none came"
        );
    });
}

#[test]
fn a_stand_in_answers_and_remembers_who_asked() {
    let server = StandIn::start(|_| Answer::BreaksOff).unwrap();
    let ask = |body: &str, header: &str| {
        let mut curl = std::process::Command::new("curl");
        curl.args(["--disable", "--silent", "--max-time", "10", "--data", body]);
        let answer = curl
            .args(["--header", header])
            .arg(server.address() + "/visits?day=1");
        let answer = answer.output().unwrap();
        (
            answer.status.success(),
            String::from_utf8(answer.stdout).unwrap(),
        )
    };
    assert_eq!(ask("x", "A: b"), (false, String::new()));
    assert_eq!(server.asked().len(), 1);

    server.answers(|request| Answer::json(200, &json!(request.body)));
    assert_eq!(server.asked(), []);
    let whole = ask("at 9", "X-Who:  Tess ");
    // The same, by somebody who does not say beforehand how long it is.
    let in_pieces = ask("at 9", "Transfer-Encoding: chunked");
    assert_eq!(whole, (true, "\"at 9\"".to_owned()));
    assert_eq!(in_pieces, whole);
    let asked = server.asked();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0].address, "/visits?day=1");
    assert_eq!(asked[0].header("x-who"), Some("Tess"));
}

#[test]
fn a_stand_in_is_not_put_off_by_half_a_question() {
    let server = StandIn::start(|request| Answer::json(200, &json!(request.body))).unwrap();
    let place = server.address().replace("http://", "");
    let ask = |words: &[u8]| {
        let mut connection = TcpStream::connect(&place).unwrap();
        connection.write_all(words).unwrap();
        connection.shutdown(Shutdown::Write).unwrap();
        let mut answer = String::new();
        // To be hung up on is one way to get none.
        let _ = connection.read_to_string(&mut answer);
        answer
    };
    for half in [
        b"".as_slice(),
        b"\xff\r\n\r\n",
        b"POST\r\n\r\n",
        b"POST / HTTP/1.1\r\nContent-Length: many\r\n\r\nx",
        b"POST / HTTP/1.1\r\nContent-Length: 9\r\n\r\nx",
        b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n\xff\r\n",
        b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\nmany\r\nx",
        b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n9\r\nx",
    ] {
        assert_eq!(ask(half), "", "{}", String::from_utf8_lossy(half));
    }
    assert!(ask(b"POST / HTTP/1.1\r\nContent-Length: 1\r\n\r\nx").ends_with("\"x\""));
    assert_eq!(server.asked().len(), 1);
}
