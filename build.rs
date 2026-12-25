//! Compiles the shaders and puts logo/GlassDock.ico into the app. The resource
//! section is written here directly, so building needs no resource compiler.

use std::ffi::{c_char, c_void, CStr, CString};
use std::{env, fs, path::Path, ptr::null_mut};

const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
const ENGLISH_US: u32 = 0x409;
const SUBDIRECTORY: u32 = 0x8000_0000;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/dock.hlsl");
    println!("cargo:rerun-if-changed=logo/GlassDock.ico");
    let out = env::var("OUT_DIR").unwrap();
    let source = fs::read("src/dock.hlsl").expect("src/dock.hlsl is missing");
    for (entry, target) in [
        ("quad", "vs_4_0"),
        ("pour", "vs_4_0"),
        ("glass", "ps_4_0"),
        ("sprite", "ps_4_0"),
        ("plain", "ps_4_0"),
        ("poured", "ps_4_0"),
    ] {
        let code = compile(&source, entry, target);
        fs::write(Path::new(&out).join(format!("{entry}.cso")), code).unwrap();
    }
    if let Ok(ico) = fs::read("logo/GlassDock.ico") {
        let object = Path::new(&out).join("icon.o");
        fs::write(&object, object_file(&ico)).expect("could not write the icon");
        println!("cargo:rustc-link-arg-bins={}", object.display());
    }
}

// ---------------------------------------------------------------------------
// Shaders: Windows itself contains the compiler.

extern "system" {
    fn LoadLibraryA(name: *const c_char) -> *mut c_void;
    fn GetProcAddress(library: *mut c_void, name: *const c_char) -> *mut c_void;
}

type D3DCompile = unsafe extern "system" fn(
    *const u8, usize, *const c_char, *const c_void, *mut c_void, *const c_char, *const c_char,
    u32, u32, *mut *mut c_void, *mut *mut c_void,
) -> i32;

/// The bytes of an ID3DBlob.
unsafe fn blob(p: *mut c_void) -> Vec<u8> {
    if p.is_null() {
        return Vec::new();
    }
    let method = |i: usize| *(*(p as *const *const *const c_void)).add(i);
    let data: unsafe extern "system" fn(*mut c_void) -> *const u8 = std::mem::transmute(method(3));
    let size: unsafe extern "system" fn(*mut c_void) -> usize = std::mem::transmute(method(4));
    std::slice::from_raw_parts(data(p), size(p)).to_vec()
}

fn compile(source: &[u8], entry: &str, target: &str) -> Vec<u8> {
    const OPTIMIZE: u32 = 1 << 15;
    unsafe {
        let library = LoadLibraryA(c"d3dcompiler_47.dll".as_ptr());
        let function = GetProcAddress(library, c"D3DCompile".as_ptr());
        assert!(!function.is_null(), "Windows' shader compiler is missing");
        let compile: D3DCompile = std::mem::transmute(function);
        let (entry_c, target_c) = (CString::new(entry).unwrap(), CString::new(target).unwrap());
        let (mut code, mut errors) = (null_mut(), null_mut());
        let result = compile(
            source.as_ptr(), source.len(), c"dock.hlsl".as_ptr(), null_mut(), null_mut(),
            entry_c.as_ptr(), target_c.as_ptr(), OPTIMIZE, 0, &mut code, &mut errors,
        );
        let mut errors = blob(errors);
        errors.push(0);
        let text = CStr::from_bytes_until_nul(&errors).unwrap().to_string_lossy();
        assert!(result >= 0, "{entry}: {text}");
        blob(code)
    }
}

// ---------------------------------------------------------------------------
// The icon.

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// The pictures of an .ico file, plus the list that Windows picks a size from.
fn resources(ico: &[u8]) -> Vec<(u32, u32, Vec<u8>)> {
    let count = u16_at(ico, 4);
    let mut group = ico[..6].to_vec();
    let mut all = Vec::new();
    for i in 0..count {
        let entry = &ico[6 + 16 * i as usize..][..16];
        let (size, start) = (u32_at(entry, 8) as usize, u32_at(entry, 12) as usize);
        all.push((RT_ICON, i as u32 + 1, ico[start..start + size].to_vec()));
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&(i + 1).to_le_bytes());
    }
    all.push((RT_GROUP_ICON, 1, group));
    all
}

/// A directory table: a 16-byte header, then (id, offset) pairs.
fn table(out: &mut Vec<u8>, entries: &[(u32, u32)]) {
    out.extend_from_slice(&[0; 14]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for (id, offset) in entries {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
    }
}

/// A COFF object holding one .rsrc section: type > id > language > data.
fn object_file(ico: &[u8]) -> Vec<u8> {
    let items = resources(ico);
    let n = items.len() as u32;
    let icons = n - 1;
    let ids_at = 16 + 2 * 8;
    let group_at = ids_at + 16 + icons * 8;
    let languages_at = group_at + 16 + 8;
    let records_at = languages_at + n * 24;
    let mut data_at = records_at + n * 16;

    let mut section = Vec::new();
    table(&mut section, &[(RT_ICON, SUBDIRECTORY | ids_at), (RT_GROUP_ICON, SUBDIRECTORY | group_at)]);
    let language = |i: u32| SUBDIRECTORY | (languages_at + i * 24);
    let ids: Vec<_> = (0..icons).map(|i| (items[i as usize].1, language(i))).collect();
    table(&mut section, &ids);
    table(&mut section, &[(1, language(icons))]);
    for i in 0..n {
        table(&mut section, &[(ENGLISH_US, records_at + i * 16)]);
    }
    for (_, _, data) in &items {
        for value in [data_at, data.len() as u32, 0, 0] {
            section.extend_from_slice(&value.to_le_bytes());
        }
        data_at += (data.len() as u32 + 7) & !7;
    }
    for (_, _, data) in &items {
        section.extend_from_slice(data);
        section.resize((section.len() + 7) & !7, 0);
    }

    let relocations_at = 20 + 40 + section.len() as u32;
    let symbols_at = relocations_at + n * 10;
    let mut out = Vec::new();
    // File header: x86-64, one section, no date so builds are repeatable.
    out.extend_from_slice(&0x8664u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    for value in [0, symbols_at, 1, 0] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    // Section header: readable data, aligned to 8 bytes.
    out.extend_from_slice(b".rsrc\0\0\0");
    for value in [0, 0, section.len() as u32, 60, relocations_at, 0, n, 0x4040_0040] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&section);
    // The linker turns each data offset into an address (IMAGE_REL_AMD64_ADDR32NB).
    for i in 0..n {
        out.extend_from_slice(&(records_at + i * 16).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&3u16.to_le_bytes());
    }
    // One symbol, for the section itself, then an empty string table.
    out.extend_from_slice(b".rsrc\0\0\0");
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&[3, 0]);
    out.extend_from_slice(&4u32.to_le_bytes());
    out
}
