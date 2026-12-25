//! Reading the notifications that Windows keeps, and removing them. They are only
//! read while they are shown, and never stored or sent anywhere.

use crate::icons::{self, Icon};
use windows::core::{Result, HSTRING};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

#[derive(Clone, Default, PartialEq)]
pub struct Note {
    pub id: u32,
    /// Opens the app it came from.
    pub model: String,
    pub app: String,
    pub title: String,
    pub body: String,
    /// Seconds since it came.
    pub age: i64,
    pub icon: Option<Icon>,
}

/// The newest first. `None` if Windows does not allow reading them. Slow.
pub fn read() -> Option<Vec<Note>> {
    let read = || -> Result<Option<Vec<Note>>> {
        let listener = UserNotificationListener::Current()?;
        if listener.GetAccessStatus()? != UserNotificationListenerAccessStatus::Allowed
            && listener.RequestAccessAsync()?.get()? != UserNotificationListenerAccessStatus::Allowed
        {
            return Ok(None);
        }
        let mut notes: Vec<Note> = listener.GetNotificationsAsync(NotificationKinds::Toast)?.get()?.into_iter().filter_map(|n| one(&n).ok()).collect();
        notes.sort_by_key(|n| n.age);
        // One icon per app is enough.
        for i in 0..notes.len() {
            notes[i].icon = match notes[..i].iter().find(|n| n.model == notes[i].model) {
                Some(same) => same.icon.clone(),
                None => icons::load(&format!(r"shell:AppsFolder\{}", notes[i].model)).ok(),
            };
        }
        Ok(Some(notes))
    };
    read().ok().flatten()
}

fn one(n: &UserNotification) -> Result<Note> {
    let app = n.AppInfo();
    let name = app.as_ref().ok().and_then(|a| a.DisplayInfo().ok()?.DisplayName().ok()).unwrap_or_default().to_string();
    let model = app.as_ref().ok().and_then(|a| a.AppUserModelId().ok()).unwrap_or_default().to_string();
    let binding = n.Notification()?.Visual()?.GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
    let texts: Vec<String> = binding.GetTextElements()?.into_iter()
        .filter_map(|t| t.Text().ok())
        .map(|t: HSTRING| t.to_string().split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|t| !t.is_empty())
        .collect();
    let now = unsafe { GetSystemTimeAsFileTime() };
    let now = ((now.dwHighDateTime as i64) << 32) | now.dwLowDateTime as i64;
    let title = texts.first().cloned().unwrap_or_else(|| name.clone());
    Ok(Note {
        id: n.Id()?,
        model,
        app: name,
        title,
        body: texts.get(1..).unwrap_or_default().join("\n"),
        age: (now - n.CreationTime()?.UniversalTime) / 10_000_000,
        icon: None,
    })
}

/// Removes these notifications, also from Windows' own list.
pub fn remove(ids: &[u32]) {
    if let Ok(listener) = UserNotificationListener::Current() {
        for id in ids {
            let _ = listener.RemoveNotification(*id);
        }
    }
}
