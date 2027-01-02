//! The part of the dock that looks after the settings window, and puts what is
//! chosen there into effect.

use super::*;
use crate::app::Wish;
use crate::prefs::{Facts, Section};

/// The dock stays this long after a change, even if it hides otherwise.
const LOOK: u32 = 1800;

impl Dock {
    pub(super) fn open_app(&mut self, section: Option<Section>) {
        if self.post.is_none() {
            return;
        }
        self.close_panel();
        self.close_start(false);
        if self.side {
            if let Some(home) = &self.home {
                home.send(Event::AppOpen(section));
            }
            return;
        }
        self.fit_app();
        self.startup = settings::starts_with_windows();
        self.app.show(section);
        if self.app.icon.is_none() {
            self.fetch_badge();
        }
        self.list_apps();
        self.timer(TIMER_SYNC, 30);
    }

    pub(super) fn fit_app(&mut self) {
        let (m, bar) = (&self.metrics, self.bar.area());
        self.app.fit(m.unit, m.monitor, (bar.y + bar.h, m.monitor.y + m.monitor.h - m.reserved()));
    }

    fn close_app(&mut self) {
        self.app.hide();
        self.timer(TIMER_SYNC, 30);
        self.timer(TIMER_TRIM, 4000);
        self.follow_app();
    }

    /// The icon of this program, for the top of the window.
    fn fetch_badge(&self) {
        let Some(post) = self.post.clone() else { return };
        beside(move || {
            let exe = std::env::current_exe().unwrap_or_default();
            if let Ok(icon) = icons::load(&exe.to_string_lossy()) {
                post.send(Event::Badge(icons::shrink(icon, 96)));
            }
        });
    }

    pub(super) fn set_badge(&mut self, icon: &Icon) {
        self.app.icon = self.gfx.picture(icon.size, icon.size, &icon.px, true).ok();
        self.app.touch();
    }

    pub(super) fn facts(&self) -> Facts {
        let (mut pins, mut others) = (Vec::new(), Vec::new());
        if self.app.state.section == Section::Apps {
            let kept: Vec<(&Item, &App)> = self.items.iter().filter(|i| i.pinned()).filter_map(|i| Some((i, i.app()?))).collect();
            pins = kept.iter().map(|(i, a)| (i.number, a.name.clone(), i.icon.clone())).collect();
            others = self.start.find(&self.app.state.query).into_iter().filter_map(|i| {
                let entry = &self.start.entries[i];
                let new = !kept.iter().any(|(_, a)| entry.pin.id.owns(&a.id));
                new.then(|| (i as u32, entry.pin.name.clone(), entry.icon.clone()))
            }).collect();
        }
        Facts { settings: self.settings.values(), dark: self.dark, startup: self.startup, battery: self.status.battery.is_some(), screens: self.many, pins, others }
    }

    pub(super) fn on_app(&mut self, event: Event) {
        let wish = match event {
            Event::Move(_, x, y) => self.app.point(Some((x, y))),
            Event::Leave(_) => self.app.point(None),
            Event::Down(_, Button::Left) => self.app.down(),
            Event::Up(_, Button::Left) => self.app.up(),
            Event::Wheel(_, turns) => {
                self.app.wheel(turns);
                None
            }
            Event::Key(_, key @ (0x25 | 0x27)) => {
                // Left and Right move the slider chosen with the Tab key.
                if let Some(which) = self.app.slider() {
                    let ((least, most), now) = (which.range(), self.settings.get(which));
                    let step = ((most - least) / 20).max(1);
                    self.change(which, if key == 0x27 { now + step } else { now.saturating_sub(step) });
                    self.changed(which);
                }
                None
            }
            Event::Key(_, key) => self.app.key(VIRTUAL_KEY(key)),
            Event::Char(_, letter) => {
                self.app.write(letter);
                None
            }
            Event::AppActive(on) => {
                self.app.state.active = on;
                self.app.touch();
                self.follow_app();
                None
            }
            Event::AppClose => Some(Wish::Do(Action::CloseSettings)),
            Event::AppOpen(section) => {
                self.open_app(section);
                None
            }
            _ => None,
        };
        match wish {
            Some(Wish::Do(Action::Settings(section))) => {
                self.app.turn_to(section);
                if section == Section::Apps {
                    self.list_apps();
                }
            }
            Some(Wish::Do(action)) => {
                let sure = std::mem::take(&mut self.app.state.sure);
                if action == Action::Reset && !sure {
                    self.app.state.sure = true;
                } else {
                    self.act(action);
                }
                self.app.touch();
            }
            Some(Wish::Set(which, value)) => self.change(which, value),
            Some(Wish::Done(which)) => self.changed(which),
            None => {}
        }
    }

    /// While its settings are in front, the dock does not hide behind windows.
    fn follow_app(&mut self) {
        if self.hides() {
            self.timer(TIMER_LEAVE, 500);
        } else if self.away {
            self.away = false;
            self.aim();
        }
    }

    /// Shows the dock for a moment, so that the change can be seen.
    pub(super) fn show_dock(&mut self) {
        if self.away {
            self.away = false;
            self.aim();
        }
        if self.hides() {
            self.timer(TIMER_LEAVE, LOOK);
        }
        self.dirty = true;
    }

