//! A liquid glass dock in place of the Windows taskbar.
//!
//! Eight windows: a hidden one that listens for Windows' messages, one that shows
//! the dock and lets every click through, an invisible one that takes clicks
//! exactly where the dock is, one for menus and previews, the menu bar, the
//! Start menu, the clock on the desktop, and the settings. All of them only note down what happened; the loop at the end
//! passes it on to the dock and draws. When nothing moves, it sleeps.

#![windows_subsystem = "windows"]

use glass_dock::dock::{Dock, Handles};
use glass_dock::settings::{Settings, Switch};
use glass_dock::taskbar::{self, HUB_CLASS};
use glass_dock::wallpaper::themes_folder;
use glass_dock::work::{Button, Event, From, Post, WM_WAKE};
use std::cell::{Cell, OnceCell};
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    static EVENTS: OnceCell<Sender<Event>> = const { OnceCell::new() };
    /// Messages whose numbers Windows chooses: about open windows, and that
    /// Explorer has started again.
    static SHELL: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
    /// How the window in front lay on the screen last time.
    static POSTURE: Cell<(isize, (bool, bool, bool))> = const { Cell::new((0, (false, false, false))) };
    /// The cursor is on the dock, the panel, the menu bar, the Start menu, the
    /// settings, the clock.
    static INSIDE: Cell<[bool; 6]> = const { Cell::new([false; 6]) };
}

/// Another copy was started: the settings should open.
const WM_OPEN: u32 = WM_APP + 4;

/// Why the dock has ended.
enum End {
    Quit,
    /// The graphics device is gone.
    Again,
    /// It never ran, as another copy already does.
    Other,
}

fn push(event: Event) {
    EVENTS.with(|e| {
        if let Some(sender) = e.get() {
            let _ = sender.send(event);
        }
    });
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--guard") => taskbar::guard(args.get(2).and_then(|p| p.parse().ok()).unwrap_or(0)),
        Some("--quit") => unsafe {
            if let Ok(hub) = FindWindowW(HUB_CLASS, None) {
                let _ = PostMessageW(hub, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        },
        again => {
            let again = again == Some("--again");
            let result = unsafe { run(again) };
            if let Ok(End::Other) = result {
                return; // the taskbar belongs to the other copy
            }
            // Whatever happened, the taskbar comes back.
            taskbar::restore();
            match result {
                Ok(End::Again) => start_again(),
                Ok(_) => {}
                Err(error) => unsafe {
                    let text = HSTRING::from(format!("Glass Dock could not start.\n\n{error}"));
                    MessageBoxW(None, &text, w!("Glass Dock"), MB_ICONERROR);
                },
            }
        }
    }
}

fn start_again() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--again").spawn();
    }
}

/// Runs the dock until it is closed.
unsafe fn run(again: bool) -> Result<End> {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let one = CreateMutexW(None, false, if glass_dock::TRIAL { w!("GlassDockTrialRuns") } else { w!("GlassDockRuns") })?;
    let patience = if again { 4000 } else { 0 };
    if !matches!(WaitForSingleObject(one, patience), WAIT_OBJECT_0 | WAIT_ABANDONED) {
        // It is already running, so this opens its window.
        if let Ok(hub) = FindWindowW(HUB_CLASS, None) {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = PostMessageW(hub, WM_OPEN, WPARAM(0), LPARAM(0));
        }
        return Ok(End::Other);
    }
    CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;

    let (sender, events) = channel();
    EVENTS.with(|e| e.set(sender.clone()).ok());
    let handles = create_windows()?;
    let (hub, show) = (handles.hub, handles.show);
    let post = Post::new(sender, hub);
    let mut dock = Dock::new(handles, Some(post), Settings::load())?;
    let mut guard = dock.settings.is(Switch::Replace).then(taskbar::start_guard).flatten();
    dock.start();
    dock.fetch_all();
    let _hooks = watch_windows(hub);
    let mut tray_hook = watch_taskbar();
    let mut desk_hook = watch_desktop();
    let mut front_hook = watch_moves(GetForegroundWindow());

    let folder = HSTRING::from(themes_folder().as_os_str());
    let wallpaper = FindFirstChangeNotificationW(&folder, false, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME).ok();
    let _ = show;

    let mut last: Option<Instant> = None;
    loop {
        let mut message = MSG::default();
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            if message.message == WM_QUIT {
                return Ok(End::Quit);
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        while let Ok(mut event) = events.try_recv() {
            if let Event::Front(window) = &mut event {
                // Windows reports this in several ways. A late report about an
                // older window must not count, so this looks for itself.
                let now = GetForegroundWindow();
                if !now.is_invalid() {
                    *window = now.0 as isize;
                }
            }
            match event {
                Event::Explorer => (tray_hook, desk_hook) = (watch_taskbar(), watch_desktop()),
                Event::Front(window) => front_hook = watch_moves(HWND(window as _)).or(front_hook),
                _ => {}
            }
            dock.handle(event);
        }
        if dock.broken {
            return Ok(End::Again);
        }
        if dock.quit {
            return Ok(End::Quit);
        }
        if dock.settings.is(Switch::Replace) && guard.is_none() {
            guard = taskbar::start_guard();
        }

        if dock.moving() {
            let now = Instant::now();
            let refresh = refresh_time();
            // Whole refreshes: that is when images appear, no matter how the
            // processor was busy in between.
            let dt = last.map_or(refresh, |t| ((now - t).as_secs_f32() / refresh).round().clamp(1.0, 4.0) * refresh);
            last = Some(now);
            dock.frame(dt);
            continue;
        }
        last = None;

        let mut waiting: Vec<HANDLE> = Vec::new();
        waiting.extend(wallpaper);
        waiting.extend(guard);
        let woke = MsgWaitForMultipleObjectsEx(Some(&waiting), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        let index = (woke.0 - WAIT_OBJECT_0.0) as usize;
        match waiting.get(index) {
            Some(handle) if Some(*handle) == wallpaper => {
                let _ = FindNextChangeNotification(*handle);
                push(Event::Wallpaper);
            }
            Some(handle) if Some(*handle) == guard => {
                // The guard was ended. A new one takes over.
                let _ = CloseHandle(*handle);
                guard = None;
                std::thread::sleep(Duration::from_millis(200));
            }
            _ => {}
        }
        let _ = (&tray_hook, &desk_hook, &front_hook);
    }
}

/// Seconds between two images on the screen.
fn refresh_time() -> f32 {
    let mut info = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let rate = unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut info) }.map(|_| info.rateRefresh);
    match rate {
        Ok(r) if r.uiNumerator > 0 && r.uiDenominator > 0 => (r.uiDenominator as f32 / r.uiNumerator as f32).clamp(1.0 / 500.0, 1.0 / 20.0),
        _ => 1.0 / 60.0,
    }
}

