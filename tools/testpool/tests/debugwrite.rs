#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/debugsrv.rs"]
mod debugsrv;

use debugsrv::*;

fn post(path: &str, body: &str) -> Vec<u8> {
    format!("POST {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
}

#[test]
fn a_post_carries_its_body() {
    match parse_request(&post("/config", "worker=rig7\n")) {
        Parsed::Ready(r) => {
            assert_eq!(r.method, Method::Post);
            assert_eq!(r.path, "/config");
            assert_eq!(r.body, b"worker=rig7\n");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn header_names_are_case_insensitive() {
    let req = b"POST /config HTTP/1.1\r\ncontent-length: 4\r\n\r\na=b\n".to_vec();
    match parse_request(&req) {
        Parsed::Ready(r) => assert_eq!(r.body, b"a=b\n"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_post_waits_for_the_whole_body_before_it_is_answered() {
    let full = post("/config", "worker=rig7\nthreads=4\n");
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
    let mut req = post("/config", "worker=a\n");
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
fn each_route_takes_only_the_verbs_that_make_sense() {
    for r in [Route::Index, Route::Screen, Route::Log, Route::AcpiList, Route::Superio, Route::Config] {
        assert_eq!(access(&Method::Get, &r), Access::Open, "{r:?}");
    }
    assert_eq!(access(&Method::Get, &Route::AcpiTable("DSDT.aml".into())), Access::Open);
    assert_eq!(access(&Method::Post, &Route::Config), Access::Open);
    assert_eq!(access(&Method::Post, &Route::Reboot), Access::Open);
    for r in [Route::Index, Route::Screen, Route::Log, Route::AcpiList, Route::Superio] {
        assert_eq!(access(&Method::Post, &r), Access::WrongMethod, "{r:?}");
    }
    assert_eq!(access(&Method::Get, &Route::Reboot), Access::WrongMethod);
}

#[test]
fn the_safe_mode_record_can_be_read_and_cleared_over_http() {
    assert_eq!(route("/safe"), Route::Safe);
    assert_eq!(route("/safe/clear"), Route::SafeClear);
    assert_eq!(access(&Method::Get, &Route::Safe), Access::Open);
    assert_eq!(access(&Method::Post, &Route::SafeClear), Access::Open);
    assert_eq!(access(&Method::Get, &Route::SafeClear), Access::WrongMethod);
    assert_eq!(access(&Method::Post, &Route::Safe), Access::WrongMethod);
}

#[test]
fn the_response_heads_for_the_new_statuses_have_reasons() {
    for (code, reason) in [(405, "Method Not Allowed"), (413, "Payload Too Large"), (500, "Internal Server Error")] {
        let t = String::from_utf8(response_head(code, "text/plain", 0)).unwrap();
        assert!(t.starts_with(&format!("HTTP/1.0 {code} {reason}\r\n")), "{t}");
    }
}
