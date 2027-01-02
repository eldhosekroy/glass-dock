//! A liquid glass dock in place of the Windows taskbar.
//!
//! Every screen has six windows: a hidden one that listens for Windows' messages,
//! one that shows the dock and lets every click through, an invisible one that takes
//! clicks exactly where the dock is, one for menus and previews, the menu bar, and
//! the Start menu. On the main screen there are also the clock on the desktop and
//! the settings. All of them only note down what happened; the loop passes it on to
//! the docks and draws. When nothing moves, it sleeps.

#![windows_subsystem = "windows"]

use glass_dock::crash;
use glass_dock::dock::{Dock, Docks, Handles, Maker};
use glass_dock::gfx::Gfx;
use glass_dock::settings::Settings;
use glass_dock::taskbar::{self, HUB_CLASS};
use glass_dock::wallpaper::{themes_folder, Area};
use glass_dock::work::{Button, Event, From, Key, Post, Sender, WM_WAKE};
use std::cell::{Cell, OnceCell};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::mpsc::channel;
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
    static EVENTS: OnceCell<Sender> = const { OnceCell::new() };
    /// Messages whose numbers Windows chooses: about open windows, and that
    /// Explorer has started again.
    static SHELL: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
    /// How the window in front lay on the screen last time.
    static POSTURE: Cell<(isize, taskbar::Posture)> = const { Cell::new((0, (0, 0, false, false, false))) };
    /// Which of the windows the cursor is on.
    static INSIDE: Cell<isize> = const { Cell::new(0) };
    /// What a debug build is asked to go through; see `test`.
    static TEST: Cell<usize> = const { Cell::new(0) };
}

/// Another copy was started: the settings should open.
const WM_OPEN: u32 = WM_APP + 4;
/// Asks a debug build to fail in some way.
const WM_TEST: u32 = WM_APP + 9;
/// The guard is not started more often than this.
const GUARD_PAUSE: Duration = Duration::from_secs(10);

/// Why the dock has ended.
enum End {
    Quit,
    /// The graphics device is gone.
    Again,
    /// It never ran, as another copy already does.
    Other,
}

/// Notes down something that concerns the main screen or the whole PC.
fn push(event: Event) {
    push_to(0, event);
}

fn push_to(key: Key, event: Event) {
    let _ = EVENTS.try_with(|e| {
        if let Some(sender) = e.get() {
            let _ = sender.send((key, event));
        }
    });
}

/// The dock that a window belongs to.
fn key_of(window: HWND) -> Key {
    unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let number = |i: usize| args.get(i).and_then(|p| p.parse().ok());
    match args.get(1).map(String::as_str) {
        Some("--guard") => taskbar::guard(number(2).unwrap_or(0), number(3).unwrap_or(0)),
        Some("--quit") => unsafe {
            if let Ok(hub) = FindWindowW(HUB_CLASS, None) {
                let _ = PostMessageW(hub, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        },
        again => {
            // How often it has failed in a row.
            let tries = if again == Some("--again") { number(2).unwrap_or(1) } else { 0 };
            let start = Instant::now();
            crash::watch();
            let result = catch_unwind(AssertUnwindSafe(|| unsafe { run(tries) }));
            if let Ok(Ok(End::Other)) = result {
                return; // the taskbar belongs to the other copy
            }
            // Whatever happened, the dock goes and the taskbar comes back.
            clear_screen();
            taskbar::restore();
            match result {
                Ok(Ok(End::Again)) | Err(_) => crash::start_again(tries, start.elapsed().as_secs()),
                Ok(Ok(_)) => {}
                Ok(Err(error)) => unsafe {
                    crash::note(&format!("could not start: {error}"));
                    let text = HSTRING::from(format!("Glass Dock could not start.\n\n{error}"));
                    MessageBoxW(None, &text, w!("Glass Dock"), MB_ICONERROR);
                },
            }
        }
    }
}

/// Takes away the windows that are still there. Nothing looks after them any more.
fn clear_screen() {
    unsafe extern "system" fn each(window: HWND, _: LPARAM) -> BOOL {
        let _ = DestroyWindow(window);
        true.into()
    }
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(each), LPARAM(0));
    }
}

