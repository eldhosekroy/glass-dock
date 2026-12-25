//! The pages that open at the dock and under the menu bar: menus, window
//! previews, the Control Centre, the lists of networks and of search results, and
//! the column with the calendar and the notifications.

use crate::apps;
use crate::calendar;
use crate::gfx::*;
use crate::menus;
use crate::notes::Note;
use crate::status::{self, Battery, Net, Volume};
use crate::system::{Kind, Media, MediaKey, Networks, Power, Radios};
use crate::ui::*;
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

// ---------------------------------------------------------------------------
// Menus.

pub enum Row {
    Item(String, Action),
    /// Presses these keys in the app in front, and shows them.
    Keys(&'static str, &'static [VIRTUAL_KEY]),
    /// Only information.
    Note(String),
    Switch(String, bool, Action),
    /// A name, and what can be chosen. The chosen one is marked.
    Choice(String, Vec<(&'static str, Action)>, usize),
    Line,
}

pub fn menu(mut k: Kit, rows: &[Row]) -> Result<Page> {
    let (u, t) = (k.u, k.theme);
    let segment = |p: &Picture| p.w + 18.0 * u;
    // First everything is measured, then the widest row decides.
    let mut widest = 160.0 * u;
    let mut texts = Vec::new();
    for row in rows {
        let (name, parts, extra) = match row {
            Row::Line => (None, Vec::new(), 0.0),
            Row::Item(name, _) => (Some(k.text(name, 13.0, 400, 280.0 * u)?), Vec::new(), 0.0),
            Row::Note(name) => (Some(k.text(name, 12.0, 500, 280.0 * u)?), Vec::new(), 0.0),
            Row::Keys(name, keys) => {
                let keys = k.text(&menus::key_names(keys), 12.0, 400, 120.0 * u)?;
                let extra = keys.w + 30.0 * u;
                (Some(k.text(name, 13.0, 400, 280.0 * u)?), vec![keys], extra)
            }
            Row::Switch(name, ..) => (Some(k.text(name, 13.0, 400, 280.0 * u)?), Vec::new(), 58.0 * u),
            Row::Choice(name, all, _) => {
                let name = k.text(name, 13.0, 400, 280.0 * u)?;
                let parts = all.iter().map(|(p, _)| k.text(p, 12.0, 500, 120.0 * u)).collect::<Result<Vec<_>>>()?;
                let extra = parts.iter().map(segment).sum::<f32>() + 22.0 * u;
                (Some(name), parts, extra)
            }
        };
        widest = widest.max(name.as_ref().map_or(0.0, |n| n.w) + extra);
        texts.push((name, parts));
    }
    let (inset, w) = (6.0 * u, widest + 36.0 * u);
    let height = |row: &Row| match row {
        Row::Line => 11.0 * u,
        Row::Item(..) | Row::Keys(..) | Row::Note(_) => 25.0 * u,
        _ => 33.0 * u,
    };
    let h = rows.iter().map(height).sum::<f32>() + 2.0 * inset;
    k.glass(Rect::new(0.0, 0.0, w, h), 14.0);
    let mut y = inset;
    for (row, (name, parts)) in rows.iter().zip(texts) {
        let area = Rect::new(inset, y, w - 2.0 * inset, height(row));
        y += area.h();
        let x = area.l + 11.0 * u;
        match (row, name) {
            (Row::Item(_, action), Some(name)) => {
                let spot = k.spot(area, 9.0, *action, Lit::Accent);
                k.row_text(name, x, area.cy(), t.ink, spot);
            }
            (Row::Keys(_, keys), Some(name)) => {
                let spot = k.spot(area, 9.0, Action::Press(keys), Lit::Accent);
                k.row_text(name, x, area.cy(), t.ink, spot);
                if let Some(keys) = parts.into_iter().next() {
                    let x = area.r - 11.0 * u - keys.w;
                    k.row_text(keys, x, area.cy(), t.dim, spot);
                }
            }
            (Row::Note(_), Some(name)) => k.left(name, x, area.cy(), t.dim),
            (Row::Switch(_, on, action), Some(name)) => {
                k.spot(area, 9.0, *action, Lit::Glow);
                k.left(name, x, area.cy(), t.ink);
                k.switch(area.r - 9.0 * u, area.cy(), *on);
            }
            (Row::Choice(_, all, chosen), Some(name)) => {
                k.left(name, x, area.cy(), t.ink);
                let whole = parts.iter().map(segment).sum::<f32>();
                let mut x = area.r - 6.0 * u - whole;
                k.plain(Rect::around(x + whole / 2.0, area.cy(), whole, 25.0 * u), 8.0, t.cell);
                for (i, (part, (_, action))) in parts.into_iter().zip(all).enumerate() {
                    let cell = Rect::around(x + segment(&part) / 2.0, area.cy(), segment(&part), 25.0 * u).grow(-2.0 * u);
                    if i == *chosen {
                        k.plain(cell, 6.5, if t.dark { [1.0, 1.0, 1.0, 0.26] } else { [1.0, 1.0, 1.0, 0.95] });
                    }
                    k.spot(cell, 6.5, *action, if i == *chosen { Lit::No } else { Lit::Glow });
                    x += segment(&part);
                    k.middle(part, cell.cx(), cell.cy(), t.ink);
                }
            }
            _ => k.plain(Rect::new(area.l + 11.0 * u, area.cy().round(), area.w() - 22.0 * u, 1.0), 0.0, t.line),
        }
    }
    Ok(k.finish(w, h))
}

// ---------------------------------------------------------------------------
// Live pictures of an app's windows.

/// `space` is the width of the screen; `sizes` are those of the windows.
pub fn previews(mut k: Kit, windows: &[(isize, (f32, f32))], space: f32) -> Result<Page> {
    let (u, t) = (k.u, k.theme);
    let (pad, head, gap) = (9.0 * u, 25.0 * u, 3.0 * u);
    // Many windows get smaller pictures, so that all of them fit.
    let n = windows.len().max(1) as f32;
    let free = (space - 2.0 * pad - gap * (n - 1.0)) / n;
    let max = ((200.0 * u).min(free - 2.0 * pad).max(40.0 * u), 125.0 * u);
    let mut places = Vec::new();
    let mut x = pad / 2.0;
    for (window, (w, h)) in windows {
        let scale = (max.0 / w).min(max.1 / h).min(1.0);
        let card = Rect::new(x, pad / 2.0, (w * scale).max((110.0 * u).min(max.0)) + 2.0 * pad, head + max.1 + pad);
        places.push((*window, card, Rect::around(card.cx(), card.t + head + max.1 / 2.0, w * scale, h * scale).snapped()));
        x = card.r + gap;
    }
    let (w, h) = (x - gap + pad / 2.0, head + max.1 + 2.0 * pad);
    k.glass(Rect::new(0.0, 0.0, w, h), 16.0);
    for (window, card, area) in places {
        let on = k.spot(card, 12.0, Action::Show(window), Lit::Glow);
        let title = k.text(&apps::title(window), 12.0, 500, card.w() - head - pad)?;
        k.left(title, card.l + 9.0 * u, card.t + head / 2.0, t.ink);
        let close = Rect::around(card.r - head / 2.0 - 1.0 * u, card.t + head / 2.0, 16.0 * u, 16.0 * u);
        let on_close = k.spot(close, 8.0, Action::Close(window), Lit::No);
        k.when([on, on_close], |k| {
            // The red button of a Mac window.
            k.plain(close.grow(-1.0 * u), 8.0, RED);
            let cross = k.symbol("\u{E8BB}", 7.0)?;
            k.middle(cross, close.cx(), close.cy(), [0.30, 0.02, 0.0, 0.9]);
            Ok(())
        })?;
        k.page.thumbs.push(Thumb { source: window, area });
    }
    Ok(k.finish(w, h))
}

// ---------------------------------------------------------------------------
// The Control Centre.

/// Everything it shows. `None` = this PC does not have it.
#[derive(Default)]
pub struct Controls {
    pub radios: Radios,
    pub net: Net,
    pub network: String,
    pub networks: Networks,
    pub brightness: Option<u8>,
    pub volume: Option<Volume>,
    pub battery: Option<Battery>,
    pub media: Option<Media>,
    pub cover: Option<Picture>,
    /// The list of networks was opened from the menu bar, not from the Control
    /// Centre, so there is no way back.
    pub alone: bool,
}

const WIDTH: f32 = 318.0;

pub fn volume_symbol(volume: Option<Volume>) -> &'static str {
    match volume {
        None | Some(Volume { muted: true, .. }) => "\u{E74F}",
        Some(v) if v.level < 0.005 => "\u{E992}",
        Some(v) if v.level < 0.34 => "\u{E993}",
        Some(v) if v.level < 0.67 => "\u{E994}",
        Some(_) => "\u{E995}",
    }
}

pub fn wifi_symbol(bars: u8) -> &'static str {
    match bars {
        0 | 1 => "\u{E872}",
        2 => "\u{E873}",
        3 => "\u{E874}",
        _ => "\u{E701}",
    }
}