// ---------------------------------------------------------------------------
// Windows.

unsafe fn create_windows() -> Result<Handles> {
    let instance: HINSTANCE = GetModuleHandleW(None)?.into();
    let arrow = LoadCursorW(None, IDC_ARROW)?;
    let class = |name: PCWSTR, proc: WNDPROC| {
        let class = WNDCLASSW { lpfnWndProc: proc, hInstance: instance, lpszClassName: name, hCursor: arrow, ..Default::default() };
        RegisterClassW(&class);
    };
    class(HUB_CLASS, Some(hub_proc));
    class(w!("GlassDockShow"), Some(plain_proc));
    class(w!("GlassDockTouch"), Some(touch_proc));
    class(w!("GlassDockPanel"), Some(panel_proc));
    class(w!("GlassDockBar"), Some(bar_proc));
    class(w!("GlassDockStart"), Some(start_proc));
    class(w!("GlassDockClock"), Some(clock_proc));
    // The settings also show up beside other apps, so they need an icon.
    let icon = LoadIconW(instance, PCWSTR(1 as _)).unwrap_or_default();
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(app_proc), hInstance: instance, lpszClassName: w!("GlassDockApp"), hCursor: arrow, hIcon: icon, ..Default::default() });
    let create = |name: PCWSTR, title: PCWSTR, style: WINDOW_EX_STYLE| {
        CreateWindowExW(style, name, title, WS_POPUP, 0, 0, 1, 1, None, None, instance, None)
    };
    let quiet = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP;
    SHELL.set((RegisterWindowMessageW(w!("SHELLHOOK")), RegisterWindowMessageW(w!("TaskbarCreated"))));
    let handles = Handles {
        hub: create(HUB_CLASS, w!("Glass Dock"), WS_EX_TOOLWINDOW)?,
        show: create(w!("GlassDockShow"), w!("Glass Dock"), quiet | WS_EX_LAYERED | WS_EX_TRANSPARENT)?,
        touch: create(w!("GlassDockTouch"), w!("Glass Dock"), quiet)?,
        panel: create(w!("GlassDockPanel"), w!("Glass Dock"), quiet)?,
        bar: create(w!("GlassDockBar"), w!("Glass Dock"), quiet)?,
        start: create(w!("GlassDockStart"), w!("Glass Dock"), quiet)?,
        clock: create(w!("GlassDockClock"), w!("Glass Dock"), quiet & !WS_EX_TOPMOST)?,
        app: CreateWindowExW(
            WS_EX_APPWINDOW | WS_EX_NOREDIRECTIONBITMAP, w!("GlassDockApp"), w!("Glass Dock"),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, 0, 0, 1, 1, None, None, instance, None,
        )?,
    };
    Ok(handles)
}