/// Only one copy runs at a time. Another can follow as soon as this is dropped.
struct Alone(HANDLE);

impl Drop for Alone {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

/// Runs the dock until it is closed.
unsafe fn run(tries: u32) -> Result<End> {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let one = CreateMutexW(None, false, if glass_dock::TRIAL { w!("GlassDockTrialRuns") } else { w!("GlassDockRuns") })?;
    let patience = if tries > 0 { 4000 } else { 0 };
    if !matches!(WaitForSingleObject(one, patience), WAIT_OBJECT_0 | WAIT_ABANDONED) {
        // It is already running, so this opens its window.
        if let Ok(hub) = FindWindowW(HUB_CLASS, None) {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = PostMessageW(hub, WM_OPEN, WPARAM(0), LPARAM(0));
        }
        return Ok(End::Other);
    }
    let _alone = Alone(one);
    CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;

    let (sender, events) = channel();
    EVENTS.with(|e| e.set(sender.clone()).ok());
    let handles = create_windows()?;
    let hub = handles.hub;
    let post = Post::new(sender.clone(), 0, hub);
    let gfx = if tries > 0 { Gfx::again(tries) } else { Gfx::new() }?;
    let dock = Dock::with(Rc::new(gfx), handles, Some(post), Settings::load());
    let mut docks = Docks::new(dock, sender, Box::new(OtherScreen));
    let (mut guard, mut guarded) = (taskbar::start_guard(tries), Instant::now());
    docks.start();
    let _hooks = watch_windows(hub);
    let mut tray_hooks = watch_taskbars();
    let mut desk_hook = watch_desktop();
    let mut front_hook = watch_moves(GetForegroundWindow());

    let folder = HSTRING::from(themes_folder().as_os_str());
    let wallpaper = FindFirstChangeNotificationW(&folder, false, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME).ok();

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
        while let Ok((key, mut event)) = events.try_recv() {
            if let Event::Front(window) = &mut event {
                // Windows reports this in several ways. A late report about an
                // older window must not count, so this looks for itself.
                let now = GetForegroundWindow();
                if !now.is_invalid() {
                    *window = now.0 as isize;
                }
            }
            match event {
                Event::Explorer => (tray_hooks, desk_hook) = (watch_taskbars(), watch_desktop()),
                Event::Screen => tray_hooks = watch_taskbars(),
                Event::Front(window) => front_hook = watch_moves(HWND(window as _)).or(front_hook),
                _ => {}
            }
            docks.handle(key, event);
            if docks.broken() {
                break; // the next one could make it worse
            }
        }
        if docks.broken() || (glass_dock::TRIAL && test()) {
            crash::note("the graphics had to start again");
            return Ok(End::Again);
        }
        if docks.quit() {
            return Ok(End::Quit);
        }
        if guard.is_none() && guarded.elapsed() > GUARD_PAUSE {
            (guard, guarded) = (taskbar::start_guard(tries), Instant::now());
        }

        if docks.moving() {
            let now = Instant::now();
            let refresh = refresh_time();
            // Whole refreshes: that is when images appear, no matter how the
            // processor was busy in between.
            let dt = last.map_or(refresh, |t| ((now - t).as_secs_f32() / refresh).round().clamp(1.0, 4.0) * refresh);
            last = Some(now);
            docks.frame(dt);
            continue;
        }
        last = None;

        let mut waiting: Vec<HANDLE> = Vec::new();
        waiting.extend(wallpaper);
        waiting.extend(guard);
        let patience = if guard.is_some() { INFINITE } else { GUARD_PAUSE.as_millis() as u32 };
        let woke = MsgWaitForMultipleObjectsEx(Some(&waiting), patience, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        let index = (woke.0 - WAIT_OBJECT_0.0) as usize;
        match waiting.get(index) {
            Some(handle) if Some(*handle) == wallpaper => {
                let _ = FindNextChangeNotification(*handle);
                push(Event::Wallpaper);
            }
            Some(handle) if Some(*handle) == guard => {
                // The guard was ended. A new one takes over soon.
                let _ = CloseHandle(*handle);
                guard = None;
            }
            _ => {}
        }
        let _ = (&tray_hooks, &desk_hook, &front_hook);
    }
}

/// Lets a debug build fail on purpose, to see that it gets up again. `true` = as if
/// the graphics were lost.
fn test() -> bool {
    match TEST.take() {
        1 => panic!("as asked for"),
        2 => unsafe { std::ptr::without_provenance_mut::<u32>(8).write_volatile(1) },
        3 => glass_dock::work::beside(|| panic!("beside, as asked for")),
        4 => return true,
        _ => {}
    }
    false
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

/// See-through, above all others, and never with the keyboard by themselves.
const QUIET: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOPMOST.0 | WS_EX_NOREDIRECTIONBITMAP.0);

unsafe fn create(name: PCWSTR, style: WINDOW_EX_STYLE, (x, y): (i32, i32)) -> Result<HWND> {
    CreateWindowExW(style, name, w!("Glass Dock"), WS_POPUP, x, y, 1, 1, None, None, GetModuleHandleW(None)?, None)
}

/// The windows that every screen has.
unsafe fn create_for_screen(hub: PCWSTR, at: (i32, i32)) -> Result<Handles> {
    Ok(Handles {
        hub: create(hub, WS_EX_TOOLWINDOW, at)?,
        show: create(w!("GlassDockShow"), QUIET | WS_EX_LAYERED | WS_EX_TRANSPARENT, at)?,
        touch: create(w!("GlassDockTouch"), QUIET, at)?,
        panel: create(w!("GlassDockPanel"), QUIET, at)?,
        bar: create(w!("GlassDockBar"), QUIET, at)?,
        start: create(w!("GlassDockStart"), QUIET, at)?,
        clock: HWND::default(),
        app: HWND::default(),
    })
}

/// Makes the windows for the screens beside the main one.
struct OtherScreen;

impl Maker for OtherScreen {
    /// They are made on that screen already, so that Windows scales them like it.
    fn make(&self, on: Area) -> Result<Handles> {
        unsafe {
            let all = create_for_screen(w!("GlassDockSide"), (on.x, on.y))?;
            for window in windows_of(&all) {
                SetWindowLongPtrW(window, GWLP_USERDATA, all.hub.0 as isize);
            }
            Ok(all)
        }
    }