pub fn control(mut k: Kit, c: &Controls) -> Result<Page> {
    let (u, t) = (k.u, k.theme);
    let (w, gap, high) = (WIDTH * u, 10.0 * u, 60.0 * u);
    let half = (w - gap) / 2.0;
    let mut y = 0.0;

    // Two capsules with a round switch each.
    let wifi = match (c.radios.wifi, c.net) {
        (Some(false), _) => (false, "Off".to_string()),
        (_, Net::Wired) => (true, "Ethernet in use".to_string()),
        (_, Net::Wifi(_)) => (true, if c.network.is_empty() { "Connected".into() } else { c.network.clone() }),
        (Some(true), Net::Offline) => (true, "Not connected".to_string()),
        (None, Net::Offline) => (false, "Offline".to_string()),
    };
    let bluetooth = match c.radios.bluetooth {
        Some(on) => (on, if on { "On" } else { "Off" }.to_string()),
        None => (false, "Not available".to_string()),
    };
    let capsules = [
        ("Wi-Fi", wifi, if c.net == Net::Wired { "\u{E839}" } else { "\u{E701}" }, Kind::Wifi, Action::Networks),
        ("Bluetooth", bluetooth, "\u{E702}", Kind::Bluetooth, Action::Uri("ms-settings:bluetooth")),
    ];
    for (i, (name, (on, about), symbol, kind, more)) in capsules.into_iter().enumerate() {
        let area = Rect::new(i as f32 * (half + gap), y, half, high);
        k.glass(area, 30.0);
        k.spot(area, 30.0, more, Lit::Glow);
        let round = Rect::new(area.l + 11.0 * u, area.cy() - 19.0 * u, 38.0 * u, 38.0 * u);
        k.plain(round, 19.0, if on { t.accent } else { t.cell });
        k.spot(round, 19.0, Action::Radio(kind), Lit::Glow);
        let picture = k.symbol(symbol, 17.0)?;
        k.middle(picture, round.cx(), round.cy(), if on { WHITE } else { t.ink });
        let (x, max) = (round.r + 9.0 * u, area.r - round.r - 20.0 * u);
        let name = k.text(name, 13.0, 600, max)?;
        k.left(name, x, area.cy() - 8.5 * u, t.ink);
        let about = k.text(&about, 11.5, 400, max)?;
        k.left(about, x, area.cy() + 8.5 * u, t.dim);
    }
    y += high + gap;

    // Four buttons.
    let quarter = (w - 3.0 * gap) / 4.0;
    let buttons = [
        ("Dark Mode", "\u{E708}", Action::DarkMode, t.dark),
        ("Screenshot", "\u{E722}", Action::Screenshot, false),
        ("Lock", "\u{E72E}", Action::Lock, false),
        ("Settings", "\u{E713}", Action::Uri("ms-settings:"), false),
    ];
    for (i, (name, symbol, action, on)) in buttons.into_iter().enumerate() {
        let area = Rect::new(i as f32 * (quarter + gap), y, quarter, high);
        k.glass(area, 22.0);
        if on {
            k.plain(area.grow(-0.8 * u), 21.0, [1.0, 1.0, 1.0, 0.86]);
        }
        k.spot(area, 22.0, action, Lit::Glow);
        let color = if on { [0.10, 0.10, 0.12, 1.0] } else { t.ink };
        let picture = k.symbol(symbol, 18.0)?;
        k.middle(picture, area.cx(), area.cy() - 8.0 * u, color);
        let name = k.text(name, 10.0, 500, quarter - 6.0 * u)?;
        k.middle(name, area.cx(), area.cy() + 14.5 * u, alpha(color, 0.86));
    }
    y += high + gap;

    // Sliders.
    let mut slider = |k: &mut Kit, name: &str, value: f32, symbol: &str, which: Slider| -> Result<()> {
        let area = Rect::new(0.0, y, w, 66.0 * u);
        k.glass(area, 22.0);
        let label = k.text(name, 12.0, 600, w / 2.0)?;
        k.left(label, area.l + 15.0 * u, area.t + 17.0 * u, t.ink);
        let percent = k.text(&format!("{}%", (value * 100.0).round()), 11.5, 400, w / 2.0)?;
        k.right(percent, area.r - 15.0 * u, area.t + 17.0 * u, t.dim);
        k.slider(Rect::new(area.l + 13.0 * u, area.t + 31.0 * u, w - 26.0 * u, 23.0 * u), value, symbol, which)?;
        y = area.b + gap;
        Ok(())
    };
    if let Some(percent) = c.brightness {
        slider(&mut k, "Display", percent as f32 / 100.0, "\u{E706}", Slider::Brightness)?;
    }
    if let Some(volume) = c.volume {
        slider(&mut k, "Sound", if volume.muted { 0.0 } else { volume.level }, volume_symbol(c.volume), Slider::Volume)?;
    }

    if let Some(media) = &c.media {
        let area = Rect::new(0.0, y, w, 70.0 * u);
        k.glass(area, 22.0);
        let cover = Rect::new(area.l + 12.0 * u, area.cy() - 23.0 * u, 46.0 * u, 46.0 * u);
        match &c.cover {
            Some(picture) => k.image(cover, picture.clone(), 9.0),
            None => {
                k.plain(cover, 9.0, t.cell);
                let note = k.symbol("\u{EC4F}", 18.0)?;
                k.middle(note, cover.cx(), cover.cy(), t.dim);
            }
        }
        let keys = [
            ("\u{EB9E}", MediaKey::Previous),
            (if media.playing { "\u{F8AE}" } else { "\u{F5B0}" }, MediaKey::PlayPause),
            ("\u{EB9D}", MediaKey::Next),
        ];
        let first = area.r - 10.0 * u - 3.0 * 32.0 * u;
        for (i, (symbol, key)) in keys.into_iter().enumerate() {
            let on = Rect::new(first + i as f32 * 32.0 * u, area.cy() - 16.0 * u, 32.0 * u, 32.0 * u);
            k.spot(on, 16.0, Action::Media(key), Lit::Glow);
            let picture = k.symbol(symbol, if i == 1 { 17.0 } else { 14.0 })?;
            k.middle(picture, on.cx(), on.cy(), t.ink);
        }
        let (x, max) = (cover.r + 11.0 * u, first - cover.r - 16.0 * u);
        let title = k.text(&media.title, 12.5, 600, max)?;
        k.left(title, x, area.cy() - if media.artist.is_empty() { 0.0 } else { 8.5 * u }, t.ink);
        if !media.artist.is_empty() {
            let artist = k.text(&media.artist, 11.5, 400, max)?;
            k.left(artist, x, area.cy() + 8.5 * u, t.dim);
        }
        y = area.b + gap;
    }

    // Battery, and the way to everything Windows offers.
    let area = Rect::new(0.0, y, w, 34.0 * u);
    k.glass(area, 17.0);
    if let Some(b) = c.battery {
        let text = k.text(&format!("Battery {}%{}", b.percent, if b.charging { ", charging" } else { "" }), 12.0, 500, w / 2.0)?;
        k.left(text, area.l + 15.0 * u, area.cy(), t.ink);
    }
    let text = k.text("Windows quick settings", 12.0, 500, w / 2.0)?;
    let on = Rect { l: area.r - text.w - 26.0 * u, ..area }.grow(-3.0 * u);
    k.spot(on, 14.0, Action::QuickSettings, Lit::Glow);
    k.middle(text, on.cx(), on.cy(), t.dim);
    Ok(k.finish(w, area.b))
}

