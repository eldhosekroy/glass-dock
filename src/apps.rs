//! Which apps are open, which are pinned, and how to open, show and close them.

use crate::icons;
use crate::registry;
use crate::wallpaper::take_string;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use windows::core::{w, Interface, Result, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_Link_TargetParsingPath};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What makes two windows belong to the same app.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppId {
    /// The name an app gives itself for the taskbar. Many have none.
    pub model: String,
    pub exe: String,
}

impl AppId {
    /// Whether a window with the identity `other` belongs to this app.
    pub fn owns(&self, other: &AppId) -> bool {
        let same_exe = !self.exe.is_empty() && self.exe.eq_ignore_ascii_case(&other.exe);
        if !self.model.is_empty() && self.model.eq_ignore_ascii_case(&other.model) {
            return true;
        }
        // For programs that give themselves no name, the Start menu uses the path.
        let unnamed = |s: &str| s.is_empty() || s.contains('\\');
        if unnamed(&self.model) || unnamed(&other.model) {
            return same_exe;
        }
        // "Chrome.UserData.Profile1" is still Chrome, but a web app installed
        // with Chrome ("Chrome._crx_…") is an app of its own.
        let web_app = |s: &str| s.contains("_crx_");
        let (a, b) = (self.model.to_lowercase(), other.model.to_lowercase());
        same_exe && !web_app(&a) && !web_app(&b) && (a.starts_with(&b) || b.starts_with(&a))
    }

    /// Whether this is a packaged (Store) app.
    fn packaged(&self) -> bool {
        self.model.contains('!')
    }

    /// Everything Explorer may know this app by, best first.
    pub fn places(&self) -> Vec<String> {
        let mut all = Vec::new();
        if !self.model.is_empty() {
            all.push(format!(r"shell:AppsFolder\{}", self.model));
        }
        if !self.exe.is_empty() && !self.packaged() {
            all.push(self.exe.clone());
        }
        all
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub handle: isize,
    pub id: AppId,
}

pub fn hwnd(handle: isize) -> HWND {
    HWND(handle as *mut c_void)
}

// ---------------------------------------------------------------------------
// Open windows.

/// Remembers which app each window belongs to, so that it is only asked once.
#[derive(Default)]
pub struct Windows {
    known: HashMap<isize, (u32, AppId)>,
}

impl Windows {
    /// All windows that belong on a taskbar, the one in front first.
    pub fn list(&mut self) -> Vec<Window> {
        let mut found: Vec<isize> = Vec::new();
        unsafe extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
            if belongs_on_taskbar(window) {
                (*(list.0 as *mut Vec<isize>)).push(window.0 as isize);
            }
            true.into()
        }
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut _ as isize));
        }
        self.known.retain(|handle, _| found.contains(handle));
        found.into_iter().filter_map(|handle| Some(Window { handle, id: self.identify(handle)? })).collect()
    }

    fn identify(&mut self, handle: isize) -> Option<AppId> {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd(handle), Some(&mut pid)) };
        if let Some((known, id)) = self.known.get(&handle) {
            // Windows reuses handles, so the process has to match too.
            if *known == pid {
                return Some(id.clone());
            }
        }
        let id = identify(hwnd(handle), pid)?;
        self.known.insert(handle, (pid, id.clone()));
        Some(id)
    }
}

unsafe fn belongs_on_taskbar(window: HWND) -> bool {
    if !IsWindowVisible(window).as_bool() {
        return false;
    }
    let style = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
    let wants = style.contains(WS_EX_APPWINDOW);
    if style.contains(WS_EX_TOOLWINDOW) || (style.contains(WS_EX_NOACTIVATE) && !wants) {
        return false;
    }
    if !wants && GetWindow(window, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
        return false;
    }
    if GetWindowTextLengthW(window) == 0 || !GetPropW(window, w!("ITaskList_Deleted")).is_invalid() {
        return false;
    }
    // Hidden by Windows itself: on another virtual desktop, or a suspended app.
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
    cloaked == 0
}

/// Which app a window belongs to, also one that is not on the taskbar.
pub fn id_of(handle: isize) -> Option<AppId> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd(handle), Some(&mut pid)) };
    identify(hwnd(handle), pid)
}

