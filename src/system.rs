//! What the Control Centre switches and shows: radios, Wi-Fi networks, screen
//! brightness, dark mode and what is playing. Everything here can take a moment,
//! so it runs beside the dock.

use crate::icons::Icon;
use crate::registry;
use std::ffi::c_void;
use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Media::Control::{GlobalSystemMediaTransportControlsSessionManager as Sessions, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::WindowsAndMessaging::{SendNotifyMessageW, HWND_BROADCAST, WM_SETTINGCHANGE};

// ---------------------------------------------------------------------------
// Radios. `None` = this PC does not have one.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Radios {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Wifi,
    Bluetooth,
}

fn each_radio(mut job: impl FnMut(&Radio, Kind) -> Result<()>) -> Result<()> {
    if Radio::RequestAccessAsync()?.get()? != RadioAccessStatus::Allowed {
        return Ok(());
    }
    for radio in Radio::GetRadiosAsync()?.get()? {
        match radio.Kind()? {
            RadioKind::WiFi => job(&radio, Kind::Wifi)?,
            RadioKind::Bluetooth => job(&radio, Kind::Bluetooth)?,
            _ => {}
        }
    }
    Ok(())
}

pub fn radios() -> Radios {
    let mut all = Radios::default();
    let _ = each_radio(|radio, kind| {
        let on = Some(radio.State()? == RadioState::On);
        match kind {
            Kind::Wifi => all.wifi = on,
            Kind::Bluetooth => all.bluetooth = on,
        }
        Ok(())
    });
    all
}

pub fn set_radio(which: Kind, on: bool) {
    let _ = each_radio(|radio, kind| {
        if kind == which {
            radio.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.get()?;
        }
        Ok(())
    });
}

// ---------------------------------------------------------------------------
// Wi-Fi networks.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Network {
    pub name: String,
    /// Signal strength, 0 to 4.
    pub bars: u8,
    pub secure: bool,
    /// The PC has its password already.
    pub known: bool,
    pub connected: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Networks {
    #[default]
    Unknown,
    /// Windows only lists networks while Location is on, because they give away
    /// where the PC is.
    LocationOff,
    List(Vec<Network>),
}

/// The name of the network in use.
pub fn network_name() -> String {
    NetworkInformation::GetInternetConnectionProfile().and_then(|p| p.ProfileName()).map(|n| n.to_string()).unwrap_or_default()
}

struct Wlan {
    handle: HANDLE,
    card: windows::core::GUID,
}

impl Wlan {
    fn open() -> Option<Wlan> {
        unsafe {
            let (mut version, mut handle) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut version, &mut handle) != 0 {
                return None;
            }
            let mut list = std::ptr::null_mut();
            let mut wlan = Wlan { handle, card: Default::default() };
            let found = WlanEnumInterfaces(handle, None, &mut list) == 0 && !list.is_null() && (*list).dwNumberOfItems > 0;
            if found {
                wlan.card = (*list).InterfaceInfo[0].InterfaceGuid;
            }
            if !list.is_null() {
                WlanFreeMemory(list as *const c_void);
            }
            found.then_some(wlan)
        }
    }
}

impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.handle, None);
        }
    }
}

/// Whether Location is switched off, for the PC, the user or desktop apps. Asking
/// for networks anyway would make Windows show a large notice.
fn location_off() -> bool {
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location";
    let values = [
        registry::read_shared_text(KEY, "Value"),
        registry::read_text(KEY, "Value"),
        registry::read_text(&format!(r"{KEY}\NonPackaged"), "Value"),
    ];
    values.iter().flatten().any(|v| v == "Deny")
}

/// Networks nearby, the one in use first, then the strongest. With `scan`, the
/// radio looks around first; that takes some seconds.
pub fn networks(scan: bool) -> Networks {
    if location_off() {
        return Networks::LocationOff;
    }
    let Some(wlan) = Wlan::open() else { return Networks::List(Vec::new()) };
    unsafe {
        if scan {
            WlanScan(wlan.handle, &wlan.card, None, None, None);
            std::thread::sleep(std::time::Duration::from_millis(3500));
        }
        let mut list = std::ptr::null_mut();
        let result = WlanGetAvailableNetworkList(wlan.handle, &wlan.card, 0, None, &mut list);
        if result == ERROR_ACCESS_DENIED.0 {
            return Networks::LocationOff;
        }
        if result != 0 || list.is_null() {
            return Networks::List(Vec::new());
        }
        let raw = std::slice::from_raw_parts((*list).Network.as_ptr(), (*list).dwNumberOfItems as usize);
        let found = raw.iter().map(|n| Network {
            name: String::from_utf8_lossy(&n.dot11Ssid.ucSSID[..(n.dot11Ssid.uSSIDLength as usize).min(32)]).into_owned(),
            bars: (n.wlanSignalQuality.min(100) as u8).div_ceil(25),
            secure: n.bSecurityEnabled.as_bool(),
            known: n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0,
            connected: n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
        }).collect();
        WlanFreeMemory(list as *const c_void);
        Networks::List(tidy(found))
    }
}