/// The list of Wi-Fi networks.
pub fn wifi(mut k: Kit, c: &Controls) -> Result<Page> {
    const MOST: usize = 9;
    let (u, t) = (k.u, k.theme);
    let (w, line) = (WIDTH * u, 36.0 * u);
    let on = c.radios.wifi.unwrap_or(false);
    let empty = Vec::new();
    let (all, note) = match (&c.networks, on) {
        (_, false) => (&empty, None),
        (Networks::List(all), _) if !all.is_empty() => (all, None),
        (Networks::List(_), _) => (&empty, Some("No networks found nearby.")),
        (Networks::Unknown, _) => (&empty, Some("Looking for networks…")),
        (Networks::LocationOff, _) => (&empty, Some("Windows only lists nearby networks while Location is switched on. You can switch it on, or use Windows' own list.")),
    };
    let current = (on && matches!(c.net, Net::Wifi(_)) && !all.iter().any(|n| n.connected)).then_some(&c.network);
    let note = note.map(|n| k.lines(n, 12.0, 400, w - 36.0 * u, 5)).transpose()?;
    let blocked = on && c.networks == Networks::LocationOff;

    let head = 46.0 * u;
    let body = current.map_or(0.0, |_| line) + all.len().min(MOST) as f32 * line + note.as_ref().map_or(0.0, |n| n.h + 20.0 * u);
    let foot = if blocked { 3.0 } else { 2.0 } * 31.0 * u + 13.0 * u;
    let h = head + body + foot;
    k.glass(Rect::new(0.0, 0.0, w, h), 24.0);

    let mut x = 18.0 * u;
    if !c.alone {
        let back = Rect::new(9.0 * u, head / 2.0 - 14.0 * u, 28.0 * u, 28.0 * u);
        k.spot(back, 14.0, Action::Back, Lit::Glow);
        let arrow = k.symbol("\u{E76B}", 12.0)?;
        k.middle(arrow, back.cx(), back.cy(), t.ink);
        x = back.r + 6.0 * u;
    }
    let title = k.text("Wi-Fi", 14.5, 600, w / 2.0)?;
    k.left(title, x, head / 2.0, t.ink);
    if c.radios.wifi.is_some() {
        k.spot(Rect::new(w - 54.0 * u, head / 2.0 - 13.0 * u, 42.0 * u, 26.0 * u), 13.0, Action::Radio(Kind::Wifi), Lit::No);
        k.switch(w - 16.0 * u, head / 2.0, on);
    }
    let rule = |k: &mut Kit, y: f32| k.plain(Rect::new(16.0 * u, y.round(), w - 32.0 * u, 1.0), 0.0, t.line);
    rule(&mut k, head);

    let mut y = head + 3.0 * u;
    let mut row = |k: &mut Kit, name: &str, bars: u8, lock: bool, used: bool, action: Action| -> Result<()> {
        let area = Rect::new(8.0 * u, y, w - 16.0 * u, line);
        if action != Action::Nothing {
            k.spot(area, 11.0, action, Lit::Glow);
        }
        let round = Rect::around(area.l + 20.0 * u, area.cy(), 26.0 * u, 26.0 * u);
        k.plain(round, 13.0, if used { t.accent } else { t.cell });
        if bars < 4 {
            let faint = k.symbol(wifi_symbol(4), 13.0)?;
            k.middle(faint, round.cx(), round.cy(), alpha(if used { WHITE } else { t.ink }, 0.35));
        }
        let picture = k.symbol(wifi_symbol(bars), 13.0)?;
        k.middle(picture, round.cx(), round.cy(), if used { WHITE } else { t.ink });
        let name = k.text(name, 13.0, if used { 600 } else { 400 }, area.w() - 80.0 * u)?;
        k.left(name, round.r + 9.0 * u, area.cy(), t.ink);
        if lock || used {
            let mark = k.symbol(if used { "\u{E73E}" } else { "\u{E72E}" }, 12.0)?;
            k.right(mark, area.r - 10.0 * u, area.cy(), if used { t.accent } else { t.dim });
        }
        y = area.b;
        Ok(())
    };
    if let Some(name) = current {
        let bars = if let Net::Wifi(b) = c.net { b } else { 4 };
        row(&mut k, if name.is_empty() { "Connected" } else { name }, bars, false, true, Action::Nothing)?;
    }
    for (i, n) in all.iter().take(MOST).enumerate() {
        // A new network needs a password, which only Windows itself should ask for.
        let action = match (n.connected, n.known) {
            (true, _) => Action::Nothing,
            (_, true) => Action::Join(i),
            _ => Action::Uri("ms-availablenetworks:"),
        };
        row(&mut k, &n.name, n.bars, n.secure, n.connected, action)?;
    }
    if let Some(note) = note {
        let middle = y + 10.0 * u + note.h / 2.0;
        k.left(note, 18.0 * u, middle, t.dim);
    }

    let mut y = head + body + 4.0 * u;
    rule(&mut k, y);
    y += 4.0 * u;
    let links = [
        ("Location settings…", "ms-settings:privacy-location"),
        ("Show Windows' network list", "ms-availablenetworks:"),
        ("Wi-Fi settings…", "ms-settings:network-wifi"),
    ];
    for (name, uri) in links.into_iter().skip(!blocked as usize) {
        let area = Rect::new(8.0 * u, y, w - 16.0 * u, 31.0 * u);
        let spot = k.spot(area, 10.0, Action::Uri(uri), Lit::Accent);
        let name = k.text(name, 13.0, 400, w)?;
        k.row_text(name, area.l + 11.0 * u, area.cy(), t.ink, spot);
        y = area.b;
    }
    Ok(k.finish(w, h))
}

