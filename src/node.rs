//! Node.js bindings. They only convert types and errors; the repair logic lives in
//! [`crate::repair`].

use napi::bindgen_prelude::{Array, Function, JsObjectValue, Object, Unknown};
use napi::{Env, Error, Status};
use napi_derive::napi;

use crate::repair::{ErrorCode, RepairError, RepairOptions, Repaired, repair};

/// Options accepted by `repairJson`; every field is optional.
#[napi(object)]
pub struct RepairOptionsJs {
    /// Largest accepted input in bytes. Values that are not positive integers use the default.
    pub max_length: Option<f64>,
    /// Deepest accepted nesting. Values that are not positive integers use the default.
    pub max_depth: Option<f64>,
    /// Most fixes one call may report. Values that are not positive integers use the default.
    pub max_fixes: Option<f64>,
    /// Whether cut input may be closed.
    pub allow_truncation: Option<bool>,
}

/// One fix as exposed to `JavaScript`.
#[napi(object)]
pub struct FixJs {
    /// The kind of the fix.
    pub kind: String,
    /// Position in the input, counted in UTF-16 code units.
    pub offset: u32,
    /// A short description of the fix.
    pub detail: String,
}

/// Keeps a positive integer option as `usize`; any other value gives `default`, as in `json-repair`.
/// Integers above `u32::MAX` are kept as `usize::MAX`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is checked to be an integer of at least 1 and is clamped to u32::MAX before the cast"
)]
fn positive_or(value: Option<f64>, default: usize) -> usize {
    match value {
        Some(v) if v.is_finite() && v >= 1.0 && v.fract() == 0.0 => {
            if v > f64::from(u32::MAX) {
                usize::MAX
            } else {
                v as usize
            }
        }
        _ => default,
    }
}

/// Converts the `JavaScript` options into engine options.
#[must_use]
pub fn options_from_js(options: Option<RepairOptionsJs>) -> RepairOptions {
    let defaults = RepairOptions::default();
    let Some(given) = options else {
        return defaults;
    };
    RepairOptions {
        max_length: positive_or(given.max_length, defaults.max_length),
        max_depth: positive_or(given.max_depth, defaults.max_depth),
        max_fixes: positive_or(given.max_fixes, defaults.max_fixes),
        allow_truncation: given.allow_truncation.unwrap_or(defaults.allow_truncation),
    }
}

/// Converts the fixes of a repair into their `JavaScript` shape.
#[must_use]
pub fn fixes_to_js(repaired: &Repaired) -> Vec<FixJs> {
    let mut out = Vec::with_capacity(repaired.fixes.len());
    for fix in &repaired.fixes {
        out.push(FixJs {
            kind: fix.kind.as_str().to_string(),
            offset: u32::try_from(fix.offset).unwrap_or(u32::MAX),
            detail: fix.detail.to_string(),
        });
    }
    out
}

/// Builds the `Error` thrown to `JavaScript`; its message starts with the code.
#[must_use]
pub fn error_to_napi(error: &RepairError) -> Error {
    Error::new(Status::GenericFailure, error.to_string())
}

/// Tells whether `tryRepairJson` answers `null` instead of throwing for this error.
#[must_use]
pub fn is_soft_failure(error: &RepairError) -> bool {
    matches!(error.code, ErrorCode::Unrepairable | ErrorCode::EmptyInput)
}

/// Builds the JavaScript array of fixes directly, without the intermediate Rust copies.
fn fixes_array<'env>(env: &'env Env, repaired: &Repaired) -> napi::Result<Array<'env>> {
    let mut array = env.create_array(u32::try_from(repaired.fixes.len()).unwrap_or(u32::MAX))?;
    for (index, fix) in repaired.fixes.iter().enumerate() {
        let mut item = Object::new(env)?;
        item.set("kind", env.create_string(fix.kind.as_str())?)?;
        item.set("offset", u32::try_from(fix.offset).unwrap_or(u32::MAX))?;
        item.set("detail", env.create_string(fix.detail)?)?;
        array.set(u32::try_from(index).unwrap_or(u32::MAX), item)?;
    }
    Ok(array)
}

fn build_result<'env>(env: &'env Env, repaired: Repaired) -> napi::Result<Object<'env>> {
    let fixes = fixes_array(env, &repaired)?;
    let global = env.get_global()?;
    let json: Object<'env> = global.get_named_property("JSON")?;
    let parse: Function<'env, String, Unknown<'env>> = json.get_named_property("parse")?;
    let value: Unknown<'env> = parse.call(repaired.text.clone())?;
    let mut result = Object::new(env)?;
    result.set("value", value)?;
    result.set("text", repaired.text)?;
    result.set("fixes", fixes)?;
    Ok(result)
}

/// Repairs `text` and returns `{ value, text, fixes }`; `value` comes from the `JSON.parse`
/// of the engine.
///
/// # Errors
///
/// Throws an `Error` whose message starts with the error code and holds the offset.
#[napi(js_name = "repairJson")]
pub fn repair_json(
    env: &Env,
    text: String,
    options: Option<RepairOptionsJs>,
) -> napi::Result<Object<'_>> {
    let result = repair(&text, &options_from_js(options));
    drop(text);
    match result {
        Ok(repaired) => build_result(env, repaired),
        Err(error) => Err(error_to_napi(&error)),
    }
}

/// Like `repairJson`, but answers `null` for input that cannot be repaired.
///
/// # Errors
///
/// Throws for limit errors (`INPUT_TOO_LARGE`, `MAX_DEPTH`, `TOO_MANY_FIXES`).
#[napi(js_name = "tryRepairJson")]
pub fn try_repair_json(
    env: &Env,
    text: String,
    options: Option<RepairOptionsJs>,
) -> napi::Result<Option<Object<'_>>> {
    let result = repair(&text, &options_from_js(options));
    drop(text);
    match result {
        Ok(repaired) => build_result(env, repaired).map(Some),
        Err(error) if is_soft_failure(&error) => Ok(None),
        Err(error) => Err(error_to_napi(&error)),
    }
}