/// Windows lists a network once per kind of connection. Each is wanted once.
fn tidy(mut all: Vec<Network>) -> Vec<Network> {
    all.retain(|n| !n.name.is_empty());
    all.sort_by(|a, b| (b.connected, b.known, b.bars, &a.name).cmp(&(a.connected, a.known, a.bars, &b.name)));
    let mut seen = std::collections::HashSet::new();
    all.retain(|n| seen.insert(n.name.clone()));
    all
}

/// Joins a network whose password Windows already has.
pub fn join(name: &str) {
    let Some(wlan) = Wlan::open() else { return };
    let profile = HSTRING::from(name);
    let how = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: PCWSTR(profile.as_ptr()),
        dot11BssType: dot11_BSS_type_infrastructure,
        ..Default::default()
    };
    unsafe { WlanConnect(wlan.handle, &wlan.card, &how, None) };
}

// ---------------------------------------------------------------------------
// Brightness of a built-in screen, in percent.

fn panel() -> Option<HANDLE> {
    let access = GENERIC_READ.0 | GENERIC_WRITE.0;
    unsafe { CreateFileW(w!(r"\\.\LCD"), access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok() }
}

/// `None` if the main screen has no such control.
pub fn brightness() -> Option<u8> {
    const QUERY: u32 = 0x230498; // IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS
    let panel = panel()?;
    let (mut now, mut n) = ([0u8; 3], 0); // which one applies, on battery, plugged in
    unsafe {
        let ok = DeviceIoControl(panel, QUERY, None, 0, Some(now.as_mut_ptr() as _), 3, Some(&mut n), None).is_ok();
        let _ = CloseHandle(panel);
        ok.then_some(if now[0] == 1 { now[1] } else { now[2] }.min(100))
    }
}

pub fn set_brightness(percent: u8) {
    const SET: u32 = 0x23049C; // IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS
    let Some(panel) = panel() else { return };
    let (level, mut n) = ([3u8, percent.min(100), percent.min(100)], 0); // 3 = for battery and mains
    unsafe {
        let _ = DeviceIoControl(panel, SET, Some(level.as_ptr() as _), 3, None, 0, Some(&mut n), None);
        let _ = CloseHandle(panel);
    }
}

// ---------------------------------------------------------------------------
// Dark mode.

const THEME_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

pub fn dark_mode() -> bool {
    registry::read_number(THEME_KEY, "AppsUseLightTheme") == Some(0)
}

/// Switches Windows and apps, like Settings does.
pub fn set_dark_mode(on: bool) {
    for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
        registry::write_number(THEME_KEY, name, !on as u32);
    }
    let what = w!("ImmersiveColorSet");
    unsafe {
        let _ = SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as isize));
    }
}

// ---------------------------------------------------------------------------
// What is playing.

#[derive(Clone, Default, PartialEq)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub cover: Option<Icon>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaKey {
    Previous,
    PlayPause,
    Next,
}

/// `before` is what was playing last time: its cover is not read again.
pub fn media(before: Option<Media>) -> Option<Media> {
    let read = || -> Result<Media> {
        let session = Sessions::RequestAsync()?.get()?.GetCurrentSession()?;
        let about = session.TryGetMediaPropertiesAsync()?.get()?;
        let playing = session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing;
        let mut now = Media { title: about.Title()?.to_string(), artist: about.Artist()?.to_string(), playing, cover: None };
        now.cover = match before {
            Some(b) if b.title == now.title && b.artist == now.artist && b.cover.is_some() => b.cover,
            _ => about.Thumbnail().and_then(|picture| {
                let stream = picture.OpenReadAsync()?.get()?;
                let size = stream.Size()?.min(8 << 20) as u32;
                let reader = DataReader::CreateDataReader(&stream)?;
                reader.LoadAsync(size)?.get()?;
                let mut data = vec![0u8; size as usize];
                reader.ReadBytes(&mut data)?;
                decode(&data, 160)
            }).ok(),
        };
        Ok(now)
    };
    read().ok().filter(|m| !m.title.is_empty())
}