/// The slider that opens from the menu bar.
pub fn sound(mut k: Kit, volume: Option<Volume>) -> Result<Page> {
    let (u, t) = (k.u, k.theme);
    let (w, h) = (280.0 * u, 112.0 * u);
    k.glass(Rect::new(0.0, 0.0, w, h), 20.0);
    let title = k.text("Sound", 13.0, 600, w / 2.0)?;
    k.left(title, 16.0 * u, 19.0 * u, t.ink);
    let level = volume.map_or(0.0, |v| if v.muted { 0.0 } else { v.level });
    let percent = k.text(&format!("{}%", (level * 100.0).round()), 11.5, 400, w / 2.0)?;
    k.right(percent, w - 16.0 * u, 19.0 * u, t.dim);
    k.slider(Rect::new(13.0 * u, 36.0 * u, w - 26.0 * u, 23.0 * u), level, volume_symbol(volume), Slider::Volume)?;
    k.plain(Rect::new(16.0 * u, (71.0 * u).round(), w - 32.0 * u, 1.0), 0.0, t.line);
    let area = Rect::new(6.0 * u, 78.0 * u, w - 12.0 * u, 27.0 * u);
    let spot = k.spot(area, 10.0, Action::Uri("ms-settings:sound"), Lit::Accent);
    let name = k.text("Sound Settings…", 13.0, 400, w)?;
    k.row_text(name, area.l + 10.0 * u, area.cy(), t.ink, spot);
    Ok(k.finish(w, h))
}

