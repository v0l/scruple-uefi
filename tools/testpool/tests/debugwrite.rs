#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/debugsrv.rs"]
mod debugsrv;

use debugsrv::*;

fn post(path: &str, headers: &str, body: &str) -> Vec<u8> {
    format!("POST {path} HTTP/1.1\r\nHost: x\r\n{headers}Content-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
}

#[test]
fn a_post_carries_its_body_and_its_bearer_token() {
    let req = post("/config", "Authorization: Bearer s3cret-token\r\n", "worker=rig7\n");
    match parse_request(&req) {
        Parsed::Ready(r) => {
            assert_eq!(r.method, Method::Post);
            assert_eq!(r.path, "/config");
            assert_eq!(r.bearer.as_deref(), Some("s3cret-token"));
            assert_eq!(r.body, b"worker=rig7\n");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn header_names_are_case_insensitive() {
    let req = b"POST /reboot HTTP/1.1\r\nauthorization: bearer abc12345\r\ncontent-length: 0\r\n\r\n".to_vec();
    match parse_request(&req) {
        Parsed::Ready(r) => assert_eq!(r.bearer.as_deref(), Some("abc12345")),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_post_waits_for_the_whole_body_before_it_is_answered() {
    let full = post("/config", "", "worker=rig7\nthreads=4\n");
    for cut in 1..full.len() {
        assert_eq!(parse_request(&full[..cut]), Parsed::Incomplete, "cut at {cut}");
    }
    assert!(matches!(parse_request(&full), Parsed::Ready(_)));
}

#[test]
fn a_post_with_no_length_has_an_empty_body_and_a_bad_or_huge_length_is_refused() {
    match parse_request(b"POST /reboot HTTP/1.1\r\nHost: x\r\n\r\n") {
        Parsed::Ready(r) => assert!(r.body.is_empty()),
        other => panic!("{other:?}"),
    }
    let big = format!("POST /config HTTP/1.1\r\nContent-Length: {}\r\n\r\n", MAX_BODY_BYTES + 1);
    assert_eq!(parse_request(big.as_bytes()), Parsed::Refused(413));
    assert_eq!(parse_request(b"POST /config HTTP/1.1\r\nContent-Length: lots\r\n\r\n"), Parsed::Refused(400));
}

#[test]
fn extra_bytes_after_the_declared_body_are_ignored() {
    let mut req = post("/config", "", "worker=a\n");
    req.extend_from_slice(b"GARBAGE");
    match parse_request(&req) {
        Parsed::Ready(r) => assert_eq!(r.body, b"worker=a\n"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_new_routes_are_config_and_reboot() {
    assert_eq!(route("/config"), Route::Config);
    assert_eq!(route("/reboot"), Route::Reboot);
}

#[test]
fn reads_are_open_and_writes_need_a_token_and_the_wrong_verb_is_refused() {
    for r in [Route::Index, Route::Screen, Route::Log, Route::AcpiList, Route::Superio, Route::Config] {
        assert_eq!(access(&Method::Get, &r), Access::Open, "{r:?}");
    }
    assert_eq!(access(&Method::Get, &Route::AcpiTable("DSDT.aml".into())), Access::Open);
    assert_eq!(access(&Method::Post, &Route::Config), Access::NeedsToken);
    assert_eq!(access(&Method::Post, &Route::Reboot), Access::NeedsToken);
    for r in [Route::Index, Route::Screen, Route::Log, Route::AcpiList, Route::Superio] {
        assert_eq!(access(&Method::Post, &r), Access::WrongMethod, "{r:?}");
    }
    assert_eq!(access(&Method::Get, &Route::Reboot), Access::WrongMethod);
}

#[test]
fn with_no_token_set_writes_are_forbidden_and_a_wrong_or_missing_token_is_unauthorised() {
    assert_eq!(authorize("", Some("anything")), Auth::WritesOff);
    assert_eq!(authorize("", None), Auth::WritesOff);
    assert_eq!(authorize("s3cret-token", Some("s3cret-token")), Auth::Allowed);
    assert_eq!(authorize("s3cret-token", Some("s3cret-tokeN")), Auth::Denied);
    assert_eq!(authorize("s3cret-token", Some("s3cret")), Auth::Denied);
    assert_eq!(authorize("s3cret-token", Some("")), Auth::Denied);
    assert_eq!(authorize("s3cret-token", None), Auth::Denied);
}

#[test]
fn the_public_config_never_shows_the_token_and_the_result_still_parses_as_comments() {
    let text = "pool=wss://scruple.eu:443\ndebug_token=s3cret-token\nworker=rig\n";
    let shown = public_config(text);
    assert!(!shown.contains("s3cret-token"), "{shown}");
    assert!(shown.contains("worker=rig") && shown.contains("pool=wss://scruple.eu:443"));
    assert!(shown.lines().any(|l| l.starts_with('#') && l.contains("debug_token")));
    assert!(shown.lines().all(|l| l.is_empty() || l.starts_with('#') || l.contains('=')));
    assert_eq!(public_config("worker=a\n"), "worker=a\n");
}

#[test]
fn the_response_heads_for_the_new_statuses_have_reasons() {
    for (code, reason) in [(401, "Unauthorized"), (403, "Forbidden"), (413, "Payload Too Large")] {
        let t = String::from_utf8(response_head(code, "text/plain", 0)).unwrap();
        assert!(t.starts_with(&format!("HTTP/1.0 {code} {reason}\r\n")), "{t}");
    }
}
