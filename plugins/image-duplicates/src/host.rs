//! `read_bytes`, the one operation the SDK has no function for yet.
//!
//! The SDK (0.8.x) wraps `read_text` but not `read_bytes`, and it does not
//! export the call to the host. This module sends the same request over the
//! same import (`pnxr.call`, ABI 2) and writes the operation name with the
//! `pnxr-op/` marker so the build and the installer see that the plugin uses
//! it. Remove it when the SDK gets `fs::read_bytes`.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use pnxr_sdk::{Error, Result, Value, json};

/// The marker the build looks for (see `pnxr_wasm::OP_MARKER`).
const OP: &str = "pnxr-op/read_bytes";

/// A whole file as bytes.
pub fn read_bytes(path: &str) -> Result<Vec<u8>> {
    let op = OP.strip_prefix("pnxr-op/").unwrap_or(OP);
    let answer = call(op, json!([path]))?;
    let text = answer
        .as_str()
        .ok_or_else(|| Error::failed("read_bytes: no data"))?;
    STANDARD
        .decode(text)
        .map_err(|e| Error::failed(format!("{path}: {e}")))
}

#[cfg(target_arch = "wasm32")]
fn call(op: &str, args: Value) -> Result<Value> {
    #[link(wasm_import_module = "pnxr")]
    unsafe extern "C" {
        #[link_name = "call"]
        fn host(ptr: u32, len: u32) -> u64;
    }
    let request = json!({ "op": op, "args": args }).to_string().into_bytes();
    // SAFETY: the host reads `request` during the call only.
    let packed = unsafe { host(request.as_ptr() as usize as u32, request.len() as u32) };
    if packed == 0 {
        return Err(Error::new(
            "Unsupported",
            "this program has no host for plugins",
        ));
    }
    let (ptr, len) = ((packed >> 32) as u32, (packed & 0xffff_ffff) as u32);
    // SAFETY: the host wrote `len` bytes at `ptr`, in memory it got from `pnxr_alloc`.
    let bytes = unsafe {
        Vec::from_raw_parts(ptr as usize as *mut u8, len as usize, (len as usize).max(1))
    };
    let answer: Value = serde_json::from_slice(&bytes)?;
    match answer.get("error") {
        Some(error) if !error.is_null() => Err(Error::new(
            error
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("Failed"),
            error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("failed"),
        )),
        _ => Ok(answer.get("ok").cloned().unwrap_or(Value::Null)),
    }
}

/// Natively (tests) there is no host: a test sets what files contain.
#[cfg(all(not(target_arch = "wasm32"), test))]
fn call(op: &str, args: Value) -> Result<Value> {
    crate::testing::with_backend(|backend| backend(op, &args))
}

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
fn call(_op: &str, _args: Value) -> Result<Value> {
    Err(Error::new(
        "Unsupported",
        "this program has no host for plugins",
    ))
}
