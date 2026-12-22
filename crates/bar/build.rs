// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Does once, while building, what would take time at every start: the shader is compiled, which is
//! half a second, and the pictures of the helmet are unpacked. Both with parts of Windows itself.

use std::ffi::{CStr, c_char, c_void};
use std::path::{Path, PathBuf};
use std::{env, fs, ptr, slice};

/// The most shapes that are drawn in one go, as in src/glass.rs.
const MAX_SHAPES: &CStr = c"24";

fn main() {
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=src/glass.hlsl");
    let shader = fs::read_to_string("src/glass.hlsl").unwrap();
    for (name, entry, target) in [("vs", c"vs", c"vs_4_0"), ("ps", c"ps", c"ps_4_0"), ("ps-plain", c"ps", c"ps_4_0")] {
        fs::write(out.join(name), compile(&shader, entry, target, name == "ps-plain")).unwrap();
    }
    for name in ["helmet", "helmet-empty"] {
        let file = format!("../../assets/{name}.png");
        println!("cargo:rerun-if-changed={file}");
        fs::write(out.join(name), pixels(Path::new(&file))).unwrap();
    }
}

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

fn compile(text: &str, entry: &CStr, target: &CStr, plain: bool) -> Vec<u8> {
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

#[repr(C)]
#[derive(Default)]
struct Startup {
    version: u32,
    callback: usize,
    no_thread: i32,
    no_codecs: i32,
}

#[repr(C)]
struct Locked {
    width: u32,
    height: u32,
    stride: i32,
    format: i32,
    data: *const u8,
    reserved: usize,
}

#[link(name = "gdiplus", kind = "raw-dylib")]
unsafe extern "system" {
    fn GdiplusStartup(token: *mut usize, input: *const Startup, output: *mut c_void) -> i32;
    fn GdipCreateBitmapFromFile(name: *const u16, bitmap: *mut *mut c_void) -> i32;
    fn GdipBitmapLockBits(bitmap: *mut c_void, area: *const i32, flags: u32, format: i32, data: *mut Locked) -> i32;
}

/// A picture as premultiplied blue, green, red and alpha, its rows from top to bottom.
fn pixels(file: &Path) -> Vec<u8> {
    const READ: u32 = 1;
    const PREMULTIPLIED: i32 = 0xE200B;
    let name: Vec<u16> = file.to_str().unwrap().encode_utf16().chain([0]).collect();
    let (mut token, mut bitmap) = (0, ptr::null_mut());
    // Safe: the picture is never let go of, and this program ends right after it.
    unsafe {
        let mut data: Locked = std::mem::zeroed();
        assert_eq!(GdiplusStartup(&mut token, &Startup { version: 1, ..Default::default() }, ptr::null_mut()), 0);
        assert_eq!(GdipCreateBitmapFromFile(name.as_ptr(), &mut bitmap), 0, "{}", file.display());
        assert_eq!(GdipBitmapLockBits(bitmap, ptr::null(), READ, PREMULTIPLIED, &mut data), 0);
        assert_eq!((data.width, data.height), (192, 192), "crates/bar/src/glass.rs counts on this size");
        assert_eq!(data.stride, 4 * 192);
        slice::from_raw_parts(data.data, 4 * 192 * 192).to_vec()
    }
}
