#![no_main]
//! The locator's query parser (`proofback_model::locate::parse_queries`): JSON Lines
//! from an untrusted caller. Accepted queries must pass validation.
use libfuzzer_sys::fuzz_target;
use proofback_model::locate::{MAX_QUERIES, MAX_QUERY_TEXT, parse_queries};

fuzz_target!(|data: &[u8]| {
    let Ok(s) = std::str::from_utf8(data) else { return };
    if let Ok(qs) = parse_queries(s) {
        assert!(qs.len() <= MAX_QUERIES);
        for q in &qs {
            assert!(q.validate().is_ok());
            assert!(q.page >= 1);
            assert!(q.rect.is_some() || q.text.as_ref().is_some_and(|t| !t.trim().is_empty()));
            assert!(q.text.as_ref().is_none_or(|t| t.chars().count() <= MAX_QUERY_TEXT));
        }
    }
});
