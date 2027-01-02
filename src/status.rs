//! Clock, battery, network and volume. Windows reports every change, so nothing
//! is checked over and over.

use crate::work::{Event, Post};
use windows::core::{implement, Result, HSTRING, PCWSTR};
use windows::Networking::Connectivity::{NetworkInformation, NetworkStatusChangedEventHandler};
use windows::Win32::Foundation::{HANDLE, HWND, SYSTEMTIME};
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, ENUM_DATE_FORMATS_FLAGS, TIME_NOSECONDS};
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::SystemServices::{GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING};
use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_WINDOW_HANDLE;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Net {
    #[default]
    Offline,
    /// Signal strength, 0 to 4.
    Wifi(u8),
    Wired,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    pub level: f32,
    pub muted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

// ---------------------------------------------------------------------------

/// Day of the week, date and time, in the language of the user. `hours` is as for
/// `desk_clock`.
pub fn clock(hours: u32, seconds: bool) -> [String; 3] {
    let now = unsafe { GetLocalTime() };
    [date_text(&now, "ddd"), date_text(&now, "d MMM"), time_text(&now, hours, seconds)]
}

/// Time and date for the clock on the desktop. `hours` is 0 for what is set in
/// Windows, 1 for 12 and 2 for 24.
pub fn desk_clock(hours: u32) -> (String, String) {
    let now = unsafe { GetLocalTime() };
    (short_time(now.wHour, now.wMinute, hours == 2 || hours == 0 && has_24_hours()), date_text(&now, "dddd, d MMMM"))
}

/// Without "AM" and "PM", as on the lock screen of a Mac.
fn short_time(hour: u16, minute: u16, all: bool) -> String {
    if all { format!("{hour:02}:{minute:02}") } else { format!("{}:{minute:02}", (hour + 11) % 12 + 1) }
}

fn has_24_hours() -> bool {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_ITIME};
    let mut buf = [0u16; 4];
    unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_ITIME, Some(&mut buf)) > 0 && buf[0] == b'1' as u16 }
}

/// For the label above the clock.
pub fn full_date() -> String {
    date_text(&unsafe { GetLocalTime() }, "dddd d MMMM yyyy")
}

/// A day, for the calendar.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Day {
    pub year: i32,
    pub month: i32,
    pub day: i32,
}

pub fn today() -> Day {
    let now = unsafe { GetLocalTime() };
    Day { year: now.wYear as i32, month: now.wMonth as i32, day: now.wDay as i32 }
}

/// A day in the user's language, for example with "dddd" = Friday.
pub fn format_day(day: Day, format: &str) -> String {
    let time = SYSTEMTIME { wYear: day.year as u16, wMonth: day.month as u16, wDay: day.day as u16, ..Default::default() };
    date_text(&time, format)
}

/// The day weeks start with in the user's region, 0 = Monday.
pub fn first_weekday() -> usize {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IFIRSTDAYOFWEEK};
    let mut buf = [0u16; 8];
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_IFIRSTDAYOFWEEK, Some(&mut buf)) };
    if n < 2 { 0 } else { (buf[0].saturating_sub(48) as usize).min(6) }
}

fn time_text(now: &SYSTEMTIME, hours: u32, seconds: bool) -> String {
    let format = match (hours, seconds) {
        (0, _) => None, // the way the user has set it in Windows
        (1, false) => Some("h:mm tt"),
        (1, true) => Some("h:mm:ss tt"),
        (_, false) => Some("HH:mm"),
        (_, true) => Some("HH:mm:ss"),
    }.map(HSTRING::from);
    let flags = if seconds || format.is_some() { Default::default() } else { TIME_NOSECONDS };
    let mut buf = [0u16; 64];
    let n = unsafe { GetTimeFormatEx(PCWSTR::null(), flags, Some(now), format.as_ref().map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())), Some(&mut buf)) };
    String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)]).trim().to_string()
}

fn date_text(now: &SYSTEMTIME, format: &str) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe {
        GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), Some(now), &HSTRING::from(format), Some(&mut buf), PCWSTR::null())
    };
    String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)])
}

/// Milliseconds until the clock has to change.
pub fn until_next_minute() -> u32 {
    let now = unsafe { GetLocalTime() };
    60_000 - (now.wSecond as u32 * 1000 + now.wMilliseconds as u32).min(59_990)
}

/// The same for one that shows seconds.
pub fn until_next_second() -> u32 {
    1000 - (unsafe { GetLocalTime() }.wMilliseconds as u32).min(990)
}

// ---------------------------------------------------------------------------

/// `None` on a PC without a battery.
pub fn battery() -> Option<Battery> {
    let mut now = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut now).ok()? };
    const NO_BATTERY: u8 = 128;
    if now.BatteryFlag & NO_BATTERY != 0 || now.BatteryLifePercent > 100 {
        return None;
    }
    Some(Battery { percent: now.BatteryLifePercent, charging: now.ACLineStatus == 1 })
}

/// Sends WM_POWERBROADCAST to the window when the battery changes.
pub fn watch_battery(window: HWND) {
    for what in [GUID_BATTERY_PERCENTAGE_REMAINING, GUID_ACDC_POWER_SOURCE] {
        unsafe {
            let _ = RegisterPowerSettingNotification(HANDLE(window.0), &what, DEVICE_NOTIFY_WINDOW_HANDLE);
        }
    }
}