/// Asks before the PC restarts, shuts down or logs out.
pub fn ask(mut k: Kit, what: Power) -> Result<Page> {
    let (title, name) = match what {
        Power::Restart => ("Restart this PC now?", "Restart"),
        Power::ShutDown => ("Shut down this PC now?", "Shut Down"),
        Power::LogOut => ("Log out now?", "Log Out"),
    };
    let (u, t) = (k.u, k.theme);
    let (w, pad) = (290.0 * u, 18.0 * u);
    let title = k.text(title, 15.0, 700, w)?;
    let about = k.lines("Open apps are closed. Save your work first.", 12.5, 400, w - 2.0 * pad, 3)?;
    let line = 30.0 * u;
    let h = pad + title.h + 5.0 * u + about.h + 16.0 * u + line + pad;
    k.glass(Rect::new(0.0, 0.0, w, h), 24.0);
    let mut y = pad;
    let (high, under) = (title.h, about.h);
    k.left(title, pad, y + high / 2.0, t.ink);
    y += high + 5.0 * u;
    k.left(about, pad, y + under / 2.0, t.dim);
    y += under + 16.0 * u;
    let half = (w - 2.0 * pad - 10.0 * u) / 2.0;
    for (i, (name, action, back, ink)) in [("Cancel", Action::Dismiss, t.cell, t.ink), (name, Action::Do(what), t.accent, WHITE)].into_iter().enumerate() {
        let area = Rect::new(pad + i as f32 * (half + 10.0 * u), y, half, line);
        k.plain(area, 15.0, back);
        k.spot(area, 15.0, action, Lit::Glow);
        let name = k.text(name, 13.0, 600, half)?;
        k.middle(name, area.cx(), area.cy(), ink);
    }
    Ok(k.finish(w, h))
}

