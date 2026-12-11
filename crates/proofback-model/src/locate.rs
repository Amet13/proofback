//! The locator: map a position in a compiled PDF to a range of the source, without
//! a review round. Queries and results are plain data with a published JSON Schema
//! ([`LOCATE_SCHEMA_URL`]).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Confidence;

/// Public location of the JSON Schema for [`Query`] and [`Location`].
pub const LOCATE_SCHEMA_URL: &str = "https://amet13.github.io/proofback/schema/locate-v1.json";

/// Most queries accepted in one call.
pub const MAX_QUERIES: usize = 100_000;
/// Most characters of `text` in one query.
pub const MAX_QUERY_TEXT: usize = 4_096;
/// Largest JSON Lines input accepted, in bytes.
pub const MAX_QUERY_BYTES: usize = 64 << 20;

/// Where in the PDF to look. At least one of `rect` and `text` is required.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Query {
    /// 1-based page number.
    pub page: u32,
    /// `[x0, y0, x1, y1]` in PDF points, origin at the bottom left of the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect: Option<[f32; 4]>,
    /// The text at that position, as the PDF shows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

impl Query {
    /// Check the bounds of a query (untrusted input).
    pub fn validate(&self) -> Result<(), String> {
        if self.page == 0 {
            return Err("`page` is 1-based".into());
        }
        if self.rect.is_none() && self.text.as_deref().is_none_or(|t| t.trim().is_empty()) {
            return Err("a query needs `rect` or a non-empty `text`".into());
        }
        if let Some([x0, y0, x1, y1]) = self.rect {
            if ![x0, y0, x1, y1]
                .iter()
                .all(|v| v.is_finite() && v.abs() < 1e6)
            {
                return Err("`rect` must hold four finite numbers".into());
            }
            if x0 > x1 || y0 > y1 {
                return Err("`rect` is `[x0, y0, x1, y1]` with x0 <= x1 and y0 <= y1".into());
            }
        }
        if let Some(t) = &self.text
            && t.chars().count() > MAX_QUERY_TEXT
        {
            return Err(format!("`text` is longer than {MAX_QUERY_TEXT} characters"));
        }
        Ok(())
    }
}

/// Where a query points in the source. With confidence `page` there is no source
/// location: `file`, `line` and the columns are absent. Lines and columns have the
/// units of [`crate::Target`]: 1-based, columns in Unicode code points,
/// `end_column` exclusive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Location {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_column: Option<u32>,
    pub confidence: Confidence,
    /// Human-readable explanation of the confidence level.
    pub reason: String,
}

impl Location {
    /// A result that only knows the page.
    pub fn page_only(reason: impl Into<String>) -> Self {
        Self {
            file: None,
            line: None,
            column: None,
            end_line: None,
            end_column: None,
            confidence: Confidence::Page,
            reason: reason.into(),
        }
    }
}

/// Parse queries from JSON Lines (one object per line; blank lines are skipped)
/// and validate each. Errors name the 1-based line.
pub fn parse_queries(input: &str) -> Result<Vec<Query>, String> {
    if input.len() > MAX_QUERY_BYTES {
        return Err(format!(
            "the queries are larger than {MAX_QUERY_BYTES} bytes"
        ));
    }
    let mut out = Vec::new();
    for (n, line) in input.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if out.len() == MAX_QUERIES {
            return Err(format!("more than {MAX_QUERIES} queries"));
        }
        let q: Query =
            serde_json::from_str(line).map_err(|e| format!("query on line {}: {e}", n + 1))?;
        q.validate()
            .map_err(|e| format!("query on line {}: {e}", n + 1))?;
        out.push(q);
    }
    Ok(out)
}

/// Both shapes in one document, for the published schema.
#[derive(JsonSchema)]
#[allow(dead_code)] // only used for its schema
struct LocateSchema {
    /// One query per line of JSON Lines input (or the elements of an array).
    queries: Vec<Query>,
    /// One result per query, in the same order.
    results: Vec<Location>,
}

/// JSON Schema for locator queries and results.
pub fn locate_schema() -> serde_json::Value {
    let mut schema =
        serde_json::to_value(schemars::schema_for!(LocateSchema)).expect("schema serialises");
    if let Some(obj) = schema.as_object_mut() {
        obj.insert("$id".into(), LOCATE_SCHEMA_URL.into());
        obj.insert(
            "title".into(),
            "proofback locator queries and results".into(),
        );
    }
    schema
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_are_validated() {
        let ok = parse_queries(
            "{\"page\": 3, \"rect\": [1, 2, 3, 4]}\n\n{\"page\": 1, \"text\": \"robust\"}\n",
        )
        .unwrap();
        assert_eq!(ok.len(), 2);
        for bad in [
            "{\"page\": 0, \"text\": \"x\"}",
            "{\"page\": 1}",
            "{\"page\": 1, \"text\": \"  \"}",
            "{\"page\": 1, \"rect\": [3, 2, 1, 4]}",
            "{\"page\": 1, \"rect\": [1, 2, 3]}",
            "{\"page\": 1, \"text\": \"x\", \"extra\": 1}",
            "{\"page\": -1, \"text\": \"x\"}",
            "not json",
        ] {
            let e = parse_queries(&format!("{{\"page\": 1, \"text\": \"a\"}}\n{bad}")).unwrap_err();
            assert!(e.contains("line 2"), "{bad}: {e}");
        }
        let long = format!(
            "{{\"page\": 1, \"text\": \"{}\"}}",
            "a".repeat(MAX_QUERY_TEXT + 1)
        );
        assert!(parse_queries(&long).is_err());
    }

    #[test]
    fn page_results_have_no_source_fields() {
        let v = serde_json::to_value(Location::page_only("why")).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"confidence": "page", "reason": "why"})
        );
    }

    #[test]
    fn schema_names_both_shapes() {
        let s = locate_schema().to_string();
        assert!(
            s.contains(LOCATE_SCHEMA_URL) && s.contains("\"Query\"") && s.contains("\"Location\"")
        );
    }

    mod fuzz {
        use super::super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn arbitrary_input_never_panics(s in "\\PC{0,400}") {
                let _ = parse_queries(&s);
            }

            #[test]
            fn valid_queries_round_trip(
                page in 1u32..100_000,
                rect in proptest::option::of([-1000.0f32..1000.0, -1000.0f32..1000.0, -1000.0f32..1000.0, -1000.0f32..1000.0]),
                text in proptest::option::of("[a-z ]{0,20}"),
            ) {
                let q = Query { page, rect, text };
                if q.validate().is_ok() {
                    let line = serde_json::to_string(&q).unwrap();
                    let back = parse_queries(&format!("\n{line}\n\n{line}\n")).unwrap();
                    prop_assert_eq!(back.len(), 2);
                    prop_assert_eq!(&back[0], &q);
                }
            }

            #[test]
            fn errors_name_the_offending_line(junk in "[^\\n{}\"]{1,20}", before in 0usize..4) {
                let good = "{\"page\": 1, \"text\": \"a\"}\n";
                let input = format!("{}{junk}\n", good.repeat(before));
                if !junk.trim().is_empty() {
                    let e = parse_queries(&input).unwrap_err();
                    let want = format!("line {}", before + 1);
                    prop_assert!(e.contains(&want), "{}", e);
                }
            }
        }
    }
}
