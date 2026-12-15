use std::{ffi::c_void, path::PathBuf, ptr, slice};

use crate::{
    ABI_VERSION, CoreHandle, MAX_REQUEST_BYTES, error_json, protocol::routing::dispatch_core,
};

#[repr(C)]
pub struct ByteBuffer {
    pub data: *mut u8,
    pub length: usize,
}

fn make_buffer(bytes: Vec<u8>) -> ByteBuffer {
    let boxed = bytes.into_boxed_slice();
    let length = boxed.len();
    let data = Box::into_raw(boxed).cast::<u8>();
    ByteBuffer { data, length }
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn waypoint_core_abi_version() -> u32 {
    ABI_VERSION
}

/// # Safety
/// `data_directory` must point to `length` readable UTF-8 bytes for this call.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn waypoint_core_create(
    data_directory: *const u8,
    length: usize,
) -> *mut c_void {
    if data_directory.is_null() || length == 0 || length > 32 * 1024 {
        return ptr::null_mut();
    }
    let result = std::panic::catch_unwind(|| {
        // SAFETY: pointer validity and length are part of this function's C ABI contract.
        let bytes = unsafe { slice::from_raw_parts(data_directory, length) };
        let path = std::str::from_utf8(bytes).ok()?;
        let core = CoreHandle::open(PathBuf::from(path)).ok()?;
        Some(Box::into_raw(Box::new(core)).cast())
    });
    result.ok().flatten().unwrap_or(ptr::null_mut())
}

/// # Safety
/// `handle` must be a live pointer returned by `waypoint_core_create` and must
/// not be used again after this function returns.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn waypoint_core_destroy(handle: *mut c_void) {
    if handle.is_null() {
        return;
    }
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: the caller guarantees this is a live, uniquely owned handle.
        drop(unsafe { Box::from_raw(handle.cast::<CoreHandle>()) });
    });
}

/// # Safety
/// `handle` must be live; `request` must point to `length` readable bytes for
/// this call. The caller owns the returned buffer and must release it once.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn waypoint_core_dispatch(
    handle: *mut c_void,
    request: *const u8,
    length: usize,
) -> ByteBuffer {
    if handle.is_null() || request.is_null() || length == 0 || length > MAX_REQUEST_BYTES {
        return make_buffer(error_json("invalid_request", "request buffer is invalid"));
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: pointer validity and length are part of this function's C ABI contract.
        let bytes = unsafe { slice::from_raw_parts(request, length) };
        // SAFETY: the C ABI caller guarantees a live handle for this call.
        let core = unsafe { &*handle.cast::<CoreHandle>() };
        dispatch_core(core, bytes)
    }));
    match result {
        Ok(bytes) => make_buffer(bytes),
        Err(_) => make_buffer(error_json(
            "internal_error",
            "Waypoint could not complete the request",
        )),
    }
}

/// # Safety
/// `buffer` must be a buffer previously returned by `waypoint_core_dispatch`;
/// do not free it more than once.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn waypoint_core_buffer_free(buffer: ByteBuffer) {
    if buffer.data.is_null() {
        return;
    }
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: the buffer is created from a boxed slice in `make_buffer`.
        let slice = ptr::slice_from_raw_parts_mut(buffer.data, buffer.length);
        drop(unsafe { Box::from_raw(slice) });
    });
}