/// A field in the middle of the screen, and what was found below it.
pub fn search(mut k: Kit, query: &str, found: &[(usize, String, Option<Picture>)]) -> Result<Page> {
    let (u, t) = (k.u, k.theme);
    let (w, head, line) = (SEARCH * u, 54.0 * u, 40.0 * u);
    let rows = if query.trim().is_empty() { 0 } else { found.len() + 1 };
    let h = head + if rows > 0 { rows as f32 * line + 15.0 * u } else { 0.0 };
    k.glass(Rect::new(0.0, 0.0, w, h), 26.0);
    let symbol = k.symbol("\u{E721}", 19.0)?;
    k.middle(symbol, 28.0 * u, head / 2.0, t.dim);
    let x = 50.0 * u;
    let mut caret = x;
    if query.is_empty() {
        let text = k.text("Search apps and files", 21.0, 400, w - 70.0 * u)?;
        k.left(text, x + 3.0 * u, head / 2.0, alpha(t.ink, 0.38));
    } else {
        // Spaces at the end count as well.
        let text = k.text(&query.replace(' ', "\u{A0}"), 21.0, 400, w - 70.0 * u)?;
        caret += text.w;
        k.left(text, x, head / 2.0, t.ink);
    }
    k.plain(Rect::around(caret + 1.0 * u, head / 2.0, 1.6 * u, 24.0 * u), 1.0, t.accent);
    if rows == 0 {
        return Ok(k.finish(w, h));
    }
    k.plain(Rect::new(18.0 * u, head.round(), w - 36.0 * u, 1.0), 0.0, t.line);
    let mut y = head + 7.0 * u;
    for (i, name, icon) in found {
        let area = Rect::new(8.0 * u, y, w - 16.0 * u, line);
        let spot = k.spot(area, 13.0, Action::Launch(*i), Lit::Accent);
        if let Some(icon) = icon {
            k.image(Rect::new(area.l + 9.0 * u, area.cy() - 14.0 * u, 28.0 * u, 28.0 * u), icon.clone(), 0.0);
        }
        let name = k.text(name, 14.5, 500, area.w() - 60.0 * u)?;
        k.row_text(name, area.l + 47.0 * u, area.cy(), t.ink, spot);
        y = area.b;
    }
    let area = Rect::new(8.0 * u, y, w - 16.0 * u, line);
    let spot = k.spot(area, 13.0, Action::FindFiles, Lit::Accent);
    let symbol = k.symbol("\u{E8B7}", 17.0)?;
    let at = area.l + 23.0 * u - symbol.w / 2.0;
    k.row_text(symbol, at, area.cy(), t.dim, spot);
    let name = k.text(&format!("Search files for “{}”", query.trim()), 14.5, 500, area.w() - 60.0 * u)?;
    k.row_text(name, area.l + 47.0 * u, area.cy(), t.ink, spot);
    Ok(k.finish(w, h))
}

