//! What the Start menu shows about the user: the name, the picture of the account
//! and the files opened lately. All of it stays on this PC.

use crate::apps;
use crate::icons::Icon;
use crate::registry::{read_number, read_shared_text};
use crate::system::decode;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const PICTURES: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\AccountPicture\Users";
/// What `GetDriveTypeW` says about a drive in the network.
const REMOTE: u32 = 4;

/// The full name, or the one for signing in. It may have to ask the network.
pub fn name() -> String {
    let mut text = [0u16; 256];
    let mut size = text.len() as u32;
    let known = unsafe { GetUserNameExW(NameDisplay, PWSTR(text.as_mut_ptr()), &mut size) }.as_bool();
    let full = String::from_utf16_lossy(&text[..(size as usize).min(text.len())]);
    let full = full.trim_end_matches('\0').trim();
    if known && !full.is_empty() {
        return full.to_string();
    }
    std::env::var("USERNAME").unwrap_or_default()
}

/// The picture of the account, as a square of `side` pixels.
pub fn picture(side: u32) -> Option<Icon> {
    let key = format!(r"{PICTURES}\{}", account()?);
    let sizes = [48, 64, 96, 192, 208, 240, 448].into_iter().filter(|s| *s >= side);
    let file = sizes.filter_map(|s| read_shared_text(&key, &format!("Image{s}"))).next()?;
    decode(&std::fs::read(file).ok()?, side).ok()
}

/// Windows' own name for this account.
fn account() -> Option<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        // As numbers of 8 bytes, because it begins with an address.
        let mut data = [0u64; 32];
        let mut size = 0;
        let read = GetTokenInformation(token, TokenUser, Some(data.as_mut_ptr() as _), size_of_val(&data) as u32, &mut size);
        let _ = CloseHandle(token);
        read.ok()?;
        let user = &*(data.as_ptr() as *const TOKEN_USER);
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text).ok()?;
        let name = text.to_string().ok();
        let _ = windows::Win32::Foundation::LocalFree(windows::Win32::Foundation::HLOCAL(text.0 as _));
        name
    }
}

/// A file that was opened lately.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recent {
    pub name: String,
    pub path: String,
    /// In seconds.
    pub age: i64,
}

/// The files opened last, newest first. Windows keeps a shortcut to each of them.
/// None, if the user has switched that off in Windows.
pub fn recent(most: usize) -> Vec<Recent> {
    if read_number(EXPLORER, "Start_TrackDocs") == Some(0) {
        return Vec::new();
    }
    let folder = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Recent");
    let mut links: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|f| {
        let path = f.path();
        let link = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
        link.then(|| Some((f.metadata().ok()?.modified().ok()?, path)))?
    }).collect();
    links.sort_by(|a, b| b.0.cmp(&a.0));
    let mut found: Vec<Recent> = Vec::new();
    for (time, link) in links.into_iter().take(60) {
        if found.len() == most {
            break;
        }
        let Some(path) = apps::target_of(&link.to_string_lossy()).filter(|p| is_file(p)) else { continue };
        if !found.iter().any(|f| f.path.eq_ignore_ascii_case(&path)) {
            let name = Path::new(&path).file_name().unwrap_or_default().to_string_lossy().into_owned();
            let age = time.elapsed().map_or(0, |t| t.as_secs() as i64);
            found.push(Recent { name, path, age });
        }
    }
    found
}

/// A document or a picture that is still there. The network is not asked, as it
/// may take long to answer.
fn is_file(path: &str) -> bool {
    const PROGRAMS: [&str; 7] = [".exe", ".msi", ".lnk", ".url", ".dll", ".bat", ".tmp"];
    let low = path.to_lowercase();
    let drive = low.get(..3).filter(|d| d.ends_with(r":\"));
    let here = drive.is_some_and(|d| unsafe { GetDriveTypeW(PCWSTR(HSTRING::from(d).as_ptr())) } != REMOTE);
    here && !low.contains(r"\appdata\local\temp\") && !PROGRAMS.iter().any(|p| low.ends_with(p)) && Path::new(path).is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_documents_on_this_pc_are_shown() {
        let exe = std::env::current_exe().unwrap();
        let toml = std::env::current_dir().unwrap().join("Cargo.toml");
        assert!(is_file(&toml.to_string_lossy()));
        assert!(!is_file(&exe.to_string_lossy()));
        assert!(!is_file(r"\\server\share\Plan.docx"));
        assert!(!is_file("https://example.com/Plan.docx"));
        assert!(!is_file(r"C:\no such folder\Plan.docx"));
        assert!(!is_file(r"C:\"));
    }

    #[test]
    fn the_account_is_known() {
        assert!(account().is_some_and(|a| a.starts_with("S-1-")));
        assert!(!name().is_empty());
    }
}