/// Asks Windows to report opened, closed and changed windows.
unsafe fn watch_windows(hub: HWND) -> [HWINEVENTHOOK; 2] {
    let _ = RegisterShellHookWindow(hub);
    let hook = |event| SetWinEventHook(event, event, None, Some(on_window_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    // Windows also hides and shows windows itself, for example when the virtual
    // desktop changes. The shell does not report that.
    let hidden = SetWinEventHook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, None, Some(on_window_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    [hook(EVENT_SYSTEM_FOREGROUND), hidden]
}

/// Stops listening when it is dropped.
struct Hook(HWINEVENTHOOK);

impl Drop for Hook {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.0);
        }
    }
}

/// Notices when Explorer shows the taskbar again.
unsafe fn watch_taskbar() -> Option<Hook> {
    let window = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
    let mut pid = 0;
    let thread = GetWindowThreadProcessId(window, Some(&mut pid));
    Some(Hook(SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_window_event), pid, thread, WINEVENT_OUTOFCONTEXT)))
}

/// Notices when the desktop goes above all windows or back, as with Win + D. If it
/// was in front before, Windows reports it in no other way.
unsafe fn watch_desktop() -> Option<Hook> {
    let window = FindWindowW(w!("Progman"), None).ok()?;
    let mut pid = 0;
    let thread = GetWindowThreadProcessId(window, Some(&mut pid));
    let event = EVENT_OBJECT_REORDER;
    Some(Hook(SetWinEventHook(event, event, None, Some(on_window_event), pid, thread, WINEVENT_OUTOFCONTEXT)))
}

/// Notices when the window in front is maximised, snapped or made full screen.
/// Windows reports every step of every movement, so only this one is watched.
unsafe fn watch_moves(window: HWND) -> Option<Hook> {
    let mut pid = 0;
    let thread = GetWindowThreadProcessId(window, Some(&mut pid));
    if thread == 0 || pid == GetCurrentProcessId() {
        return None;
    }
    let event = EVENT_OBJECT_LOCATIONCHANGE;
    Some(Hook(SetWinEventHook(event, event, None, Some(on_window_event), pid, thread, WINEVENT_OUTOFCONTEXT)))
}

unsafe extern "system" fn on_window_event(_: HWINEVENTHOOK, event: u32, window: HWND, object: i32, child: i32, _: u32, _: u32) {
    if event == EVENT_OBJECT_REORDER {
        if window == GetDesktopWindow() {
            push(Event::Order);
        }
        return;
    }
    if object != OBJID_WINDOW.0 || child != 0 {
        return;
    }
    match event {
        EVENT_SYSTEM_FOREGROUND => push(Event::Front(window.0 as isize)),
        EVENT_OBJECT_SHOW if taskbar::is_taskbar(window) => push(Event::TaskbarShown),
        EVENT_OBJECT_CLOAKED | EVENT_OBJECT_UNCLOAKED => push(Event::Windows),
        EVENT_OBJECT_LOCATIONCHANGE if window == GetForegroundWindow() => {
            let now = (window.0 as isize, taskbar::posture(window, GetSystemMetrics(SM_CYSCREEN)));
            if POSTURE.replace(now) != now {
                push(Event::Cover);
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn plain_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(window, message, w, l)
}

unsafe extern "system" fn hub_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    const BATTERY_CHANGED: usize = 0x8013; // PBT_POWERSETTINGCHANGE
    const WOKE_UP: usize = 0x12; // PBT_APMRESUMEAUTOMATIC
    const FULL_SCREEN: usize = 2; // ABN_FULLSCREENAPP
    let (shell, explorer) = SHELL.get();
    match message {
        WM_WAKE => {}
        WM_TIMER => push(Event::Timer(w.0)),
        WM_CLOSE => push(Event::Quit),
        WM_DISPLAYCHANGE | WM_DPICHANGED => push(Event::Screen),
        WM_SETTINGCHANGE if w.0 == SPI_SETDESKWALLPAPER.0 as usize => push(Event::Wallpaper),
        WM_SETTINGCHANGE if l.0 != 0 && PCWSTR(l.0 as *const u16).as_wide() == w!("ImmersiveColorSet").as_wide() => push(Event::Theme),
        WM_POWERBROADCAST => {
            match w.0 {
                BATTERY_CHANGED => push(Event::Battery),
                WOKE_UP => push(Event::TimeChanged),
                _ => {}
            }
            return LRESULT(1);
        }
        WM_TIMECHANGE => push(Event::TimeChanged),
        // Signing out or shutting down: there may be no time for anything else.
        WM_ENDSESSION if w.0 != 0 => taskbar::restore(),
        Dock::WM_SPACE if w.0 == FULL_SCREEN => push(Event::Cover),
        Dock::WM_TRASH => push(Event::TrashChanged),
        WM_HOTKEY => push(Event::WinKey),
        WM_OPEN => push(Event::AppOpen),
        m if m == shell && shell != 0 => match w.0 as u32 {
            HSHELL_WINDOWACTIVATED | 0x8004 => push(Event::Front(l.0)),
            0x8006 => push(Event::Attention(l.0)),
            HSHELL_WINDOWCREATED | HSHELL_WINDOWDESTROYED | HSHELL_REDRAW | HSHELL_WINDOWREPLACED => push(Event::Windows),
            _ => {}
        },
        m if m == explorer && explorer != 0 => push(Event::Explorer),
        _ => return DefWindowProcW(window, message, w, l),
    }
    LRESULT(0)
}

unsafe extern "system" fn touch_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match mouse(From::Dock, window, message, w, l) {
        Some(result) => result,
        None => DefWindowProcW(window, message, w, l),
    }
}

unsafe extern "system" fn panel_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_KEYDOWN => push(Event::Key(From::Panel, w.0 as u16)),
        WM_CHAR => write(From::Panel, w),
        WM_ACTIVATE if w.0 as u32 & 0xffff == WA_INACTIVE => push(Event::PanelInactive),
        _ => {
            return match mouse(From::Panel, window, message, w, l) {
                Some(result) => result,
                None => DefWindowProcW(window, message, w, l),
            }
        }
    }
    LRESULT(0)
}