/// The main window that a dialog belongs to, or the window itself.
pub fn main_window(handle: isize) -> isize {
    let main = unsafe { GetAncestor(hwnd(handle), GA_ROOTOWNER) }.0 as isize;
    if main == 0 { handle } else { main }
}

pub fn class_of(handle: isize) -> String {
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd(handle), &mut name) }.max(0) as usize;
    String::from_utf16_lossy(&name[..n])
}

/// Whether this is one of the dock's own windows. Its settings do not count, as they
/// are an app like any other.
pub fn is_own(handle: isize) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd(handle), Some(&mut pid)) };
    pid == std::process::id() && class_of(handle) != "GlassDockApp"
}

/// Whether this is the desktop, or nothing at all.
pub fn is_desktop(handle: isize) -> bool {
    handle == 0 || matches!(class_of(handle).as_str(), "Progman" | "WorkerW")
}

fn identify(window: HWND, pid: u32) -> Option<AppId> {
    let mut id = process(pid);
    unsafe {
        if let Ok(store) = SHGetPropertyStoreForWindow::<_, IPropertyStore>(window) {
            if let Some(model) = store.GetValue(&PKEY_AppUserModel_ID).ok().map(|v| v.to_string()).filter(|s| !s.is_empty()) {
                id.model = model;
            }
        }
        if id.exe.to_lowercase().ends_with(r"\applicationframehost.exe") {
            // The frame of a Store app. The app itself is a window inside it,
            // which arrives a moment later.
            if let Ok(inside) = FindWindowExW(window, None, w!("Windows.UI.Core.CoreWindow"), None) {
                let mut pid = 0;
                GetWindowThreadProcessId(inside, Some(&mut pid));
                let app = process(pid);
                id.exe = app.exe;
                if id.model.is_empty() {
                    id.model = app.model;
                }
            }
            if id.model.is_empty() {
                return None;
            }
        }
    }
    (!id.exe.is_empty() || !id.model.is_empty()).then_some(id)
}

fn process(pid: u32) -> AppId {
    let mut id = AppId::default();
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return id };
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        if QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut size).is_ok() {
            id.exe = lasting_path(String::from_utf16_lossy(&buf[..size as usize]));
        }
        let mut size = buf.len() as u32;
        if GetApplicationUserModelId(process, &mut size, PWSTR(buf.as_mut_ptr())) == ERROR_SUCCESS {
            id.model = String::from_utf16_lossy(&buf[..(size as usize).saturating_sub(1)]);
        }
        let _ = CloseHandle(process);
    }
    id
}

/// Some apps live in a new folder after each update, `App\\app-1.2.3\\App.exe`, and
/// keep a starter beside it, `App\\App.exe`. The starter is the one to remember.
fn lasting_path(exe: String) -> String {
    let mut parts: Vec<&str> = exe.split('\\').collect();
    let version = |s: &str| s.strip_prefix("app-").is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()));
    if parts.len() > 2 && version(parts[parts.len() - 2]) {
        parts.remove(parts.len() - 2);
        let starter = parts.join("\\");
        if std::path::Path::new(&starter).is_file() {
            return starter;
        }
    }
    exe
}

pub fn title(handle: isize) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd(handle), &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// How large the live picture of a window is, shown in the window `on`.
pub fn picture_size(on: HWND, handle: isize) -> (f32, f32) {
    use windows::Win32::Graphics::Dwm::{DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail};
    let ask = || unsafe {
        let link = DwmRegisterThumbnail(on, hwnd(handle)).ok()?;
        let size = DwmQueryThumbnailSourceSize(link).ok();
        let _ = DwmUnregisterThumbnail(link);
        size.filter(|s| s.cx > 0 && s.cy > 0).map(|s| (s.cx as f32, s.cy as f32))
    };
    ask().unwrap_or((160.0, 100.0))
}

pub fn exists(handle: isize) -> bool {
    unsafe { IsWindow(hwnd(handle)).as_bool() }
}

pub fn is_minimized(handle: isize) -> bool {
    unsafe { IsIconic(hwnd(handle)).as_bool() }
}

