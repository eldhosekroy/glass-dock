//! Draws the dock and its panels into a picture without starting them:
//!
//!     cargo run --release --example preview -- out.png scene[,scene...] [wallpaper.jpg]
//!
//! Scenes: rest, wave, menu, settings, control, wifi, notes. "control&notes" shows
//! two panels at once, and with a "+" at the end a scene is drawn in light mode.
//! Everything on the panels is made up.

use glass_dock::apps::{AppId, Window};
use glass_dock::dock::{Dock, Handles, Metrics};
use glass_dock::gfx::Picture;
use glass_dock::icons::{self, Icon};
use glass_dock::notes::Note;
use glass_dock::panel::PanelKind;
use glass_dock::settings::Settings;
use glass_dock::system::{Media, Network, Networks, Radios};
use glass_dock::ui::Action;
use glass_dock::wallpaper::{self, Area, Loaded, Wanted};
use windows::core::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

#[path = "common/png.rs"]
mod png;

const MONITOR: Area = Area { x: 0, y: 0, w: 1920, h: 1200 };

fn main() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.first().cloned().unwrap_or_else(|| "preview.png".into());
    let scenes = args.get(1).cloned().unwrap_or_else(|| "control&notes".into());
    let mut all = Vec::new();
    for scene in scenes.split(',') {
        all.extend(picture(scene, args.get(2).map(String::as_str))?);
    }
    let h = all.len() / MONITOR.w as usize / 4;
    std::fs::write(&out, png::encode(&all, MONITOR.w as u32, h as u32)?).expect("could not write the picture");
    Ok(())
}

/// Puts a picture (multiplied by its alpha) on another one.
fn lay(on: &mut [u8], px: &[u8], w: i32, at: (i32, i32)) {
    for (i, p) in px.chunks_exact(4).enumerate() {
        let (x, y) = (at.0 + i as i32 % w, at.1 + i as i32 / w);
        if x >= 0 && y >= 0 && x < MONITOR.w && y < MONITOR.h {
            let q = &mut on[(y * MONITOR.w + x) as usize * 4..][..4];
            (0..4).for_each(|c| q[c] = (p[c] as u32 + q[c] as u32 * (255 - p[3] as u32) / 255).min(255) as u8);
        }
    }
}

fn picture(scene: &str, wall: Option<&str>) -> Result<Vec<u8>> {
    let (scene, light) = (scene.trim_end_matches('+'), scene.ends_with('+'));
    let settings = Settings { hide: 1, tiles: true, ..Settings::load() };
    let none = HWND::default;
    let mut dock = Dock::new(Handles { hub: none(), show: none(), touch: none(), panel: none() }, None, settings.clone())?;
    let metrics = Metrics::new(1.25, MONITOR, 1200, &settings);
    dock.dark = !light;
    dock.fit(metrics);
    dock.pretend();
    let load = |want: &Wanted| match wall {
        Some(path) => wallpaper::from_file(path, want),
        None => match wallpaper::load(want, 0, false) {
            Loaded::New(strip) => Ok(strip),
            _ => Err(windows::core::Error::empty()),
        },
    };
    let want = dock.wanted();
    dock.set_backdrop(load(&want)?);
    let screen = load(&Wanted { strip: MONITOR, blur: 13.0 * 1.25, ..want })?;
    let mut image = screen.clean.clone();

    // Some apps that are open but not pinned.
    let windir = std::env::var("SystemRoot").unwrap_or_default();
    let icon = |exe: &str| icons::load(&format!("{windir}{exe}")).ok().map(|i| icons::tile(&i));
    let windows: Vec<Window> = [r"\regedit.exe", r"\System32\notepad.exe", r"\explorer.exe"].iter().enumerate()
        .map(|(i, exe)| Window { handle: i as isize + 1, id: AppId { model: String::new(), exe: format!("{windir}{exe}") } })
        .collect();
    dock.apply(windows);
    for (number, _, places) in dock.list() {
        let icon = places.iter().find_map(|p| icons::load(p).ok()).map(|i| icons::tile(&i));
        dock.set_icon(number, icon, None);
    }
    let run = |dock: &mut Dock, seconds: f32| (0..(seconds * 60.0) as usize).for_each(|_| dock.step(1.0 / 60.0));
    run(&mut dock, 1.5);
    let numbers: Vec<u32> = dock.list().iter().map(|i| i.0).collect();

    let upload = |dock: &Dock, i: Option<Icon>| -> Option<Picture> { i.and_then(|i| dock.gfx().picture(i.size, i.size, &i.px, true).ok()) };
    let network = |name: &str, bars, known, connected| Network { name: name.into(), bars, secure: name != "Cafe Guest", known, connected };
    dock.controls.radios = Radios { wifi: Some(true), bluetooth: Some(true) };
    dock.controls.network = "Home".into();
    dock.controls.brightness = Some(72);
    dock.controls.networks = if light { Networks::LocationOff } else {
        Networks::List(vec![network("Home", 4, true, true), network("Office", 3, true, false), network("Neighbours", 2, false, false), network("Cafe Guest", 1, false, false)])
    };
    dock.controls.media = Some(Media { title: "Evening Waves".into(), artist: "The Example Band".into(), playing: true, cover: None });
    let notes = [
        ("Calculator", "Sum is ready", "The result of your long calculation is here.", 40, r"\System32\calc.exe"),
        ("Notepad", "Shopping list", "Bread, milk, apples and something nice for the evening. And do not forget the flowers, the shop closes at six today.", 1500, r"\System32\notepad.exe"),
        ("Pictures", "Picture saved", "Sunset.png", 9000, r"\System32\charmap.exe"),
    ];
    let icons: Vec<Option<Icon>> = notes.iter().map(|n| icon(n.4)).collect();
    dock.inbox.icons = icons.into_iter().map(|i| upload(&dock, i)).collect();
    dock.inbox.notes = Some(notes.into_iter().enumerate().map(|(i, (app, title, body, age, _))| Note {
        id: i as u32, app: app.into(), title: title.into(), body: body.into(), age, ..Default::default()
    }).collect());

    let mut panels = Vec::new();
    for part in scene.split('&') {
        let (kind, owner, hot) = match part {
            "wave" => {
                dock.point(dock.middle_of(numbers[2]));
                run(&mut dock, 0.6);
                continue;
            }
            "menu" => (PanelKind::Menu, numbers[0], Some(Action::Open(numbers[0]))),
            "settings" => (PanelKind::Menu, 0, Some(Action::Genie)),
            "control" => (PanelKind::Control, 0, None),
            "wifi" => (PanelKind::Wifi, 0, Some(Action::Join(1))),
            "notes" => (PanelKind::Column, 0, Some(Action::OpenNote(1))),
            _ => continue,
        };
        panels.push(dock.pretend_panel(kind, owner, screen.clone(), hot)?);
    }
    let on = metrics.surface();
    let (target, read) = dock.gfx().hidden(on.w as u32, on.h as u32)?;
    dock.draw(&target, false);
    lay(&mut image, &read(dock.gfx())?, on.w, (on.x, on.y));
    for panel in panels {
        let on = panel.area();
        let (target, read) = dock.gfx().hidden(on.w as u32, on.h as u32)?;
        panel.draw(&mut dock.gfx().frame(&target, 1.25), (0.0, 0.0));
        lay(&mut image, &read(dock.gfx())?, on.w, (on.x, on.y));
    }
    Ok(image)
}
