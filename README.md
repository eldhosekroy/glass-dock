<img src="logo/Logo.png" width="112" alt="Glass Dock logo">

# Glass Dock

A dock for Windows 11 that takes the place of the taskbar. It looks like a piece of liquid glass lying on your wallpaper, and moves like the dock of a Mac: icons swell under the cursor, hop when an app starts, and windows pour into the dock when you minimise them. It brings its own Control Centre, Wi-Fi list, calendar and notifications in the same glass.

![The dock with the Control Centre and the notifications](Preview.png)

*Drawn with made-up data. In use, one panel is open at a time.*

## Use it

Double-click `GlassDock.exe`. The Windows taskbar slides away and the dock appears, with the apps you had pinned to the taskbar.

| | |
|---|---|
| **Click an app** | Opens it, brings it to the front, or minimises it. If it has several windows, each click shows the next one. |
| **Stay on an app** | Shows its windows. Click one to open it, or its cross to close it. |
| **Right-click an app** | Its windows, *New window*, *Keep in Dock*, *Close* |
| **Drag an app** | Moves it. Drag a pinned app up and out of the dock to remove it. |
| **First icon** | Start menu |
| **Small arrow at the right** | Brings the Windows taskbar back for a moment, for the icons of background apps |
| **Wi-Fi, volume, battery** | Control Centre: Wi-Fi, Bluetooth, dark mode, screenshot, lock, brightness, sound and the song that is playing. Turn the mouse wheel over the symbols to change the volume. |
| **Clock** | Calendar and notifications. Click one to open its app, or its cross to remove it. |
| **Right-click an empty part** | Settings: size, magnifying, hiding, Mac-style icons, genie effect, replace the taskbar, start with Windows, quit |

**It hides by itself** when a window fills the screen or is snapped to a side. Move the cursor to the lower edge to bring it back. Over a full-screen video or presentation, keep the cursor at the edge for half a second. Under *Hide* in the settings you can also choose *Never* or *Always*.

**In the Wi-Fi list**, one click joins a network this PC already knows. For a new one the dock opens Windows' own list, so your passwords never pass through the dock. Windows only tells apps which networks are nearby while **Location** is switched on; without it, the dock shows the network in use and a button to Windows' list.

**To get the Windows taskbar back at any time, press Ctrl + Alt + D.** It also comes back by itself when you quit the dock, or if the dock ever crashes: a tiny second process does nothing but wait for that.

If you turn on **Start with Windows**, keep the `.exe` where it is. After moving it, turn the option off and on again.

## What it uses

Measured with an optimised build on a 14-thread laptop at 1920 x 1200, 60 Hz, plugged in:

| | |
|---|---|
| Processor, nothing happening | 0.0% of the PC, over 14 seconds each on the desktop and hidden under an app |
| Processor, cursor moving over it without a pause | 0.3 to 0.6% of the PC |
| Processor, opening and closing panels without a pause | 0.3 to 0.8% of the PC |
| Memory in Task Manager | 7 to 10 MB; up to 58 MB for a while after starting or using panels (63 to 77 MB reserved) |
| Smoothness | 60 frames a second: 420 frames in a row with none late. The first panel after a start can drop two. |
| From click to panel | it starts to appear after about 35 milliseconds |
| Time to appear | 0.2 seconds, or 2 to 6 seconds the first time a new copy runs |
| File size | 0.7 MB, nothing to install |

It draws only while something moves. In between it sleeps, and Windows wakes it when a window opens, the volume changes, and so on.

## Good to know

- Windows has no official way to replace the taskbar. The dock hides it and puts it back; it changes no Windows files and needs no admin rights. A big Windows update could still break something.
- The glass of the dock bends your wallpaper. Over an app, and for panels, it bends a photo of the screen taken as they open, so things that move behind them stand still in the glass.
- Pop-up banners for new notifications are still drawn by Windows. Apps cannot change how they look.
- The dock reads notifications only while the panel is open, and never stores them.
- It lives on the main screen only.
- Badges and flashing icons, such as a count of unread messages, are not shown.
- It never goes online itself. Settings are kept in the registry under `HKEY_CURRENT_USER\Software\GlassDock`.

**Remove it:** right-click an empty part, turn off **Start with Windows**, choose **Quit Glass Dock**, then delete the file.

## Build it

Needs [Rust](https://rustup.rs). From this folder:

```powershell
cargo build --release
```

The app is then at `target\release\GlassDock.exe`. Run the tests with `cargo test`.

To see the dock on any picture without starting it:

```powershell
cargo run --release --example preview -- out.png "control&notes" C:\path\to\picture.jpg
```

Other scenes are `rest`, `wave`, `menu`, `settings`, `wifi` and `notes`.

A build without `--release` is a trial copy: it has its own settings and leaves the taskbar alone, so it can run next to the real dock.

`cargo run --example list` prints the apps the dock sees, which helps if one shows up twice or without its icon. `cargo run --example logo` draws the logo again.

## Change the look

| File | What it holds |
|---|---|
| `src/dock.hlsl` | The glass: how it bends light, its edge, tint and shadow |
| `src/motion.rs` | Springs, the wave under the cursor, and hopping |
| `src/dock.rs` | The dock itself: layout, clicks, dragging and drawing |
| `src/pages.rs` | What is on the panels: menus, previews, Control Centre, Wi-Fi, calendar and notifications |
| `src/ui.rs` | Colours, switches and sliders of the panels |
| `src/panel.rs` | The window that shows a panel, and how it opens and closes |
| `src/system.rs`, `src/notes.rs` | Wi-Fi, Bluetooth, brightness, dark mode, music; notifications |
| `src/scene.rs` | The photo of the screen behind the glass |
| `src/calendar.rs` | Days and weeks |
| `src/genie.rs` | Windows pouring into the dock |
| `src/gfx.rs` | Drawing with the graphics card |
| `src/wallpaper.rs` | Finding, reading and blurring the wallpaper |
| `src/apps.rs`, `src/icons.rs` | Finding open and pinned apps, and their icons |
| `src/status.rs` | Clock, battery, network and volume |
| `src/taskbar.rs` | Hiding the Windows taskbar and bringing it back |
| `src/main.rs` | The windows, and what wakes the dock |
| `logo/` | The logo. `GlassDock.ico` is the app icon, which `build.rs` puts into the app. |