/// Brings a window to the front, also when it is minimised.
pub fn show(handle: isize) {
    unsafe {
        let window = hwnd(handle);
        if IsIconic(window).as_bool() {
            // Not SW_RESTORE directly: a window that hangs would hang the dock.
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        let front = GetLastActivePopup(window);
        let front = if IsWindowVisible(front).as_bool() { front } else { window };
        let _ = SetForegroundWindow(front);
    }
}

pub fn minimize(handle: isize) {
    unsafe {
        let _ = ShowWindowAsync(hwnd(handle), SW_MINIMIZE);
    }
}

pub fn is_maximized(handle: isize) -> bool {
    unsafe { IsZoomed(hwnd(handle)).as_bool() }
}

/// Fills the screen with a window, or gives it its size from before.
pub fn zoom(handle: isize) {
    unsafe {
        let _ = ShowWindowAsync(hwnd(handle), if is_maximized(handle) { SW_RESTORE } else { SW_MAXIMIZE });
    }
}

/// Asks a window to close, like its X button.
pub fn close(handle: isize) {
    unsafe {
        let _ = PostMessageW(hwnd(handle), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0));
    }
}

/// Opens a program, a shortcut, a Store app or a file, like a double-click. Can
/// take a while.
pub fn open(target: &str) -> bool {
    let target = HSTRING::from(target);
    // The thread that calls this ends right after. Without NOASYNC, Windows may still
    // be at work on it then, which can take the whole program down.
    let mut how = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: windows::core::PCWSTR(target.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut how) }.is_ok()
}

// ---------------------------------------------------------------------------
// Pinned apps.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pin {
    pub name: String,
    pub id: AppId,
    /// A shortcut that opens it, if there is one.
    pub link: String,
}

impl Pin {
    /// Everything that may open this app or have its icon, best first.
    pub fn places(&self) -> Vec<String> {
        let mut all = self.id.places();
        if !self.link.is_empty() && std::path::Path::new(&self.link).is_file() {
            all.insert(0, self.link.clone());
        }
        all
    }

    fn to_line(&self) -> String {
        [&self.name, &self.id.model, &self.id.exe, &self.link].map(|s| s.replace(['\t', '\n'], " ")).join("\t")
    }

    fn from_line(line: &str) -> Option<Pin> {
        let mut parts = line.split('\t').map(str::to_string);
        let (name, model, exe, link) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        Some(Pin { name, id: AppId { model, exe }, link })
    }
}

/// The pins as one text, for the registry.
pub fn save_pins(pins: &[Pin]) -> String {
    pins.iter().map(Pin::to_line).collect::<Vec<_>>().join("\n")
}

pub fn read_pins(text: &str) -> Vec<Pin> {
    text.lines().filter_map(Pin::from_line).collect()
}

/// What is pinned to the Windows taskbar, in the same order. Only reads.
pub fn taskbar_pins() -> Vec<Pin> {
    let blob = registry::read_bytes(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband", "Favorites");
    let mut pins: Vec<Pin> = item_lists(&blob.unwrap_or_default())
        .iter()
        .filter_map(|list| unsafe {
            // The shortcut's data must end with a zero length, or Windows would
            // read past it.
            let item: IShellItem2 = SHCreateItemFromIDList(list.as_ptr() as *const ITEMIDLIST).ok()?;
            read_pin(&item).ok()
        })
        .collect();
    if pins.is_empty() {
        let mut links: Vec<PathBuf> = std::fs::read_dir(pinned_folder())
            .map(|all| all.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "lnk")).collect())
            .unwrap_or_default();
        links.sort();
        pins = links.iter().filter_map(|p| pin_from_file(&p.to_string_lossy())).collect();
    }
    pins
}

/// All apps of the Start menu by name, the ones for looking after Windows last.
pub fn installed() -> Vec<Pin> {
    let mut all: Vec<(bool, String, Pin)> = Vec::new();
    let mut read = || -> Result<()> {
        unsafe {
            let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            let list: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            loop {
                let mut found = [None];
                let mut count = 0;
                let _ = list.Next(&mut found, Some(&mut count));
                let Some(item) = found[0].take().filter(|_| count == 1) else { return Ok(()) };
                let Ok(item) = item.cast::<IShellItem2>() else { continue };
                let target = item.GetString(&PKEY_Link_TargetParsingPath).map(take_string).unwrap_or_default();
                let Ok(pin) = read_pin(&item) else { continue };
                if !pin.id.model.is_empty() && is_app(&pin.name, &target) {
                    all.push((is_tool(&target), pin.name.to_lowercase(), pin));
                }
            }
        }
    };
    let _ = read();
    all.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    all.dedup_by(|a, b| a.2.id == b.2.id);
    all.into_iter().map(|(_, _, pin)| pin).collect()
}

