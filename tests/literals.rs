//! Tests that use the documented names verbatim.

use napi_json_repair::repair::{ErrorCode, FixKind, RepairOptions, repair};

#[test]
fn kind_names() {
    assert_eq!(FixKind::PythonLiteral.as_str(), "python-literal");
    assert_eq!(FixKind::EscapeControlChar.as_str(), "escape-control-char");
    assert_eq!(FixKind::DropDanglingKey.as_str(), "drop-dangling-key");
    assert_eq!(FixKind::DuplicateKey.as_str(), "duplicate-key");
    assert_eq!(FixKind::NonFiniteLiteral.as_str(), "non-finite-literal");
}

#[test]
fn code_names() {
    assert_eq!(ErrorCode::MaxDepth.as_str(), "MAX_DEPTH");
    assert_eq!(ErrorCode::TooManyFixes.as_str(), "TOO_MANY_FIXES");
}

#[test]
fn option_names() {
    // JavaScript names: maxLength, maxDepth, maxFixes, allowTruncation.
    // repairJson and tryRepairJson share them; `allowTruncation: false` refuses cut input.
    let strict = RepairOptions {
        allow_truncation: false,
        ..RepairOptions::default()
    };
    assert_eq!(
        repair("[1", &strict).unwrap_err().code,
        ErrorCode::Unrepairable
    );
}
