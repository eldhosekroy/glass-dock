<img src="logo/Logo.png" width="112" alt="Glass Dock logo">

# Glass Dock

Makes Windows 11 look and work like a MacBook. A dock of liquid glass takes the place of the taskbar, a menu bar at the top shows Wi-Fi, battery and time, and a Launchpad takes the place of the Start menu. Icons swell under the cursor and hop when an app starts, and windows pour into the dock when you minimise them. Control Centre, Wi-Fi list, search, calendar and notifications come in the same glass.

![The menu bar with a menu and the notifications, and the dock](Preview.png)

*Drawn with made-up data. In use, one panel is open at a time.*

## Use it

Double-click `GlassDock.exe`. The Windows taskbar slides away, and the menu bar and the dock appear, with the apps you had pinned to the taskbar.

**The dock**

| | |
|---|---|
| **Click an app** | Opens it, brings it to the front, or minimises it. If it has several windows, each click shows the next one. |
| **Stay on an app** | Shows its windows. Click one to open it, or its cross to close it. |
| **Right-click an app** | Its windows, *New window*, *Keep in Dock*, *Close* |
| **Drag an app** | Moves it. Drag a pinned app up and out of the dock to remove it. |
| **First icon** | Launchpad |
| **Right-click an empty part** | Settings: size, magnifying, hiding, Mac-style icons, genie effect, replace the taskbar, Windows key, Trash in the dock, start with Windows, quit |

**The menu bar**, from left to right

| | |
|---|---|
| **Logo** | About this PC, settings, Force Quit, sleep, restart, shut down, lock and log out |
| **Name of the app in front** | New window, keep in the dock, hide, quit |
| **File, Edit, View, Window, Help** | The usual commands. With one menu open, move along the bar or press the arrow keys to see the others. |
| **Small arrow** | Brings the Windows taskbar back for a moment, for the icons of background apps |
| **Volume** | Sound. Turn the mouse wheel over it to change the volume, or click it with the middle button to mute. |
| **Battery, Wi-Fi** | Charge and power settings; networks |
| **Magnifying glass** | Search for apps and files |
| **Two switches** | Control Centre: Wi-Fi, Bluetooth, dark mode, screenshot, lock, brightness, sound and the song that is playing |
| **Date and time** | Calendar and notifications. Click one to open its app, or its cross to remove it. |

**The Launchpad** opens with the first icon of the dock or with the **Windows key**. Start typing to find an app, and press Enter to open it. Turn the wheel, drag, or press Page Up and Page Down to see more pages. Right-click an app to keep it in the dock. Escape, or a click beside the apps, closes it. Shortcuts such as Windows + E still work, and Ctrl + Esc still opens Windows' own Start menu.

**It hides by itself** when a window fills the screen or is snapped to a side. Move the cursor to the lower edge to bring it back. The menu bar stays, and only makes room for full-screen videos and presentations. There, keep the cursor at the upper or lower edge for half a second. Under *Hide* in the settings you can also choose *Never* or *Always*.

**In the Wi-Fi list**, one click joins a network this PC already knows. For a new one the dock opens Windows' own list, so your passwords never pass through the dock. Windows only tells apps which networks are nearby while **Location** is switched on; without it, the dock shows the network in use and a button to Windows' list.

**To get the Windows taskbar back at any time, press Ctrl + Alt + D.** It also comes back by itself when you quit the dock, or if the dock ever crashes: a tiny second process does nothing but wait for that.

If you turn on **Start with Windows**, keep the `.exe` where it is. After moving it, turn the option off and on again.

## What it uses

Measured with an optimised build on a 14-thread laptop at 1920 x 1200, 60 Hz, plugged in:

| | |
|---|---|
| Processor, nothing happening | 0.0% of the PC, over 10 seconds on the desktop and 6 hidden under an app |
| Processor, cursor moving over the dock without a pause | 0.5% of the PC |
| Processor, opening and closing panels or the Launchpad without a pause | 0.4 to 1.1% of the PC |
| Memory in Task Manager | under 10 MB at rest; up to 58 MB for a while after starting or using panels and the Launchpad (112 to 127 MB reserved) |
| Smoothness | 60 frames a second: 881 frames of the dock and the Launchpad with none late. The first panel after a start can drop one. |
| From click to panel | it starts to appear after about 35 milliseconds |
| Time to appear | 0.3 seconds, or 2 to 6 seconds the first time a new copy runs |
| File size | 0.8 MB, nothing to install |

It draws only while something moves. In between it sleeps, and Windows wakes it when a window opens, the volume changes, and so on.

## Good to know

- Windows has no official way to replace the taskbar. The dock hides it and puts it back; it changes no Windows files and needs no admin rights. A big Windows update could still break something.
- The glass of the dock bends your wallpaper. Over an app, and for panels, it bends a photo of the screen taken as they open, so things that move behind them stand still in the glass.
- *File*, *Edit*, *View* and *Help* press the usual shortcuts, such as Ctrl + S, in the app in front. Windows apps don't share their own menus, so an app that uses other shortcuts ignores them or does something else.
- Every app draws the buttons of its own windows, so they stay at the right and look like Windows.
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
cargo run --release --example preview -- out.png "file&notes" C:\path\to\picture.jpg
```

Other scenes are `launch`, `search`, `control` and more; `examples/preview.rs` lists them all.

A build without `--release` is a trial copy: it has its own settings and leaves the taskbar alone, so it can run next to the real dock.

`cargo run --example list` prints the apps the dock sees, which helps if one shows up twice or without its icon. `cargo run --example logo` draws the logo again.

## Change the look

| File | What it holds |
|---|---|
| `src/dock.hlsl` | The glass: how it bends light, its edge, tint and shadow |
| `src/motion.rs` | Springs, the wave under the cursor, and hopping |
| `src/dock.rs` | The dock itself: layout, clicks, dragging and drawing |
| `src/bar.rs`, `src/menus.rs` | The menu bar, and what is in its menus |
| `src/launch.rs` | The Launchpad |
| `src/dock/top.rs` | What happens when you use the menu bar, the search and the Launchpad |
| `src/art.rs` | The first icon, the Trash and the symbols the app draws itself |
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