/// The Start menu also holds uninstallers, help files and links to web pages.
fn is_app(name: &str, target: &str) -> bool {
    const NOT_APPS: [&str; 9] = ["uninstall", "readme", "read me", "release notes", "documentation", "website", "web site", "license", "licence"];
    const NOT_PROGRAMS: [&str; 9] = [".html", ".htm", ".chm", ".pdf", ".txt", ".url", ".rtf", ".md", ".hlp"];
    let (name, target) = (name.to_lowercase(), target.to_lowercase());
    let web = target.starts_with("http:") || target.starts_with("https:");
    !web && !NOT_APPS.iter().any(|n| name.contains(n)) && !NOT_PROGRAMS.iter().any(|e| target.ends_with(e))
}

fn is_tool(target: &str) -> bool {
    let target = target.to_lowercase();
    target.ends_with(".msc") || target.contains(r"\windows\system32\") || target.contains(r"\windows\syswow64\")
}

/// Puts this program into the user's Start menu, or takes it out again.
pub fn list_itself(on: bool) {
    let Ok(exe) = std::env::current_exe() else { return };
    let exe = exe.to_string_lossy().into_owned();
    unsafe {
        let Ok(folder) = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_DEFAULT, None).map(take_string) else { return };
        let path = format!(r"{folder}\Glass Dock.lnk");
        // A shortcut to another copy is replaced, but only its own is removed.
        let own = pin_from_file(&path).is_some_and(|p| p.id.exe.eq_ignore_ascii_case(&exe));
        if on && !own {
            let _ = make_link(&path, &exe);
        } else if !on && own {
            let _ = std::fs::remove_file(path);
        }
    }
}

unsafe fn make_link(path: &str, exe: &str) -> Result<()> {
    use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER};
    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
    link.SetPath(&HSTRING::from(exe))?;
    link.SetDescription(w!("The dock, the menu bar and their settings"))?;
    link.cast::<IPersistFile>()?.Save(&HSTRING::from(path), true)
}

fn pinned_folder() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar")
}

fn pin_from_file(path: &str) -> Option<Pin> {
    unsafe {
        let item: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        read_pin(&item).ok()
    }
}

/// Where a shortcut leads.
pub fn target_of(link: &str) -> Option<String> {
    unsafe {
        let item: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(link), None).ok()?;
        item.GetString(&PKEY_Link_TargetParsingPath).map(take_string).ok()
    }
}

unsafe fn read_pin(item: &IShellItem2) -> Result<Pin> {
    let text = |key: &PROPERTYKEY| item.GetString(key).map(take_string).unwrap_or_default();
    let plain: IShellItem = item.cast()?;
    let path = plain.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).map(take_string)?;
    let name = plain.GetDisplayName(SIGDN_NORMALDISPLAY).map(take_string)?;
    let link = if path.to_lowercase().ends_with(".lnk") { path } else { String::new() };
    let target = text(&PKEY_Link_TargetParsingPath);
    // Only real programs count; a shortcut can also point to a web page.
    let exe = if target.to_lowercase().ends_with(".exe") { target } else { String::new() };
    let mut id = AppId { model: text(&PKEY_AppUserModel_ID), exe };
    if id.exe.is_empty() && id.model.eq_ignore_ascii_case("Microsoft.Windows.Explorer") {
        id.exe = format!(r"{}\explorer.exe", std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()));
    }
    let name = name.strip_suffix(".lnk").unwrap_or(&name).to_string();
    Ok(Pin { name, id, link })
}

/// Splits Explorer's list of pins: for each a zero byte, a length, and the shell's
/// address of the item. Everything is checked, as the format is not documented.
fn item_lists(blob: &[u8]) -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    let mut rest = blob;
    while rest.len() > 5 && rest[0] == 0 {
        let size = u32::from_le_bytes([rest[1], rest[2], rest[3], rest[4]]) as usize;
        let Some(list) = rest[5..].get(..size) else { break };
        if well_formed(list) {
            all.push(list.to_vec());
        }
        rest = &rest[5 + size..];
    }
    all
}