    fn remove(&self, all: &Handles) {
        for window in windows_of(all) {
            let _ = unsafe { DestroyWindow(window) };
        }
    }
}

fn windows_of(all: &Handles) -> [HWND; 6] {
    [all.show, all.touch, all.panel, all.bar, all.start, all.hub]
}

unsafe fn create_windows() -> Result<Handles> {
    let instance: HINSTANCE = GetModuleHandleW(None)?.into();
    let arrow = LoadCursorW(None, IDC_ARROW)?;
    let class = |name: PCWSTR, proc: WNDPROC| {
        let class = WNDCLASSW { lpfnWndProc: proc, hInstance: instance, lpszClassName: name, hCursor: arrow, ..Default::default() };
        RegisterClassW(&class);
    };
    class(HUB_CLASS, Some(hub_proc));
    class(w!("GlassDockSide"), Some(side_proc));
    class(w!("GlassDockShow"), Some(plain_proc));
    class(w!("GlassDockTouch"), Some(touch_proc));
    class(w!("GlassDockPanel"), Some(panel_proc));
    class(w!("GlassDockBar"), Some(bar_proc));
    class(w!("GlassDockStart"), Some(start_proc));
    class(w!("GlassDockClock"), Some(clock_proc));
    // The settings also show up beside other apps, so they need an icon.
    let icon = LoadIconW(instance, PCWSTR(1 as _)).unwrap_or_default();
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(app_proc), hInstance: instance, lpszClassName: w!("GlassDockApp"), hCursor: arrow, hIcon: icon, ..Default::default() });
    SHELL.set((RegisterWindowMessageW(w!("SHELLHOOK")), RegisterWindowMessageW(w!("TaskbarCreated"))));
    Ok(Handles {
        clock: create(w!("GlassDockClock"), QUIET & !WS_EX_TOPMOST, (0, 0))?,
        app: CreateWindowExW(
            WS_EX_APPWINDOW | WS_EX_NOREDIRECTIONBITMAP, w!("GlassDockApp"), w!("Glass Dock"),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, 0, 0, 1, 1, None, None, instance, None,
        )?,
        ..create_for_screen(HUB_CLASS, (0, 0))?
    })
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

