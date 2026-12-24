// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What build.rs asks Windows for: the shader compiler.

use std::ffi::{CStr, c_char, c_void};
use std::{ptr, slice};

/// The most shapes that are drawn in one go, as in src/glass.rs.
const MAX_SHAPES: &CStr = c"24";

#[repr(C)]
struct Define {
    name: *const c_char,
    value: *const c_char,
}

/// The two first methods every blob has after those of IUnknown.
#[repr(C)]
struct BlobMethods {
    unknown: [usize; 3],
    data: unsafe extern "system" fn(*mut Blob) -> *const u8,
    size: unsafe extern "system" fn(*mut Blob) -> usize,
}

#[repr(C)]
struct Blob {
    methods: *const BlobMethods,
}

#[link(name = "d3dcompiler_47", kind = "raw-dylib")]
unsafe extern "system" {
    fn D3DCompile(
        text: *const u8,
        size: usize,
        name: *const c_char,
        defines: *const Define,
        include: *const c_void,
        entry: *const c_char,
        target: *const c_char,
        flags: u32,
        effects: u32,
        code: *mut *mut Blob,
        errors: *mut *mut Blob,
    ) -> i32;
}

pub fn compile(text: &str, entry: &CStr, target: &CStr, plain: bool) -> Vec<u8> {
    const BEST_CODE: u32 = 1 << 15;
    let define = |name: &CStr, value: &CStr| Define { name: name.as_ptr(), value: value.as_ptr() };
    let end = || Define { name: ptr::null(), value: ptr::null() };
    let defines = [define(c"MANY", MAX_SHAPES), if plain { define(c"PLAIN", c"1") } else { end() }, end()];
    let (mut code, mut errors) = (ptr::null_mut(), ptr::null_mut());
    // Safe: all pointers live until the call is over, and Windows fills in the two blobs.
    unsafe {
        let result = D3DCompile(
            text.as_ptr(),
            text.len(),
            c"glass".as_ptr(),
            defines.as_ptr(),
            ptr::null(),
            entry.as_ptr(),
            target.as_ptr(),
            BEST_CODE,
            0,
            &mut code,
            &mut errors,
        );
        assert!(result >= 0, "{}", String::from_utf8_lossy(&bytes(errors)));
        bytes(code)
    }
}

unsafe fn bytes(blob: *mut Blob) -> Vec<u8> {
    unsafe {
        let methods = &*(*blob).methods;
        slice::from_raw_parts((methods.data)(blob), (methods.size)(blob)).to_vec()
    }
}