/// Whether the parts of a shell address fit into it and end with a zero length.
fn well_formed(mut list: &[u8]) -> bool {
    while list.len() >= 2 {
        let size = u16::from_le_bytes([list[0], list[1]]) as usize;
        if size == 0 {
            return true;
        }
        match list.get(size..) {
            Some(rest) if size > 2 => list = rest,
            _ => return false,
        }
    }
    false
}

/// A name for an app that was never pinned.
pub fn name_of(id: &AppId, window: Option<isize>) -> String {
    let from_apps = (!id.model.is_empty()).then(|| icons::name_of(&format!(r"shell:AppsFolder\{}", id.model)).ok()).flatten();
    from_apps
        .or_else(|| icons::describe(&id.exe))
        .or_else(|| window.map(title).filter(|t| !t.is_empty()))
        .unwrap_or_else(|| {
            let file = id.exe.rsplit('\\').next().unwrap_or_default();
            file.strip_suffix(".exe").unwrap_or(file).to_string()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(model: &str, exe: &str) -> AppId {
        AppId { model: model.into(), exe: exe.into() }
    }

    #[test]
    fn windows_find_their_app() {
        let chrome = id("Chrome", r"C:\chrome.exe");
        assert!(chrome.owns(&id("", r"c:\CHROME.exe")));
        assert!(chrome.owns(&id("Chrome.UserData.Profile1", r"C:\chrome.exe")));
        assert!(!chrome.owns(&id("Chrome._crx_abc", r"C:\chrome.exe")));
        assert!(!chrome.owns(&id("Other", r"C:\chrome.exe")));
        assert!(!id("", "").owns(&id("", "")));
        assert!(id("A!App", "").owns(&id("a!app", r"C:\a.exe")));
    }

    #[test]
    fn a_path_is_not_a_name() {
        let start_menu = id(r"{6D809377-6AF0-444B-8957-A3773F02200E}\Tool\tool.exe", r"C:\Program Files\Tool\tool.exe");
        assert!(start_menu.owns(&id("Maker.Tool", r"c:\program files\tool\Tool.exe")));
        assert!(!start_menu.owns(&id("Maker.Tool", r"C:\other.exe")));
    }

    #[test]
    fn helpers_are_not_apps() {
        assert!(is_app("Notepad++", r"C:\Program Files\Notepad++\notepad++.exe"));
        assert!(is_app("Get Help", ""));
        assert!(!is_app("Uninstall Tool", r"C:\tool\unins000.exe"));
        assert!(!is_app("Tool Manual", r"C:\tool\manual.pdf"));
        assert!(!is_app("Tool Online", "https://example.com/tool"));
        assert!(is_tool(r"C:\WINDOWS\system32\services.msc") && !is_tool(r"C:\Program Files\Tool\tool.exe"));
    }

    #[test]
    fn pins_survive_saving() {
        let pins = vec![
            Pin { name: "File Explorer".into(), id: id("Microsoft.Windows.Explorer", ""), link: r"C:\a b\x.lnk".into() },
            Pin { name: "Tab\there".into(), id: id("", r"C:\x.exe"), link: String::new() },
        ];
        let back = read_pins(&save_pins(&pins));
        assert_eq!(back[0], pins[0]);
        assert_eq!(back[1].name, "Tab here");
        assert_eq!(read_pins("broken line\n"), vec![]);
    }

    #[test]
    fn damaged_pin_lists_are_ignored() {
        let list = [4u8, 0, 1, 2, 0, 0]; // one part of four bytes, then the end
        let mut blob = vec![0u8, 6, 0, 0, 0];
        blob.extend_from_slice(&list);
        assert_eq!(item_lists(&blob), vec![list.to_vec()]);
        blob.push(0xff);
        assert_eq!(item_lists(&blob).len(), 1);
        assert!(item_lists(&[0, 255, 0, 0, 0, 1, 2]).is_empty()); // too long
        assert!(!well_formed(&[9, 0, 1, 2]) && !well_formed(&[1, 0, 0, 0]) && !well_formed(&[]));
    }
}