// ---------------------------------------------------------------------------

pub fn network() -> Net {
    let read = || -> Result<Net> {
        let profile = NetworkInformation::GetInternetConnectionProfile()?;
        if profile.IsWlanConnectionProfile()? {
            let bars = profile.GetSignalBars().and_then(|b| b.Value()).unwrap_or(4);
            return Ok(Net::Wifi(bars.min(4)));
        }
        Ok(Net::Wired)
    };
    // An error means that there is no connection.
    read().unwrap_or_default()
}

/// Posts `Event::Net` after each change. Works until the app ends.
pub fn watch_network(post: Post) {
    let handler = NetworkStatusChangedEventHandler::new(move |_| {
        post.send(Event::Net(network()));
        Ok(())
    });
    let _ = NetworkInformation::NetworkStatusChanged(&handler);
}

// ---------------------------------------------------------------------------

/// The volume of the speakers or headphones in use.
pub struct Sound {
    devices: IMMDeviceEnumerator,
    watcher: IMMNotificationClient,
    volume: Option<(IAudioEndpointVolume, IAudioEndpointVolumeCallback)>,
    post: Post,
}

impl Sound {
    pub fn new(post: Post) -> Result<Sound> {
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let watcher: IMMNotificationClient = DeviceWatcher { post: post.clone() }.into();
            devices.RegisterEndpointNotificationCallback(&watcher)?;
            let mut sound = Sound { devices, watcher, volume: None, post };
            sound.connect();
            Ok(sound)
        }
    }

    /// Follows the current device. Call again after `Event::SoundDevice`.
    pub fn connect(&mut self) {
        unsafe {
            if let Some((volume, watcher)) = self.volume.take() {
                let _ = volume.UnregisterControlChangeNotify(&watcher);
            }
            let find = || -> Result<_> {
                let device = self.devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
                let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
                let watcher: IAudioEndpointVolumeCallback = VolumeWatcher { post: self.post.clone() }.into();
                volume.RegisterControlChangeNotify(&watcher)?;
                Ok((volume, watcher))
            };
            self.volume = find().ok();
        }
    }

    pub fn read(&self) -> Option<Volume> {
        let (volume, _) = self.volume.as_ref()?;
        unsafe {
            Some(Volume { level: volume.GetMasterVolumeLevelScalar().ok()?, muted: volume.GetMute().ok()?.as_bool() })
        }
    }

    pub fn change(&self, by: f32) {
        let Some((volume, _)) = &self.volume else { return };
        unsafe {
            if let Ok(now) = volume.GetMasterVolumeLevelScalar() {
                let _ = volume.SetMasterVolumeLevelScalar((now + by).clamp(0.0, 1.0), std::ptr::null());
                if by > 0.0 {
                    let _ = volume.SetMute(false, std::ptr::null());
                }
            }
        }
    }

    pub fn set(&self, level: f32) {
        let Some((volume, _)) = &self.volume else { return };
        unsafe {
            let _ = volume.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null());
            let _ = volume.SetMute(level < 0.005, std::ptr::null());
        }
    }

    pub fn toggle_mute(&self) {
        let Some((volume, _)) = &self.volume else { return };
        unsafe {
            if let Ok(muted) = volume.GetMute() {
                let _ = volume.SetMute(!muted.as_bool(), std::ptr::null());
            }
        }
    }
}

impl Drop for Sound {
    /// Windows would go on to report changes to something that is no longer there.
    fn drop(&mut self) {
        unsafe {
            if let Some((volume, watcher)) = self.volume.take() {
                let _ = volume.UnregisterControlChangeNotify(&watcher);
            }
            let _ = self.devices.UnregisterEndpointNotificationCallback(&self.watcher);
        }
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeWatcher {
    post: Post,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeWatcher_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        if let Some(data) = unsafe { data.as_ref() } {
            self.post.send(Event::Volume(Some(Volume { level: data.fMasterVolume, muted: data.bMuted.as_bool() })));
        }
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceWatcher {
    post: Post,
}

impl IMMNotificationClient_Impl for DeviceWatcher_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eConsole {
            self.post.send(Event::SoundDevice);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_times_read_correctly() {
        for (h, m, all, half) in [(0, 5, "00:05", "12:05"), (9, 0, "09:00", "9:00"), (12, 30, "12:30", "12:30"), (23, 59, "23:59", "11:59")] {
            assert_eq!((short_time(h, m, true).as_str(), short_time(h, m, false).as_str()), (all, half));
        }
    }

    #[test]
    fn the_clock_is_never_late() {
        let wait = until_next_minute();
        assert!((1..=60_000).contains(&wait));
        assert!((1..=1000).contains(&until_next_second()));
        let [_, date, time] = clock(0, false);
        assert!(time.contains(|c: char| c.is_ascii_digit()) && !date.is_empty());
    }

    #[test]
    fn the_time_is_written_as_the_user_wants_it() {
        let at = SYSTEMTIME { wHour: 21, wMinute: 5, wSecond: 7, ..Default::default() };
        assert_eq!((time_text(&at, 2, false).as_str(), time_text(&at, 2, true).as_str()), ("21:05", "21:05:07"));
        assert!(time_text(&at, 1, false).starts_with("9:05") && time_text(&at, 1, true).starts_with("9:05:07"));
        assert!(time_text(&at, 0, true).contains("07") && !time_text(&at, 0, false).contains("07"));
    }
}
