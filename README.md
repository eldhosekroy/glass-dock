<img src="logo/Logo.png" width="112" alt="Glass Dock logo">

# Glass Dock

[![Total downloads](https://img.shields.io/github/downloads/eldhosekroy/glass-dock/total?label=downloads&color=6C4DFF)](https://github.com/eldhosekroy/glass-dock/releases/latest)

[**⬇ Download GlassDock.exe**](https://github.com/eldhosekroy/glass-dock/releases/latest/download/GlassDock.exe) (1 MB, for 64-bit Windows 10 and 11, no installer)

Makes Windows 10 and 11 look and work like a MacBook. A dock of liquid glass takes the place of the taskbar, a clear menu bar at the top shows Wi-Fi, battery and time, and the Start menu keeps the layout you know from Windows, but in glass. A clock of the same glass can lie on your wallpaper. Icons swell under the cursor and hop when an app starts, and windows pour into the dock when you minimise them. Control Centre, Wi-Fi list, search, calendar and notifications come in the same glass, and everything can be adjusted in the Glass Dock app.

![The Start menu, the menu bar, the clock and the dock](Preview.png)

*Drawn with made-up data.*

## Get it

[Download `GlassDock.exe`](https://github.com/eldhosekroy/glass-dock/releases/latest/download/GlassDock.exe) and put it in a folder where it can stay. It needs 64-bit Windows 11, or Windows 10 version 2004 or newer (22H2 is best); there is nothing to install. The link always gives you the newest version.

The file is not signed, so Windows may warn you when you open it for the first time. The [release page](https://github.com/eldhosekroy/glass-dock/releases/latest) shows its SHA-256 checksum, so you can check that your copy is the right one, or you can [build it yourself](#build-it).

## Watch the video

https://github.com/user-attachments/assets/d69ec89d-e89f-4bd7-a957-ca1540b773b2

"Which laptop is that?" "It's just Windows 11!" In 31 seconds, the old taskbar falls off the screen and Glass Dock takes its place: icons grow under the cursor, a window melts into the dock, and the menu bar, the Start menu, the clock and the settings app each get their moment. What you see of the app is drawn by the app itself, with made-up data.

Turn the sound on. The [full-quality video](https://github.com/eldhosekroy/glass-dock/raw/main/Promo_Video/Glass_Dock_Instagram_Reel.mp4) (41 MB download, 1080 x 1920, 60 frames a second) is in `Promo_Video/`.

## Use it

Double-click `GlassDock.exe`. The Windows taskbar slides away, and the menu bar and the dock appear, with the apps you had pinned to the taskbar. The first time, the settings open as well.

**The Glass Dock app** holds all settings. Open it like any other app, from the Start menu or by double-clicking `GlassDock.exe` again, or choose *Glass Dock Settings…* from the logo at the top left. Every change shows at once.

| | |
|---|---|
| **Appearance** | Five ready-made styles, light or dark mode, accent colour, glass in any colour and how clear or frosted it is, Mac-style icons, calm or quick animations or none |
| **Dock** | Size, magnification, space between icons, how round its corners are, distance from the edge, when it hides, the Start button, the marks below open apps, genie effect, hopping icons, names, window previews, what a click on the app in front does, Trash |
| **Apps in the Dock** | Add, remove and sort apps, or give one another icon. Type to search for one. |
| **Menu Bar** | The icon at the top left, whether the bar is always there, comes at the top edge or never, its size, from fully clear to frosted, and what is shown in it: menus, sound, battery, percentage, Wi-Fi, search, Control Centre, arrow, 12 or 24 hours, seconds, day and date |
| **Start Menu** | Windows key, in the middle or at the left, how many pinned apps are side by side, open with all apps, recent files |
| **Clock** | Switch the clock on the desktop on or off, its size, 12 or 24 hours, date, on glass or only text, thin to bold digits, its colour, lock its place |
| **General** | Start with Windows, replace the taskbar, show on every screen, list Glass Dock with your apps, reset, quit |

It also works without a mouse: the arrow keys change the page, Tab and Enter choose, Left and Right move a slider, and Ctrl + W closes the window.

**Make it yours.** Under **Appearance**, one click on *Original*, *Clear*, *Frosted*, *Compact* or *Colourful* changes the whole look, and you can go on from there. The last dot next to *Accent colour* and *Glass colour* is for a colour of your own. Under **Menu Bar**, the icon at the top left can be the dock, the Windows logo, one of twelve symbols, nothing, or with **+** any picture you have: PNG, JPG, ICO and other usual formats, or the icon of a program. The Start button and every app in the dock can have a picture of their own too. The dock keeps small copies in `%LOCALAPPDATA%\GlassDock\pictures`, so you can move or delete the originals, and they never leave your PC.

**The dock**

| | |
|---|---|
| **Click an app** | Opens it, brings it to the front, or minimises it. If it has several windows, each click shows the next one. |
| **Stay on an app** | Shows its windows. Click one to open it, or its cross to close it. |
| **Right-click an app** | Its windows, *New window*, *Keep in Dock*, *Close* |
| **Drag an app** | Moves it. Drag a pinned app up and out of the dock to remove it. |
| **First icon** | The Start menu |
| **Right-click an empty part** | Settings of the dock, choose its apps, quit |

**The menu bar** is fully clear, so your wallpaper reaches the top of the screen. Its text turns dark or light to suit what is behind it. From left to right:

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

**The Start menu** opens above the dock, with the first icon or with the **Windows key**:

| | |
|---|---|
| **Search field** | Just start typing. Enter opens the best match, and *Search files* looks through your files. |
| **Pinned** | At first the apps in your dock and the ones most people use. Right-click an app to pin or unpin it, move it to the front, or keep it in the dock. |
| **All** | Every app from A to Z. Escape or *Back* returns to the pinned ones. |
| **Recommended** | The files you opened last |
| **Your name** | Account settings, lock, sign out |
| **Power button** | Sleep, shut down, restart. It asks before the last two. |

Arrow keys, Tab and Enter work as well. Escape, the Windows key or a click beside it closes it. Shortcuts such as Windows + E still work, and Ctrl + Esc still opens Windows' own Start menu.

**The clock** lies on the wallpaper, behind all windows. Press **Windows + D** to see it at any time. Drag it wherever you like. Right-click it to lock its place, to hide it, or for its settings, where you can switch it on again. When the minute changes, only the digits that differ rise into place.

**The dock hides by itself** when a window fills the screen or is snapped to a side. Move the cursor to the lower edge to bring it back. The menu bar stays, and only makes room for full-screen videos and presentations. There, keep the cursor at the upper or lower edge for half a second. With *Hide the dock* in the settings you can also choose *Never* or *Always*. With *Show the menu bar*, the bar can hide as well until the cursor is at the top edge, or stay away for good; your windows then get its space.

**With several screens**, each one gets its own dock, menu bar and Start menu, in the size that suits its scaling. They hide on their own, so a film can fill one screen while you work on the other, and a change on one shows on all of them. The Windows key opens the Start menu on the screen with the cursor. Plug a screen in or out at any time; the docks follow within a second. To keep only the main screen, turn off *Show on every screen* under **General**.

**In the Wi-Fi list**, one click joins a network this PC already knows. For a new one the dock opens Windows' own list, so your passwords never pass through the dock. Windows only tells apps which networks are nearby while **Location** is switched on; without it, the dock shows the network in use and a button to Windows' list.

**To get the Windows taskbar back at any time, press Ctrl + Alt + D.** It also comes back by itself when you quit the dock.

**If the dock ever fails**, a tiny second process, which does nothing but wait for that, starts it again. If it keeps failing, the process gives up after five new starts and leaves you with the Windows taskbar. What happened is written to `crashes.txt` in `%LOCALAPPDATA%\GlassDock`: the time, the versions of the app and of Windows, and where in the program it was, nothing about you. It stays on your PC. If you report a crash in the [issues](https://github.com/eldhosekroy/glass-dock/issues), please add that file.

If you turn on **Start with Windows**, keep the `.exe` where it is. After moving it, turn the option off and on again.

## What it uses

Measured with an optimised build on a 14-thread laptop at 1920 x 1200, 60 Hz, plugged in:

| | |
|---|---|
| Processor, nothing happening | 0.0% of the PC, over 10 seconds on the desktop and 6 hidden under an app |
| Processor, each time the wallpaper changes | about 0.2 seconds of one thread, as the glass needs the new picture. With a slide show that changes every minute, that is 0.02% of the PC on average. |
| Processor, cursor moving over the dock without a pause | 0.5% of the PC |
| Processor, dragging a slider in the settings while the dock changes its size | 1.3% of the PC |
| Processor, opening and closing panels without a pause | 0.4 to 1.1% of the PC, and 2.4% for the Start menu |
| Memory in Task Manager | 1 to 19 MB at rest; up to 72 MB for a few seconds after starting (91 to 131 MB reserved). 28 MB with the settings open, 1 MB a few seconds after closing them. The first start of a new version, which also opens the settings, took 107 MB for a few seconds. |
| Each further screen | about 20 MB more reserved and still 0.0% of the PC while nothing happens, measured with a trial copy that pretended to have three screens |
| Smoothness | 60 frames a second: in version 0.3, 881 frames of the dock and its app list with none late. The first panel after a start can drop one. |
| From click to panel | it starts to appear after about 35 milliseconds; the Start menu about 75 after letting go of the Windows key |
| Time to appear | 0.3 seconds, or 2 to 6 seconds the first time a new copy runs |
| File size | 1.1 MB, nothing to install |

It draws only while something moves. In between it sleeps, and Windows wakes it when a window opens, the volume changes, and so on.

## Good to know

- Windows has no official way to replace the taskbar. The dock hides it and puts it back; it changes no Windows files and needs no admin rights. A big Windows update could still break something.
- The glass of the dock bends your wallpaper. Over an app, and for panels, it bends a photo of the screen taken as they open, so things that move behind them stand still in the glass.
- *File*, *Edit*, *View* and *Help* press the usual shortcuts, such as Ctrl + S, in the app in front. Windows apps don't share their own menus, so an app that uses other shortcuts ignores them or does something else.
- Every app draws the buttons of its own windows, so they stay at the right and look like Windows.
- Pop-up banners for new notifications are still drawn by Windows. Apps cannot change how they look.
- Behind the clear menu bar you see the desktop. If you drag a window up there by hand, it shows through as well; a frosted bar covers it better.
- *Light* and *Dark* switch the mode of Windows and its apps too.
- The dock reads notifications only while the panel is open, and never stores them.
- *Recommended* is Windows' own list of recent files, without programs, files in the network and files that are gone. Turn it off under **Start Menu**; if it is off in Windows, it is empty here too.
- The soft shadow around the clock also catches clicks.
- While the menu bar is set to hide, a line of two pixels at the top edge belongs to it. A click exactly there does not reach the window below.
- Without the menu bar, you reach the settings by right-clicking an empty part of the dock, and Windows' own panel for Wi-Fi and sound with Windows + A.
- The clock, the settings and the small arrow for the icons of background apps are on the main screen only. A window pours into the dock if it is on the same screen; otherwise it is just minimised.
- Several screens, starting again after a crash, and many of the settings, such as the styles and your own pictures, are newer than the version 0.7.0 that you can download now. They come with the next version; until then you can [build it yourself](#build-it).
- Several screens were tested by letting the app treat one screen as two to five, with different scaling, not yet on a PC with more than one screen.
- On Windows 10, the symbols are the ones of Windows 10, and the button for Windows' own panel opens the action center. To notice a tap on the Windows key, the dock looks at key presses there; it only tells that tap from everything else, and stores and sends nothing. While an app that runs as administrator is in front, Windows keeps the keys to itself, so the Windows key opens Windows' own Start menu.
- Windows 10 support is new. It was tested in a Windows 10 mode on a Windows 11 PC, not yet on a real Windows 10 PC.
- Badges and flashing icons, such as a count of unread messages, are not shown.
- It never goes online itself. Settings are kept in the registry under `HKEY_CURRENT_USER\Software\GlassDock`.

**Remove it:** open the app, and under **General** turn off **Start with Windows** and **List Glass Dock with your apps**. Then press **Quit** there and delete the file, and the folder `%LOCALAPPDATA%\GlassDock` if there is one.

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

Add `--ten` at the end to see it as on Windows 10. Other scenes are `app-look`, `clock`, `start`, `search`, `control` and more; `examples/preview.rs` lists them all. To try settings, add them as they are stored: `"rest@Style=4@BarIcon=1"`.

A build without `--release` is a trial copy: it has its own settings and leaves the taskbar alone, so it can run next to the real dock. Set the environment variable `GLASSDOCK_TEN` to `1`, and a trial copy behaves as on Windows 10.

A trial copy can also pretend to have several screens, or fail on purpose: send the message `WM_APP + 9` to its hidden window of the class `GlassDockTrialHub`. `test` and `hub_proc` in `src/main.rs` show what it understands.

`cargo run --example list` prints the apps the dock sees, which helps if one shows up twice or without its icon. `cargo run --example logo` draws the logo again.

## Change the look

| File | What it holds |
|---|---|
| `src/dock.hlsl` | The glass: how it bends light, its edge, tint and shadow |
| `src/motion.rs` | Springs, the wave under the cursor, and hopping |
| `src/dock.rs` | The dock itself: layout, clicks, dragging and drawing |
| `src/bar.rs`, `src/menus.rs` | The menu bar, and what is in its menus |
| `src/start.rs` | The Start menu: its layout, mouse and keys |
| `src/clock.rs` | The clock on the desktop: sizes, spacing and the change of digits |
| `src/user.rs` | Your name, your picture and the recent files |
| `src/prefs.rs` | The pages of the settings window: add a line here to add a setting |
| `src/app.rs` | The settings window itself: its frame, scrolling, mouse and keys |
| `src/dock/app.rs` | What happens when a setting changes |
| `src/settings.rs` | All settings, with their usual values and limits, and the ready-made styles |
| `src/dock/all.rs`, `src/screens.rs` | A dock for every screen: finding the screens, and keeping their docks in step |
| `src/dock/top.rs` | What happens when you use the menu bar, the search and the Start menu |
| `src/art.rs` | The Start button, the icons for the menu bar, the Trash and the symbols the app draws itself |
| `src/pictures.rs` | Pictures of your own: choosing, reading and keeping them |
| `src/pages.rs` | What is on the panels: menus, previews, Control Centre, Wi-Fi, calendar and notifications |
| `src/ui.rs` | Colours, switches and sliders of the panels and the settings |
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
| `src/crash.rs` | What happens if the dock fails: the note about it, and starting again |
| `src/version.rs`, `src/winkey.rs` | What differs on Windows 10: finding out which Windows it is, and the Windows key |
| `src/main.rs` | The windows, and what wakes the dock |
| `logo/` | The logo. `GlassDock.ico` is the app icon, which `build.rs` puts into the app, with its name and version. |
