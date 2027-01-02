//! Draws the dock and its panels into a picture without starting them:
//!
//!     cargo run --release --example preview -- out.png scene[,scene...] [wallpaper.jpg]
//!
//! Scenes: rest, wave, menu, dock, control, wifi, sound, notes, search, ask,
//! start, all, find, clock, turn (its digits change), and logo, app, file, edit, view, window for the menu bar. The
//! settings window is app-look, app-dock, app-apps, app-bar, app-start, app-clock
//! and app-general; "app-bar:200" is scrolled down.
//! "file&notes" shows two panels at once, and with a "+" at the end a scene is
//! drawn in light mode. Everything on the panels is made up. With --ten as the last
//! word, it all looks as on Windows 10.
//! "rest@Corners=50@BarIcon=1" is drawn with these settings, called as they are
//! stored, "@Style=2" looks like a ready-made style, and "@Own=file" puts a picture
//! at the left end of the menu bar and on the Start button.

use glass_dock::apps::{self, AppId, Window};
use glass_dock::bar::Part;
use glass_dock::dock::{Dock, Handles, Metrics};
use glass_dock::gfx::Picture;
use glass_dock::icons::{self, Icon};
use glass_dock::notes::Note;
use glass_dock::panel::PanelKind;
use glass_dock::pictures::{self, Place};
use glass_dock::prefs::Section;
use glass_dock::settings::{Number, Settings};
use glass_dock::start;
use glass_dock::system::{Media, Network, Networks, Power, Radios};
use glass_dock::ui::{Action, Look};
use glass_dock::user::Recent;
use glass_dock::wallpaper::{self, Area, Loaded, Wanted};
use windows::core::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

#[path = "common/png.rs"]
mod png;

const MONITOR: Area = Area { x: 0, y: 0, w: 1920, h: 1200 };

fn main() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.last().is_some_and(|a| a == "--ten") {
        args.pop();
        glass_dock::version::pretend_ten();
    }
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

/// Rounds the corners of a window, which Windows does on the screen.
fn round(px: &mut [u8], on: Area, radius: f32) {
    let beyond = |at: i32, size: i32| (radius - (at as f32 + 0.5).min(size as f32 - at as f32 - 0.5)).max(0.0);
    for (i, p) in px.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as i32 % on.w, i as i32 / on.w);
        let seen = (radius + 0.5 - beyond(x, on.w).hypot(beyond(y, on.h))).clamp(0.0, 1.0);
        p.iter_mut().for_each(|c| *c = (*c as f32 * seen) as u8);
    }
}

