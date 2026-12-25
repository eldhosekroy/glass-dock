//! Reading and writing the current user's registry. What applies to the whole PC
//! is only ever read.

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;

pub fn read_bytes(key: &str, name: &str) -> Option<Vec<u8>> {
    read(HKEY_CURRENT_USER, key, name, RRF_RT_REG_BINARY)
}

pub fn read_number(key: &str, name: &str) -> Option<u32> {
    let data = read(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD)?;
    Some(u32::from_le_bytes(data.try_into().ok()?))
}

pub fn read_text(key: &str, name: &str) -> Option<String> {
    text_in(HKEY_CURRENT_USER, key, name)
}

/// A setting for the whole PC.
pub fn read_shared_text(key: &str, name: &str) -> Option<String> {
    text_in(HKEY_LOCAL_MACHINE, key, name)
}

fn text_in(root: HKEY, key: &str, name: &str) -> Option<String> {
    let data = read(root, key, name, RRF_RT_REG_SZ)?;
    let text: Vec<u16> = data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    Some(String::from_utf16_lossy(&text))
}

fn read(root: HKEY, key: &str, name: &str, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    unsafe {
        let mut size = 0u32;
        if RegGetValueW(root, &key, &name, kind, None, None, Some(&mut size)) != ERROR_SUCCESS {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        let found = RegGetValueW(root, &key, &name, kind, None, Some(data.as_mut_ptr() as _), Some(&mut size));
        data.truncate(size as usize);
        (found == ERROR_SUCCESS).then_some(data)
    }
}

pub fn write_number(key: &str, name: &str, value: u32) {
    write(key, name, REG_DWORD, &value.to_le_bytes());
}

pub fn write_text(key: &str, name: &str, value: &str) {
    let data: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    write(key, name, REG_SZ, &data);
}

fn write(key: &str, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, kind.0, Some(data.as_ptr() as _), data.len() as u32);
    }
}

pub fn delete(key: &str, name: &str) {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()));
    }
}

/// Deletes an empty key.
pub fn delete_key(key: &str) {
    unsafe {
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(key));
    }
}