/// Notices when Explorer shows a taskbar again.
unsafe fn watch_taskbars() -> Vec<Hook> {
    let owner = |window: HWND| {
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(window, Some(&mut pid));
        (pid, thread)
    };
    let mut owners: Vec<(u32, u32)> = taskbar::all().into_iter().map(owner).filter(|o| o.1 != 0).collect();
    owners.sort();
    owners.dedup(); // most often one thread has them all
    let event = EVENT_OBJECT_SHOW;
    owners.into_iter().map(|(pid, thread)| Hook(SetWinEventHook(event, event, None, Some(on_window_event), pid, thread, WINEVENT_OUTOFCONTEXT))).collect()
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
            let now = (window.0 as isize, taskbar::posture(window));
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

/// The hidden window of another screen than the main one.
unsafe extern "system" fn side_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_WAKE => {}
        WM_TIMER => push_to(key_of(window), Event::Timer(w.0)),
        Dock::WM_SPACE if w.0 == FULL_SCREEN => push(Event::Cover),
        _ => return DefWindowProcW(window, message, w, l),
    }
    LRESULT(0)
}

const FULL_SCREEN: usize = 2; // ABN_FULLSCREENAPP

unsafe extern "system" fn hub_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    const BATTERY_CHANGED: usize = 0x8013; // PBT_POWERSETTINGCHANGE
    const WOKE_UP: usize = 0x12; // PBT_APMRESUMEAUTOMATIC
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
        WM_OPEN => push(Event::AppOpen(None)),
        WM_TEST if glass_dock::TRIAL => match w.0 {
            5 => {
                glass_dock::screens::pretend(l.0 as u32);
                push(Event::Screen);
            }
            6 => panic!("where nothing can catch it, as asked for"),
            what => TEST.set(what),
        },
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
        WM_KEYDOWN => push_to(key_of(window), Event::Key(From::Panel, w.0 as u16)),
        WM_CHAR => write(From::Panel, window, w),
        WM_ACTIVATE if w.0 as u32 & 0xffff == WA_INACTIVE => push_to(key_of(window), Event::PanelInactive),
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
    if message == WM_DPICHANGED {
        push(Event::Screen); // this screen is scaled in another way now
        return LRESULT(0);
    }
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
        WM_KEYDOWN => push_to(key_of(window), Event::Key(From::Start, w.0 as u16)),
        WM_CHAR => write(From::Start, window, w),
        // Sideways on a touchpad.
        WM_MOUSEHWHEEL => push_to(key_of(window), Event::Wheel(From::Start, -((w.0 >> 16) as i16 as f32) / WHEEL_DELTA as f32)),
        WM_ACTIVATE if w.0 as u32 & 0xffff == WA_INACTIVE => push_to(key_of(window), Event::StartInactive(l.0)),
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
        WM_CHAR => write(From::App, window, w),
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
fn write(from: From, window: HWND, w: WPARAM) {
    if let Some(letter) = char::from_u32(w.0 as u32) {
        push_to(key_of(window), Event::Char(from, letter));
    }
}

unsafe fn mouse(from: From, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let push = |event| push_to(key_of(window), event);
    match message {
        WM_MOUSEMOVE => {
            if INSIDE.replace(window.0 as isize) != window.0 as isize {
                let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut track);
            }
            let mut at = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
            let _ = ClientToScreen(window, &mut at);
            push(Event::Move(from, at.x, at.y));
        }
        WM_MOUSELEAVE => {
            if INSIDE.get() == window.0 as isize {
                INSIDE.set(0);
            }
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