fn picture(scene: &str, wall: Option<&str>) -> Result<Vec<u8>> {
    let (scene, wishes) = scene.split_once('@').unwrap_or((scene, ""));
    let (scene, light) = (scene.trim_end_matches('+'), scene.ends_with('+'));
    let mut settings = Settings::load();
    settings.reset();
    settings.set(Number::Icon, 30);
    let mut picture = None;
    for (name, value) in wishes.split('@').filter_map(|w| w.split_once('=')) {
        let number = value.parse().unwrap_or(0);
        match name {
            "Own" => picture = Some(pictures::read(value.as_ref())?),
            "Style" => settings.dress(number as usize),
            _ => assert!(settings.name(name, number), "there is no setting called {name}"),
        }
    }
    let none = HWND::default;
    let mut dock = Dock::new(Handles { hub: none(), show: none(), touch: none(), panel: none(), bar: none(), start: none(), clock: none(), app: none() }, None, settings.clone())?;
    let metrics = Metrics::new(1.25, MONITOR, 1200, &settings);
    dock.dark = !light;
    dock.fit(metrics);
    if let Some(picture) = &picture {
        dock.pretend_picture(Place::Bar, picture);
        dock.pretend_picture(Place::Start, picture);
    }
    dock.pretend();
    let load = |want: &Wanted| match wall {
        Some(path) => wallpaper::from_file(path, want),
        None => match wallpaper::load(&[*want], 0, false) {
            Loaded::New(mut strips) => Ok(strips.remove(0)),
            _ => Err(windows::core::Error::empty()),
        },
    };
    let wants = dock.wanted();
    dock.set_backdrop(wants.iter().map(&load).collect::<Result<_>>()?);
    let screen = load(&Wanted { strip: MONITOR, blur: 13.0 * 1.25, ..wants[0] })?;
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

    let (pins, look) = (settings.pins.clone(), Look { dark: !light, ..Default::default() });
    let own = |file: &str| std::fs::canonicalize(file).unwrap().to_string_lossy().replace(r"\\?\", "");
    let (text, paint) = (icons::load(&format!(r"{windir}\System32\license.rtf")).ok(), icons::load(&own("Preview.png")).ok());
    let files: Vec<(&str, i64, Option<Icon>)> = vec![
        ("Holiday plan.rtf", 320, text.clone()),
        ("Garden.png", 4000, paint.clone()),
        ("Budget 2027.rtf", 9000, text.clone()),
        ("A letter to the neighbours about the summer party.rtf", 90_000, text.clone()),
        ("Sunset.png", 100_000, paint),
        ("Recipes.rtf", 300_000, text),
    ];
    // The Start menu and the search show the real apps, without looking them up in
    // the user's own folders.
    if ["start", "all", "find", "search", "app-apps"].iter().any(|s| scene.contains(s)) {
        let (start, gfx, _) = dock.start_menu();
        start.set_apps(apps::installed());
        start.set_pins(None, &pins);
        for (i, places) in start.missing().into_iter().take(80) {
            if let Some(icon) = places.iter().find_map(|p| icons::load(p).ok()) {
                start.set_icon(gfx, 1, i, &icons::shrink(icons::tile(&icon), 96));
            }
        }
    }

    let mut panels = Vec::new();
    let mut open = false;
    let mut app = None;
    let mut desk = None;
    for part in scene.split('&') {
        if let Some(page) = part.strip_prefix("app-") {
            let (page, down) = page.split_once(':').unwrap_or((page, "0"));
            let section = match page {
                "dock" => Section::Dock,
                "apps" => Section::Apps,
                "bar" => Section::Bar,
                "start" => Section::Start,
                "clock" => Section::Clock,
                "general" => Section::General,
                _ => Section::Look,
            };
            let logo = upload(&dock, icons::load(&own("logo/GlassDock.ico")).ok());
            app = Some(dock.pretend_app(section, "", down.parse().unwrap_or(0.0), logo));
            continue;
        }
        let title = |i| (PanelKind::Menu, 0, Some(Part::Menu(i)), None);
        let (kind, owner, from, hot) = match part {
            "wave" => {
                dock.point(dock.middle_of(numbers[2]));
                run(&mut dock, 0.6);
                continue;
            }
            "start" | "all" | "find" => {
                open = true;
                let (start, gfx, _) = dock.start_menu();
                start.user = ("Alex Example".into(), None);
                start.files = files.iter().map(|(name, age, icon)| start::File {
                    recent: Recent { name: (*name).into(), path: String::new(), age: *age },
                    icon: icon.as_ref().and_then(|i| gfx.picture(i.size, i.size, &i.px, true).ok()),
                }).collect();
                start.pretend(gfx, screen.clone(), look, if part == "find" { "no" } else { "" }, part == "all", (part == "start").then_some(2));
                continue;
            }
            "clock" => {
                desk = Some(dock.pretend_clock("9:41", None));
                continue;
            }
            "turn" => {
                desk = Some(dock.pretend_clock("10:00", Some(("9:59", 0.3))));
                continue;
            }
            "search" => {
                dock.pretend_query("ca");
                (PanelKind::Search, 0, None, None)
            }
            "ask" => (PanelKind::Ask, 0, None, Some(Action::Do(Power::Restart))),
            "menu" => (PanelKind::Menu, numbers[0], None, Some(Action::Open(numbers[0]))),
            "dock" => (PanelKind::Menu, 0, None, Some(Action::Settings(Section::Dock))),
            "control" => (PanelKind::Control, 0, Some(Part::Control), None),
            "wifi" => {
                dock.controls.alone = true;
                (PanelKind::Wifi, 0, Some(Part::Wifi), Some(Action::Join(1)))
            }
            "sound" => (PanelKind::Sound, 0, Some(Part::Sound), None),
            "battery" => (PanelKind::Menu, 0, Some(Part::Battery), None),
            "notes" => (PanelKind::Column, 0, Some(Part::Clock), Some(Action::OpenNote(1))),
            "logo" => (PanelKind::Menu, 0, Some(Part::Logo), Some(Action::Ask(Power::Restart))),
            "app" => (PanelKind::Menu, 0, Some(Part::App), None),
            "file" => title(0),
            "edit" => title(1),
            "view" => title(2),
            "window" => title(3),
            _ => continue,
        };
        panels.push(dock.pretend_panel(kind, owner, from, screen.clone(), hot)?);
        run(&mut dock, 0.0);
        (0..60).for_each(|_| dock.bar().step(1.0 / 60.0));
    }
    if let Some(on) = desk {
        let (target, read) = dock.gfx().hidden(on.w as u32, on.h as u32)?;
        dock.draw_clock(&target);
        lay(&mut image, &read(dock.gfx())?, on.w, (on.x, on.y));
    }
    let on = dock.bar().area();
    let (target, read) = dock.gfx().hidden(on.w as u32, on.h as u32)?;
    dock.draw_bar(&target);
    lay(&mut image, &read(dock.gfx())?, on.w, (on.x, on.y));
    if open {
        let on = dock.start_menu().0.area();
        let (target, read) = dock.gfx().hidden(on.w as u32, on.h as u32)?;
        let (start, gfx, texts) = dock.start_menu();
        start.draw(gfx, &mut gfx.frame(&target, 1.25), texts);
        lay(&mut image, &read(gfx)?, on.w, (on.x, on.y));
    }
    let on = metrics.surface();
    let (target, read) = dock.gfx().hidden(on.w as u32, on.h as u32)?;
    dock.draw(&target, false);
    lay(&mut image, &read(dock.gfx())?, on.w, (on.x, on.y));
    if let Some(on) = app {
        let (target, read) = dock.gfx().hidden(on.w as u32, on.h as u32)?;
        dock.draw_app(&target);
        let mut px = read(dock.gfx())?;
        round(&mut px, on, 10.0);
        lay(&mut image, &px, on.w, (on.x, on.y));
    }
    for panel in panels {
        let on = panel.area();
        let (target, read) = dock.gfx().hidden(on.w as u32, on.h as u32)?;
        panel.draw(&mut dock.gfx().frame(&target, 1.25), (0.0, 0.0));
        lay(&mut image, &read(dock.gfx())?, on.w, (on.x, on.y));
    }
    Ok(image)
}