    /// Takes over a new value, also while a slider is still held.
    pub(super) fn change(&mut self, which: Number, value: u32) {
        if self.settings.get(which) == value {
            return;
        }
        self.settings.set(which, value);
        match which {
            Number::Icon | Number::Magnify | Number::Gap => {
                self.show_dock();
                self.unfit = true;
                if which == Number::Magnify {
                    // Shows what it is about, as if the cursor were on the dock.
                    let middle = self.metrics.monitor.w as f32 / 2.0;
                    self.wave_at.jump(middle);
                    self.wave_on.to = 1.0;
                }
            }
            Number::Glass => {
                self.face.touch();
                self.show_dock();
            }
            Number::Bar => self.update_bar(),
            Number::Hide => {
                self.arrange();
                self.away = false;
                self.aim();
                self.show_dock();
            }
            Number::Columns => self.shape_start(),
            Number::Accent | Number::ClockX | Number::ClockY => {}
            Number::ClockSize => self.change_clock(),
            Number::ClockTime => self.fit_clock(),
        }
        self.app.touch();
    }

    /// The value stays, so it is put in order and written down.
    pub(super) fn changed(&mut self, which: Number) {
        if matches!(which, Number::Icon | Number::Magnify | Number::Gap) {
            self.wave_on.to = 0.0;
            self.arrange();
            self.show_dock();
        }
        self.save();
        self.app.touch();
    }

    pub(super) fn shape_start(&mut self) {
        self.start.set_shape(self.settings.get(Number::Columns) as usize, self.settings.is(Switch::Recent));
    }

    pub(super) fn flip(&mut self, what: Switch) {
        self.settings.flip(what);
        match what {
            Switch::Tiles => self.renew_icons(),
            Switch::Trash => {
                self.show_trash();
                self.make_pictures();
                self.show_dock();
            }
            Switch::Replace => {
                self.arrange();
                self.update_bar();
            }
            Switch::WinKey => self.take_windows_key(),
            Switch::Listed => self.list_itself(),
            Switch::Recent => {
                self.shape_start();
                self.fetch_files();
            }
            Switch::Clock | Switch::ClockDate => self.change_clock(),
            Switch::ClockLock => self.fit_clock(),
            Switch::Genie | Switch::Hop | Switch::Previews => {}
            Switch::Screens => self.news.push(News::Screens),
            _ => self.update_bar(),
        }
        self.save();
        self.app.touch();
    }

    pub(super) fn list_itself(&self) {
        let on = self.settings.is(Switch::Listed);
        beside(move || apps::list_itself(on));
        // The Start menu looks again a little later.
        self.timer(TIMER_APPS, 3000);
    }

    /// Loads all icons again, now with or without tiles.
    fn renew_icons(&mut self) {
        let all: Vec<_> = self.items.iter().filter_map(|i| Some((i.number, i.app()?.windows.first().copied()))).collect();
        for (number, window) in all {
            self.fetch(number, window);
        }
        self.start.forget_icons();
        self.load_app_icons();
        self.show_dock();
    }

    pub(super) fn reset(&mut self) {
        let before = self.settings.values();
        self.settings.reset();
        self.save();
        self.news.push(News::Screens);
        if before.is(Switch::Tiles) != self.settings.is(Switch::Tiles) {
            self.renew_icons();
        }
        if before.is(Switch::Listed) != self.settings.is(Switch::Listed) {
            self.list_itself();
        }
        self.show_trash();
        self.make_pictures();
        self.shape_start();
        self.fetch_files();
        self.arrange();
        self.change_clock();
        self.update_bar();
        self.show_dock();
    }

    /// Moves a pinned app past its neighbour; both glide.
    pub(super) fn shift(&mut self, number: u32, by: i32) {
        let Some(from) = self.items.iter().position(|i| i.number == number) else { return };
        let to = from.wrapping_add_signed(by as isize);
        if !self.items.get(to).is_some_and(Item::pinned) {
            return;
        }
        let (_, places) = self.places();
        let way = places[to].0 - places[from].0;
        self.items.swap(from, to);
        self.items[to].shift.nudge(-way);
        self.items[from].shift.nudge(way);
        self.save_pins();
        self.show_dock();
    }

    /// Closes or minimises the window from its own buttons.
    pub(super) fn act_app(&mut self, action: Action) {
        match action {
            Action::CloseSettings if self.side => apps::close(self.handles.app.0 as isize),
            Action::CloseSettings => self.close_app(),
            Action::MinimizeSettings => {
                let window = self.app.handle();
                match self.items.iter().find(|i| i.app().is_some_and(|a| a.windows.contains(&window))).map(|i| i.number) {
                    Some(number) => self.minimize(number, window),
                    None => apps::minimize(window),
                }
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // For the preview picture.

    /// The window as if it were open, scrolled down by `down` units.
    pub fn pretend_app(&mut self, section: Section, query: &str, down: f32, icon: Option<Picture>) -> Area {
        self.app.icon = icon;
        self.fit_app();
        self.app.pretend(section, query, down);
        let facts = self.facts();
        (0..2).for_each(|_| self.app.step(&self.gfx, 0.0, &facts));
        self.app.area()
    }

    pub fn draw_app(&self, target: &Target) {
        let mut frame = self.gfx.frame(target, self.metrics.unit);
        self.app.draw(&self.gfx, &mut frame, &mut Texts::default(), &self.facts());
    }
}