const SEARCH: f32 = 560.0;

// ---------------------------------------------------------------------------
// The column at the right: calendar and notifications.

#[derive(Default)]
pub struct Inbox {
    /// `None` = not read yet or not allowed.
    pub notes: Option<Vec<Note>>,
    pub icons: Vec<Option<Picture>>,
    pub denied: bool,
    /// Months away from the current one.
    pub month: i32,
}

pub const COLUMN: f32 = 340.0;

pub fn column(mut k: Kit, c: &Inbox, today: status::Day) -> Result<Page> {
    let (u, t) = (k.u, k.theme);
    let (w, gap) = (COLUMN * u, 10.0 * u);

    // The calendar: today at the left, the month at the right.
    let first = status::first_weekday();
    let (year, month) = calendar::shift(today.year, today.month, c.month);
    let grid = calendar::grid(year, month, first);
    let (cell, line) = (28.0 * u, 23.0 * u);
    let area = Rect::new(0.0, 0.0, w, 62.0 * u + 6.0 * line);
    k.glass(area, 24.0);
    let x = area.l + 18.0 * u;
    let name = k.text(&status::format_day(today, "dddd").to_uppercase(), 11.0, 700, 100.0 * u)?;
    k.left(name, x, area.t + 24.0 * u, RED);
    let number = k.text(&today.day.to_string(), 46.0, 300, 100.0 * u)?;
    k.left(number, x - 2.0 * u, area.t + 58.0 * u, t.ink);
    if c.month != 0 {
        let text = k.text("Today", 12.0, 500, 100.0 * u)?;
        let on = Rect::new(x, area.b - 42.0 * u, text.w + 22.0 * u, 26.0 * u);
        k.plain(on, 13.0, t.cell);
        k.spot(on, 13.0, Action::Month(0), Lit::Glow);
        k.middle(text, on.cx(), on.cy(), t.ink);
    }
    let left = area.r - 14.0 * u - 7.0 * cell;
    let title = k.text(&status::format_day(status::Day { year, month, day: 1 }, "MMMM yyyy"), 13.0, 600, 5.0 * cell)?;
    k.left(title, left + 7.0 * u, area.t + 24.0 * u, t.ink);
    for (i, (symbol, by)) in [("\u{E76B}", c.month - 1), ("\u{E76C}", c.month + 1)].into_iter().enumerate() {
        let on = Rect::around(area.r - 14.0 * u - (1.6 - i as f32) * cell, area.t + 24.0 * u, 24.0 * u, 24.0 * u);
        k.spot(on, 12.0, Action::Month(by), Lit::Glow);
        let arrow = k.symbol(symbol, 10.0)?;
        k.middle(arrow, on.cx(), on.cy(), t.ink);
    }
    for i in 0..7 {
        // 1 January 2024 was a Monday.
        let day = status::format_day(status::Day { year: 2024, month: 1, day: 1 + ((first + i) % 7) as i32 }, "ddd");
        let letter: String = day.chars().take(1).collect::<String>().to_uppercase();
        let letter = k.text(&letter, 10.5, 600, cell)?;
        k.middle(letter, left + (i as f32 + 0.5) * cell, area.t + 45.0 * u, t.dim);
    }
    for (r, row) in grid.iter().enumerate() {
        for (i, day) in row.iter().enumerate().filter(|(_, d)| **d > 0) {
            let (cx, cy) = (left + (i as f32 + 0.5) * cell, area.t + 65.0 * u + r as f32 * line);
            let now = c.month == 0 && *day == today.day;
            if now {
                k.plain(Rect::around(cx, cy, 22.0 * u, 22.0 * u), 11.0, RED);
            }
            let number = k.text(&day.to_string(), 12.0, if now { 600 } else { 400 }, cell)?;
            let weekend = (first + i) % 7 >= 5;
            k.middle(number, cx, cy, if now { WHITE } else if weekend { t.dim } else { t.ink });
        }
    }
    let mut y = area.b + gap;

    // The notifications.
    let none = Vec::new();
    let notes = c.notes.as_ref().unwrap_or(&none);
    let head = Rect::new(0.0, y, w, 34.0 * u);
    k.glass(head, 17.0);
    let text = match (&c.notes, c.denied) {
        (_, true) => "Notifications are not shared with apps",
        (Some(n), _) if n.is_empty() => "No Notifications",
        _ => "Notifications",
    };
    let title = k.text(text, 12.5, 600, w - 100.0 * u)?;
    k.left(title, head.l + 15.0 * u, head.cy(), t.ink);
    let (label, action) = match notes.is_empty() {
        true => ("Windows", Action::NotificationCenter),
        false => ("Clear All", Action::RemoveNotes),
    };
    let label = k.text(label, 12.0, 500, 100.0 * u)?;
    let on = Rect { l: head.r - label.w - 26.0 * u, ..head }.grow(-3.0 * u);
    k.spot(on, 14.0, action, Lit::Glow);
    k.middle(label, on.cx(), on.cy(), t.dim);
    y = head.b + gap;

    for (i, n) in notes.iter().enumerate() {
        let x = 60.0 * u;
        let max = w - x - 16.0 * u;
        let time = k.text(&calendar::ago(n.age), 11.0, 400, 100.0 * u)?;
        let title = k.text(&n.title, 13.0, 600, max - time.w - 8.0 * u)?;
        let body = if n.body.is_empty() { n.app.clone() } else { n.body.clone() };
        let body = k.lines(&body, 12.5, 400, max, 4)?;
        let high = (title.h + body.h + 22.0 * u).max(58.0 * u);
        let area = Rect::new(0.0, y, w, high);
        k.glass(area, 20.0);
        let on = k.spot(area, 20.0, Action::OpenNote(i), Lit::Glow);
        let icon = Rect::new(area.l + 13.0 * u, area.cy() - 17.0 * u, 34.0 * u, 34.0 * u);
        if let Some(Some(picture)) = c.icons.get(i) {
            k.image(icon, picture.clone(), 0.0);
        }
        let top = area.cy() - (title.h + body.h + 1.0 * u) / 2.0;
        let middle = top + title.h / 2.0;
        k.right(time, area.r - 15.0 * u, middle, t.dim);
        let under = top + title.h + 1.0 * u + body.h / 2.0;
        k.left(title, x, middle, t.ink);
        k.left(body, x, under, alpha(t.ink, 0.88));
        // The cross at the corner, like on a Mac.
        let cross = Rect::around(area.l + 7.0 * u, area.t + 7.0 * u, 20.0 * u, 20.0 * u);
        let on_cross = k.spot(cross, 10.0, Action::RemoveNote(i), Lit::No);
        k.when([on, on_cross], |k| {
            k.plain(cross, 10.0, if t.dark { [0.36, 0.36, 0.39, 1.0] } else { [0.98, 0.98, 0.98, 1.0] });
            let picture = k.symbol("\u{E8BB}", 7.5)?;
            k.middle(picture, cross.cx(), cross.cy(), t.ink);
            Ok(())
        })?;
        y = area.b + gap;
    }
    Ok(k.finish(w, y - gap))
}
