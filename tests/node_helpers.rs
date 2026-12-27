//! Tests of the pure helpers behind the Node.js bindings.

use napi_json_repair::node::{
    RepairOptionsJs, error_to_napi, fixes_to_js, is_soft_failure, options_from_js,
};
use napi_json_repair::repair::{RepairOptions, repair};

#[test]
fn options_default_when_absent() {
    assert_eq!(options_from_js(None), RepairOptions::default());
}

#[test]
fn options_override_every_field() {
    let given = RepairOptionsJs {
        max_length: Some(10.0),
        max_depth: Some(2.0),
        max_fixes: Some(3.0),
        allow_truncation: Some(false),
    };
    let got = options_from_js(Some(given));
    assert_eq!(got.max_length, 10);
    assert_eq!(got.max_depth, 2);
    assert_eq!(got.max_fixes, 3);
    assert!(!got.allow_truncation);
}

#[test]
fn options_keep_defaults_for_missing_fields() {
    let given = RepairOptionsJs {
        max_length: None,
        max_depth: Some(7.0),
        max_fixes: None,
        allow_truncation: None,
    };
    let got = options_from_js(Some(given));
    let defaults = RepairOptions::default();
    assert_eq!(got.max_length, defaults.max_length);
    assert_eq!(got.max_depth, 7);
    assert_eq!(got.max_fixes, defaults.max_fixes);
    assert!(got.allow_truncation);
}

#[test]
fn fixes_keep_kind_offset_and_detail() {
    let options = RepairOptions::default();
    let repaired = repair(r#"{"a":1, "b": [1, 2"#, &options).unwrap();
    let fixes = fixes_to_js(&repaired);
    assert_eq!(fixes.len(), 2);
    assert_eq!(fixes[0].kind, "close");
    assert_eq!(fixes[0].offset, 18);
    assert_eq!(fixes[0].detail, "array");
    assert_eq!(fixes[1].detail, "object");
}

#[test]
fn errors_start_with_their_code_and_hold_the_offset() {
    let options = RepairOptions::default();
    let error = repair("Sure: 42", &options).unwrap_err();
    assert!(
        error_to_napi(&error)
            .to_string()
            .contains("UNREPAIRABLE at 0")
    );
}

#[test]
fn unrepairable_and_blank_input_are_soft_failures_and_limits_are_not() {
    let options = RepairOptions::default();
    let unrepairable = repair("Sure: 42", &options).unwrap_err();
    let blank = repair("  ", &options).unwrap_err();
    let deep = repair(&"[".repeat(1000), &options).unwrap_err();
    assert!(is_soft_failure(&unrepairable));
    assert!(is_soft_failure(&blank));
    assert!(!is_soft_failure(&deep));
}

#[test]
fn options_fall_back_to_defaults_for_invalid_values() {
    let defaults = RepairOptions::default();
    for value in [0.0, -1.0, 1.5, f64::NAN, f64::INFINITY] {
        let given = RepairOptionsJs {
            max_length: Some(value),
            max_depth: Some(value),
            max_fixes: Some(value),
            allow_truncation: None,
        };
        let got = options_from_js(Some(given));
        assert_eq!(
            got.max_length, defaults.max_length,
            "max_length for {value}"
        );
        assert_eq!(got.max_depth, defaults.max_depth, "max_depth for {value}");
        assert_eq!(got.max_fixes, defaults.max_fixes, "max_fixes for {value}");
    }
}
