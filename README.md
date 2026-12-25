<img src="logo/Logo.png" width="112" alt="Glass Dock logo">

# Glass Dock

A dock for Windows 11 that takes the place of the taskbar. It looks like a piece of liquid glass lying on your wallpaper, and moves like the dock of a Mac: icons swell under the cursor, hop when an app starts, and windows pour into the dock when you minimise them.

![The dock at rest, with the cursor on it, and while an app opens](Preview.png)

## Use it

Double-click `GlassDock.exe`. The Windows taskbar slides away and the dock appears, with the apps you had pinned to the taskbar.

| | |
|---|---|
| **Click an app** | Opens it, brings it to the front, or minimises it. If it has several windows, each click shows the next one. |
| **Stay on an app** | Shows its windows. Click one to open it, or its cross to close it. |
| **Right-click an app** | Its windows, *New window*, *Keep in dock*, *Close window* |
| **Drag an app** | Moves it. Drag a pinned app up and out of the dock to remove it. |
| **First icon** | Start menu |
| **Small arrow at the right** | Brings the Windows taskbar back for a moment, for the icons of background apps |
| **Wi-Fi, volume, battery** | Quick settings. Turn the mouse wheel over them to change the volume. |
| **Clock** | Calendar and notifications |
| **Right-click an empty part** | Settings: size, magnifying, hide automatically, genie effect, replace the taskbar, start with Windows, quit |

**To get the Windows taskbar back at any time, press Ctrl + Alt + D.** It also comes back by itself when you quit the dock, or if the dock ever crashes: a tiny second process does nothing but wait for that.

If you turn on **Start with Windows**, keep the `.exe` where it is. After moving it, turn the option off and on again.

## What it uses

Measured with the release build on a 14-thread laptop at 1920 x 1200, 60 Hz, on battery with energy saver on:

| | |
|---|---|
| Processor, nothing happening | 0.003% of the PC over a quiet 40 seconds; up to 0.2% in shorter samples, probably when the wallpaper slideshow moved on |
| Processor, cursor moving over it without a pause | about 1% of the PC |
| Processor, each time the wallpaper changes | about 0.1 seconds |
| Memory in Task Manager | 0.3 to 13 MB (58 to 68 MB reserved) |
| Smoothness | 60 frames a second: 1,229 frames in a row with none late. The very first start of a new copy is rougher. |
| Time to appear | about half a second, or 2.5 to 3.5 seconds the first time a new copy runs |
| File size | 0.6 MB, nothing to install |

It draws only while something moves. In between it sleeps, and Windows wakes it when a window opens, the volume changes, and so on.

## Good to know

- Windows has no official way to replace the taskbar. The dock hides it and puts it back; it changes no Windows files and needs no admin rights. A big Windows update could still break something.
- The glass bends your wallpaper, not windows that are dragged under it. Animated wallpapers from other apps are not followed.
- It lives on the main screen only.
- It steps aside for full-screen games and videos.
- Badges and flashing icons, such as a count of unread messages, are not shown.
- It never goes online. Settings are kept in the registry under `HKEY_CURRENT_USER\Software\GlassDock`.

**Remove it:** right-click an empty part, turn off **Start with Windows**, choose **Quit Glass Dock**, then delete the file.

## Build it

Needs [Rust](https://rustup.rs). From this folder:

```powershell
cargo build --release
```

The app is then at `target\release\GlassDock.exe`. Run the tests with `cargo test`.

To see the dock on any picture without starting it:

```powershell
cargo run --release --example preview -- out.png C:\path\to\picture.jpg
```

`cargo run --example list` prints the apps the dock sees, which helps if one shows up twice or without its icon. `cargo run --example logo` draws the logo again.

## Change the look

| File | What it holds |
|---|---|
| `src/dock.hlsl` | The glass: how it bends light, its edge, tint and shadow |
| `src/motion.rs` | Springs, the wave under the cursor, and hopping |
| `src/dock.rs` | The dock itself: layout, clicks, dragging and drawing |
| `src/panel.rs` | Menus and window previews |
| `src/genie.rs` | Windows pouring into the dock |
| `src/gfx.rs` | Drawing with the graphics card |
| `src/wallpaper.rs` | Finding, reading and blurring the wallpaper |
| `src/apps.rs`, `src/icons.rs` | Finding open and pinned apps, and their icons |
| `src/status.rs` | Clock, battery, network and volume |
| `src/taskbar.rs` | Hiding the Windows taskbar and bringing it back |
| `src/main.rs` | The windows, and what wakes the dock |
| `logo/` | The logo. `GlassDock.ico` is the app icon, which `build.rs` puts into the app. |