unsafe extern "system" fn bar_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match mouse(From::Bar, window, message, w, l) {
        Some(result) => result,
        None => DefWindowProcW(window, message, w, l),
    }
}

unsafe extern "system" fn clock_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match mouse(From::Clock, window, message, w, l) {
        Some(result) => result,
        None => DefWindowProcW(window, message, w, l),
    }
}

unsafe extern "system" fn start_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_KEYDOWN => push(Event::Key(From::Start, w.0 as u16)),
        WM_CHAR => write(From::Start, w),
        // Sideways on a touchpad.
        WM_MOUSEHWHEEL => push(Event::Wheel(From::Start, -((w.0 >> 16) as i16 as f32) / WHEEL_DELTA as f32)),
        WM_ACTIVATE if w.0 as u32 & 0xffff == WA_INACTIVE => push(Event::StartInactive(l.0)),
        _ => {
            return match mouse(From::Start, window, message, w, l) {
                Some(result) => result,
                None => DefWindowProcW(window, message, w, l),
            }
        }
    }
    LRESULT(0)
}

unsafe extern "system" fn app_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        // It draws its own frame, so all of it is contents.
        WM_NCCALCSIZE if w.0 != 0 => {}
        WM_NCHITTEST => return LRESULT(HTCLIENT as isize),
        WM_KEYDOWN => push(Event::Key(From::App, w.0 as u16)),
        WM_CHAR => write(From::App, w),
        WM_CLOSE => push(Event::AppClose),
        WM_ACTIVATE => {
            let on = w.0 as u32 & 0xffff != WA_INACTIVE;
            push(Event::AppActive(on));
            if on {
                push(Event::Front(window.0 as isize));
            }
            return DefWindowProcW(window, message, w, l);
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_ACTIVATE as isize),
        _ => {
            return match mouse(From::App, window, message, w, l) {
                Some(result) => result,
                None => DefWindowProcW(window, message, w, l),
            }
        }
    }
    LRESULT(0)
}

/// Passes on a letter. Rare ones come in two parts and are left out.
fn write(from: From, w: WPARAM) {
    if let Some(letter) = char::from_u32(w.0 as u32) {
        push(Event::Char(from, letter));
    }
}

unsafe fn mouse(from: From, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let which = from as usize;
    let inside = |now: bool| {
        let mut all = INSIDE.get();
        let was = std::mem::replace(&mut all[which], now);
        INSIDE.set(all);
        was
    };
    match message {
        WM_MOUSEMOVE => {
            if !inside(true) {
                let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut track);
            }
            let mut at = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
            let _ = ClientToScreen(window, &mut at);
            push(Event::Move(from, at.x, at.y));
        }
        WM_MOUSELEAVE => {
            inside(false);
            push(Event::Leave(from));
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            SetCapture(window);
            push(Event::Down(from, button(message)));
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            let _ = ReleaseCapture();
            push(Event::Up(from, button(message)));
        }
        WM_MOUSEWHEEL => push(Event::Wheel(from, (w.0 >> 16) as i16 as f32 / WHEEL_DELTA as f32)),
        WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
        _ => return None,
    }
    Some(LRESULT(0))
}

fn button(message: u32) -> Button {
    match message {
        WM_LBUTTONDOWN | WM_LBUTTONUP => Button::Left,
        WM_RBUTTONDOWN | WM_RBUTTONUP => Button::Right,
        _ => Button::Middle,
    }
}