pub fn media_key(key: MediaKey) {
    let press = || -> Result<()> {
        let session = Sessions::RequestAsync()?.get()?.GetCurrentSession()?;
        match key {
            MediaKey::Previous => session.TrySkipPreviousAsync()?.get()?,
            MediaKey::PlayPause => session.TryTogglePlayPauseAsync()?.get()?,
            MediaKey::Next => session.TrySkipNextAsync()?.get()?,
        };
        Ok(())
    };
    let _ = press();
}

/// The middle of a picture file as a square.
pub fn decode(data: &[u8], side: u32) -> Result<Icon> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_ALL)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(data)?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let scale = side as f32 / w.min(h).max(1) as f32;
        let (w, h) = (((w as f32 * scale).round() as u32).max(side), ((h as f32 * scale).round() as u32).max(side));
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&frame, w, h, WICBitmapInterpolationModeFant)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let part = WICRect { X: ((w - side) / 2) as i32, Y: ((h - side) / 2) as i32, Width: side as i32, Height: side as i32 };
        let mut px = vec![0u8; (side * side * 4) as usize];
        converter.cast::<IWICBitmapSource>()?.CopyPixels(&part, side * 4, &mut px)?;
        Ok(Icon { size: side, px })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_network_is_listed_once() {
        let net = |name: &str, bars, known, connected| Network { name: name.into(), bars, known, connected, secure: true };
        let all = tidy(vec![net("Cafe", 4, false, false), net("Home", 2, true, true), net("Home", 2, false, false), net("", 4, false, false), net("Work", 1, true, false)]);
        let names: Vec<&str> = all.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["Home", "Work", "Cafe"]);
        assert!(all[0].connected && all[0].known);
    }
}

// ---------------------------------------------------------------------------
// Sleep, restart and shut down.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Power {
    Restart,
    ShutDown,
    LogOut,
}

/// Does what the Start menu does. Apps with unsaved work can still ask.
pub fn power(what: Power) {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let args: &[&str] = match what {
        Power::Restart => &["/r", "/t", "0"],
        Power::ShutDown => &["/s", "/hybrid", "/t", "0"],
        Power::LogOut => &["/l"],
    };
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let _ = std::process::Command::new(format!(r"{windows}\System32\shutdown.exe")).args(args).creation_flags(NO_WINDOW).spawn();
}

/// `window` is any window of the calling thread.
pub fn sleep(window: HWND) {
    use windows::Win32::System::Power::*;
    use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, SC_MONITORPOWER, WM_SYSCOMMAND};
    let mut can = SYSTEM_POWER_CAPABILITIES::default();
    unsafe {
        if GetPwrCapabilities(&mut can).as_bool() && can.AoAc.as_bool() {
            // Modern laptops sleep as soon as the screen is off.
            DefWindowProcW(window, WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2));
        } else {
            let _ = SetSuspendState(false, false, false);
        }
    }
}

// ---------------------------------------------------------------------------
// The Trash, which Windows calls Recycle Bin.

pub fn trash_full() -> bool {
    use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.is_ok() && info.i64NumItems > 0
}

/// Windows asks before it deletes anything.
pub fn empty_trash() {
    unsafe {
        let _ = windows::Win32::UI::Shell::SHEmptyRecycleBinW(None, PCWSTR::null(), 0);
    }
}

/// From now on `window` gets `message` when something is put into the Trash or
/// taken out.
pub fn watch_trash(window: HWND, message: u32) {
    use windows::Win32::UI::Shell::*;
    unsafe {
        let Ok(place) = SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT.0 as u32, None) else { return };
        let entry = SHChangeNotifyEntry { pidl: place, fRecursive: true.into() };
        let events = SHCNE_CREATE.0 | SHCNE_DELETE.0 | SHCNE_MKDIR.0 | SHCNE_RMDIR.0 | SHCNE_UPDATEDIR.0 | SHCNE_UPDATEITEM.0 | SHCNE_RENAMEITEM.0;
        SHChangeNotifyRegister(window, SHCNRF_ShellLevel | SHCNRF_InterruptLevel, events as i32, message, 1, &entry);
        windows::Win32::System::Com::CoTaskMemFree(Some(place as _));
    }
}
