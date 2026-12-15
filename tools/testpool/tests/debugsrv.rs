#![allow(dead_code)]

extern crate alloc;

#[path = "../../../crates/scruple-uefi/src/debugsrv.rs"]
mod debugsrv;

use debugsrv::*;

#[test]
fn a_get_request_line_gives_the_path_and_query() {
    assert_eq!(
        parse_request(b"GET /screen.bmp HTTP/1.1\r\nHost: x\r\n\r\n"),
        Parsed::Ready(Request { method: Method::Get, path: "/screen.bmp".into(), query: String::new(), bearer: None, body: vec![] })
    );
    assert_eq!(
        parse_request(b"GET /log?n=50 HTTP/1.0\r\n\r\n"),
        Parsed::Ready(Request { method: Method::Get, path: "/log".into(), query: "n=50".into(), bearer: None, body: vec![] })
    );
}

#[test]
fn a_request_that_has_not_finished_arriving_is_not_answered_yet() {
    assert_eq!(parse_request(b"GET /screen.bm"), Parsed::Incomplete);
    assert_eq!(parse_request(b"GET /screen.bmp HTTP/1.1\r\nHost:"), Parsed::Incomplete);
    assert_eq!(parse_request(b""), Parsed::Incomplete);
}

#[test]
fn only_get_and_post_are_accepted_and_an_oversized_head_is_refused() {
    assert_eq!(parse_request(b"PUT /log HTTP/1.1\r\n\r\n"), Parsed::Refused(405));
    assert_eq!(parse_request(b"DELETE /log HTTP/1.1\r\n\r\n"), Parsed::Refused(405));
    assert_eq!(parse_request(b"\x16\x03\x01garbage\r\n\r\n"), Parsed::Refused(400));
    let big = vec![b'a'; 5000];
    assert_eq!(parse_request(&big), Parsed::Refused(431));
}

#[test]
fn routes_map_to_what_they_serve() {
    assert_eq!(route("/"), Route::Index);
    assert_eq!(route("/screen.bmp"), Route::Screen);
    assert_eq!(route("/log"), Route::Log);
    assert_eq!(route("/nope"), Route::NotFound);
    assert_eq!(route("/log/../x"), Route::NotFound);
    assert_eq!(route("/acpi"), Route::AcpiList);
    assert_eq!(route("/superio"), Route::Superio);
    assert_eq!(route("/acpi/DSDT.aml"), Route::AcpiTable("DSDT.aml".into()));
    assert_eq!(route("/acpi/"), Route::NotFound);
    assert_eq!(route("/acpi/a/b"), Route::NotFound);
}

#[test]
fn the_scale_query_picks_every_nth_pixel_and_a_bad_value_means_one() {
    assert_eq!(scale_step(""), 1);
    assert_eq!(scale_step("scale=2"), 2);
    assert_eq!(scale_step("x=1&scale=4"), 4);
    assert_eq!(scale_step("scale=0"), 1);
    assert_eq!(scale_step("scale=abc"), 1);
    assert_eq!(scale_step("scale=9999"), MAX_STEP);
}

#[test]
fn the_log_query_limits_the_lines_returned() {
    assert_eq!(line_limit(""), DEFAULT_LOG_LINES);
    assert_eq!(line_limit("n=10"), 10);
    assert_eq!(line_limit("n=0"), DEFAULT_LOG_LINES);
    assert_eq!(line_limit("n=999999"), MAX_LOG_LINES);
}

#[test]
fn a_bmp_has_the_right_header_size_and_bottom_up_bgr_rows_padded_to_four_bytes() {
    let rgb = vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 10, 20, 30, 40, 50, 60, 70, 80, 90];
    let head = bmp_header(3, 2);
    assert_eq!(&head[0..2], b"BM");
    let row = 3 * 3 + 3;
    let total = 54 + row * 2;
    assert_eq!(u32::from_le_bytes([head[2], head[3], head[4], head[5]]) as usize, total);
    assert_eq!(bmp_len(3, 2), total);
    assert_eq!(u32::from_le_bytes([head[10], head[11], head[12], head[13]]), 54);
    assert_eq!(i32::from_le_bytes([head[18], head[19], head[20], head[21]]), 3);
    assert_eq!(i32::from_le_bytes([head[22], head[23], head[24], head[25]]), 2);
    assert_eq!(u16::from_le_bytes([head[28], head[29]]), 24);
    let bottom = bmp_row(&rgb, 3, 1);
    assert_eq!(bottom.len(), row);
    assert_eq!(&bottom[0..9], &[30u8, 20, 10, 60, 50, 40, 90, 80, 70]);
    assert_eq!(&bottom[9..], &[0u8, 0, 0]);
}

#[test]
fn the_pixel_order_in_a_bmp_row_is_blue_green_red() {
    let rgb = vec![1, 2, 3, 4, 5, 6];
    let r = bmp_row(&rgb, 2, 0);
    assert_eq!(&r[0..6], &[3, 2, 1, 6, 5, 4]);
    assert_eq!(&r[6..], &[0, 0]);
}

#[test]
fn the_first_row_sent_is_the_bottom_row_of_the_picture() {
    let rgb = vec![1, 1, 1, 2, 2, 2];
    assert_eq!(bmp_row_for_send(&rgb, 1, 2, 0)[0], 2);
    assert_eq!(bmp_row_for_send(&rgb, 1, 2, 1)[0], 1);
}

#[test]
fn the_response_head_carries_the_length_the_type_and_closes_the_connection() {
    let h = response_head(200, "image/bmp", 1234);
    let t = String::from_utf8(h).unwrap();
    assert!(t.starts_with("HTTP/1.0 200 OK\r\n"));
    assert!(t.contains("Content-Type: image/bmp\r\n"));
    assert!(t.contains("Content-Length: 1234\r\n"));
    assert!(t.contains("Connection: close\r\n"));
    assert!(t.contains("Cache-Control: no-store\r\n"));
    assert!(t.ends_with("\r\n\r\n"));
    let e = String::from_utf8(response_head(404, "text/plain", 3)).unwrap();
    assert!(e.starts_with("HTTP/1.0 404 Not Found\r\n"));
}

#[test]
fn the_index_page_names_the_routes_and_the_screen_size() {
    let t = index_text(1920, 1080);
    assert!(t.contains("/screen.bmp") && t.contains("/log") && t.contains("1920x1080"));
}

#[test]
fn a_sender_hands_out_the_body_in_pieces_and_ends_exactly_at_the_length() {
    let mut s = Sender::new(vec![b"head".to_vec(), vec![7u8; 10], b"tail".to_vec()]);
    let mut out = Vec::new();
    while let Some(chunk) = s.next_chunk(6) {
        assert!(chunk.len() <= 6);
        out.extend_from_slice(&chunk);
    }
    assert_eq!(out.len(), 4 + 10 + 4);
    assert_eq!(&out[..4], b"head");
    assert_eq!(&out[14..], b"tail");
    assert!(s.next_chunk(6).is_none());
}
