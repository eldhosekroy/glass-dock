//! What happens if the dock itself fails: it leaves a note about the reason, and it
//! starts again, unless it keeps failing.
//!
//! The notes stay on this PC, in a text file (see `file`). They say when and where
//! in the program it happened, or in which driver or other part of Windows, and
//! nothing about the user.

use std::fmt::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GENERIC_WRITE, HANDLE, HMODULE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT};
use windows::Win32::System::SystemInformation::GetLocalTime;

/// How often it starts again right after it failed.
const MOST: u32 = 5;
/// After this many seconds without a failure, the count begins again.
const CALM: u64 = 300;
/// The file becomes no longer than this, in bytes.
const LONG: u64 = 64 << 10;

/// Where the notes are.
pub fn file() -> PathBuf {
    let folder = if crate::TRIAL { "GlassDockTrial" } else { "GlassDock" };
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(folder).join("crashes.txt")
}

/// The same for Windows, made ready beforehand.
static FILE: OnceLock<Vec<u16>> = OnceLock::new();

/// From now on, a failure leaves a note.
pub fn watch() {
    let path = file();
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LONG) {
        let _ = std::fs::rename(&path, path.with_extension("old.txt"));
    }
    crate::version::build(); // looked up now, as later may be too late
    let _ = FILE.set(path.as_os_str().encode_wide().chain([0]).collect());
    std::panic::set_hook(Box::new(|about| {
        let what = about.payload().downcast_ref::<&str>().copied().or_else(|| about.payload().downcast_ref::<String>().map(String::as_str));
        let mut text = Text::new();
        let _ = match about.location() {
            Some(at) => write!(text, "{} (line {} of {})", what.unwrap_or("?"), at.line(), at.file()),
            None => write!(text, "{}", what.unwrap_or("?")),
        };
        note(text.as_str());
    }));
    unsafe { SetUnhandledExceptionFilter(Some(failed)) };
}

/// Adds a line to the notes.
pub fn note(what: &str) {
    let now = unsafe { GetLocalTime() };
    let mut text = Text::new();
    let _ = write!(
        text, "{:04}-{:02}-{:02} {:02}:{:02}:{:02}  Glass Dock {}, Windows {}: {what}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond, env!("CARGO_PKG_VERSION"), crate::version::build(),
    );
    unsafe { append(text.as_str().as_bytes()) };
    unsafe { append(b"\r\n") };
}

unsafe fn append(data: &[u8]) {
    let Some(path) = FILE.get() else { return };
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
    let Ok(to) = CreateFileW(PCWSTR(path.as_ptr()), GENERIC_WRITE.0, share, None, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, HANDLE::default()) else { return };
    let _ = SetFilePointer(to, 0, None, FILE_END);
    let _ = WriteFile(to, Some(data), None, None);
    let _ = CloseHandle(to);
}

/// Words in a place of a fixed size. After a failure it is not certain that there is
/// any other memory to have. What is too long is cut off.
struct Text {
    data: [u8; 600],
    end: usize,
}

impl Text {
    fn new() -> Text {
        Text { data: [0; 600], end: 0 }
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.data[..self.end]).unwrap_or("?")
    }
}

impl Write for Text {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        for c in s.chars() {
            let c = if c.is_control() { ' ' } else { c };
            if self.end + c.len_utf8() > self.data.len() {
                return Err(std::fmt::Error);
            }
            self.end += c.encode_utf8(&mut self.data[self.end..]).len();
        }
        Ok(())
    }
}

/// Windows calls this when the program did something impossible. Often that is a
/// graphics driver, or an add-on of another program for Explorer.
unsafe extern "system" fn failed(about: *const EXCEPTION_POINTERS) -> i32 {
    const END: i32 = 1; // EXCEPTION_EXECUTE_HANDLER: it ends, without a window about it
    let Some(record) = about.as_ref().and_then(|a| a.ExceptionRecord.as_ref()) else { return END };
    let at = record.ExceptionAddress as usize;
    let mut text = Text::new();
    let _ = write!(text, "error {:08X} in ", record.ExceptionCode.0);
    let mut module = HMODULE::default();
    let how = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    let mut path = [0u16; 260];
    let found = GetModuleHandleExW(how, PCWSTR(at as _), &mut module).is_ok();
    let n = if found { GetModuleFileNameW(module, &mut path) as usize } else { 0 };
    // Only the name of the file. Its folder could hold the name of the user.
    let name = path[..n.min(path.len())].rsplit(|c| *c == b'\\' as u16).next().unwrap_or_default();
    for c in char::decode_utf16(name.iter().copied()) {
        let _ = text.write_char(c.unwrap_or('?'));
    }
    let _ = write!(text, " at {:X}", at.wrapping_sub(module.0 as usize));
    note(text.as_str());
    END
}

/// Whether a program that ended with this code has failed. Otherwise it was closed,
/// for example in the Task Manager, or because Windows shuts down.
pub fn has_failed(code: u32) -> bool {
    const STOPPED: [u32; 2] = [0xC000_013A, 0xC000_0142];
    code >= 0xC000_0000 && !STOPPED.contains(&code)
}

/// Whether it may start again after it failed, and the how-manieth time in a row that
/// is. It ran for `lived` seconds.
pub fn next_try(tries: u32, lived: u64) -> Option<u32> {
    if lived >= CALM {
        Some(1)
    } else {
        (tries < MOST).then_some(tries + 1)
    }
}

/// Starts the dock again, or says why it does not.
pub fn start_again(tries: u32, lived: u64) {
    use windows::core::{w, HSTRING};
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};
    if let Some(tries) = next_try(tries, lived) {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).args(["--again", &tries.to_string()]).spawn();
        }
        return;
    }
    let text = HSTRING::from(format!("Glass Dock failed several times in a row, so it has stopped. The Windows taskbar is back.\n\nWhat happened is written here:\n{}", file().display()));
    unsafe { MessageBoxW(None, &text, w!("Glass Dock"), MB_ICONERROR) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_gives_up_only_if_it_keeps_failing() {
        let mut tries = 0;
        for next in 1..=MOST {
            assert_eq!(next_try(tries, 2), Some(next));
            tries = next;
        }
        assert_eq!(next_try(tries, 2), None);
        assert_eq!(next_try(tries, CALM), Some(1)); // it worked for a while in between
    }

    #[test]
    fn only_a_failure_counts_as_one() {
        for failure in [0xC000_0005, 0xC000_0409, 0xC000_00FD, 0xC000_0374, 0xE06D_7363] {
            assert!(has_failed(failure), "{failure:X}");
        }
        for other in [0, 1, 0x4001_0004, 0xC000_013A] {
            assert!(!has_failed(other), "{other:X}");
        }
    }

    #[test]
    fn a_long_text_is_cut_off() {
        let mut text = Text::new();
        assert!(write!(text, "{}", "é".repeat(500)).is_err());
        assert_eq!(text.as_str(), "é".repeat(300));
        let mut text = Text::new();
        write!(text, "a\r\nb").unwrap();
        assert_eq!(text.as_str(), "a  b");
    }
}
