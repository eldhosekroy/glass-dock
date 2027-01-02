//! The part of the dock that looks after the settings window, and puts what is
//! chosen there into effect.

use super::*;
use crate::app::Wish;
use crate::prefs::{Facts, Section, Shown};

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
        let m = &self.metrics;
        self.app.fit(m.unit, m.monitor, (self.top(), m.monitor.y + m.monitor.h - m.reserved()));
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
            pins = kept.iter().map(|(i, a)| Shown {
                number: i.number,
                name: a.name.clone(),
                icon: i.icon.clone(),
                own: self.own_apps.contains(&pictures::of_app(&a.id)),
            }).collect();
            others = self.start.find(&self.app.state.query).into_iter().filter_map(|i| {
                let entry = &self.start.entries[i];
                let new = !kept.iter().any(|(_, a)| entry.pin.id.owns(&a.id));
                new.then(|| Shown { number: i as u32, name: entry.pin.name.clone(), icon: entry.icon.clone(), own: false })
            }).collect();
        }
        Facts { settings: self.settings.values(), dark: self.dark, startup: self.startup, battery: self.status.battery.is_some(), screens: self.many, pins, others, own: [self.bar.own.clone(), self.own_start.clone()] }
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
                self.app.state.bad = None;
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
            Number::Icon | Number::Magnify | Number::Gap | Number::Corners | Number::Lift => {
                self.show_dock();
                self.unfit = true;
                if which == Number::Magnify {
                    // Shows what it is about, as if the cursor were on the dock.
                    let middle = self.metrics.monitor.w as f32 / 2.0;
                    self.wave_at.jump(middle);
                    self.wave_on.to = 1.0;
                }
            }
            Number::Glass | Number::Tint => {
                self.face.touch();
                self.show_dock();
            }
            Number::Accent | Number::Hue => self.color(),
            Number::Mark => self.show_dock(),
            Number::StartIcon => {
                self.draw_start_button();
                self.show_dock();
            }
            Number::BarSize => self.unfit = true,
            Number::Bar | Number::Logo => self.update_bar(),
            Number::BarShow => {
                self.show_menu_bar(); // so that one sees it go
                self.arrange();
            }
            Number::BarTime => self.show_time(),
            Number::Hide => {
                self.arrange();
                self.away = false;
                self.aim();
                self.show_dock();
            }
            Number::Columns | Number::StartPlace => self.shape_start(),
            Number::ClockX | Number::ClockY | Number::Speed => {}
            Number::ClockSize => self.change_clock(),
            Number::ClockTime | Number::ClockGlass | Number::ClockWeight | Number::ClockColor => self.fit_clock(),
        }
        self.app.touch();
    }

    /// The value stays, so it is put in order and written down.
    pub(super) fn changed(&mut self, which: Number) {
        if matches!(which, Number::Icon | Number::Magnify | Number::Gap | Number::Corners | Number::Lift) {
            self.wave_on.to = 0.0;
            self.arrange();
            self.show_dock();
        } else if which == Number::BarSize {
            self.arrange();
        }
        self.save();
        self.app.touch();
    }

    pub(super) fn shape_start(&mut self) {
        self.start.set_shape(self.settings.get(Number::Columns) as usize, self.settings.is(Switch::Recent), self.settings.get(Number::StartPlace) == 1, self.settings.is(Switch::StartAll));
    }

    /// Everything that is drawn in the accent colour or in the user's own.
    fn color(&mut self) {
        if self.settings.is(Switch::StartColor) {
            self.draw_start_button();
        }
        self.face.touch();
        if self.settings.is(Switch::StartColor) || self.settings.is(Switch::MarkColor) || self.settings.get(Number::Tint) as usize > ACCENTS.len() {
            self.show_dock();
        }
    }

    pub(super) fn draw_start_button(&mut self) {
        self.items.iter_mut().filter(|i| matches!(i.kind, Kind::Start)).for_each(|i| i.icon = None);
        self.make_pictures();
        self.dirty = true;
    }

    // -----------------------------------------------------------------------
    // Pictures of the user's own.

    /// Loads the copy of their picture for the menu bar or the Start button.
    pub(super) fn fetch_own(&self, place: Place) {
        let Some(post) = self.post.clone().filter(|_| !self.side) else { return };
        let tiles = place == Place::Start && self.settings.is(Switch::Tiles);
        beside(move || {
            let icon = pictures::read(&pictures::file(place)).ok();
            post.send(Event::Own(place, if tiles { icon.map(|i| icons::tile(&i)) } else { icon }));
        });
    }

    pub(super) fn set_own(&mut self, place: Place, icon: Option<&Icon>) {
        let own = icon.and_then(|i| Own::new(&self.gfx, i).ok());
        if place == Place::Start {
            self.own_start = own;
            self.draw_start_button();
        } else {
            self.bar.own = own;
            self.update_bar();
        }
        self.owns += 1;
        self.app.touch();
    }

    /// As if the user had chosen this picture, for previews.
    pub fn pretend_picture(&mut self, place: Place, icon: &Icon) {
        self.set_own(place, Some(icon));
    }

    /// Where the copy of their picture for this place belongs.
    fn picture_file(&mut self, place: Place) -> Option<PathBuf> {
        match place {
            Place::App(number) => self.item(number)?.app().map(|a| pictures::of_app(&a.id)),
            _ => Some(pictures::file(place)),
        }
    }

    /// Lets the user choose a picture, and keeps a copy of it.
    pub(super) fn ask_for_picture(&mut self, place: Place) {
        let (Some(post), Some(to)) = (self.post.clone(), self.picture_file(place)) else { return };
        let owner = self.app.handle();
        beside(move || {
            let Some(path) = pictures::choose(owner) else { return };
            let kept = pictures::read(&path).and_then(|i| pictures::keep(&i, &to)).is_ok();
            post.send(Event::Picked(place, kept));
        });
    }

    pub(super) fn take_picture(&mut self, place: Place, good: bool) {
        self.app.state.bad = (!good).then_some(place);
        self.app.touch();
        if !good {
            return;
        }
        let (which, value) = match place {
            Place::Bar => (Number::Logo, art::LOGOS.iter().position(|l| *l == art::Logo::Own)),
            Place::Start => (Number::StartIcon, art::STARTS.iter().position(|s| *s == art::Start::Own)),
            Place::App(number) => return self.renew_app(number),
        };
        self.fetch_own(place);
        self.change(which, value.unwrap_or(0) as u32);
        self.changed(which);
    }

    /// Goes back to how it was without their picture.
    pub(super) fn drop_picture(&mut self, place: Place) {
        let Some(file) = self.picture_file(place) else { return };
        pictures::forget(&file);
        let which = match place {
            Place::Bar => Number::Logo,
            Place::Start => Number::StartIcon,
            Place::App(number) => return self.renew_app(number),
        };
        self.set_own(place, None);
        self.change(which, 0);
        self.changed(which);
    }

    /// The picture of this app has changed.
    fn renew_app(&mut self, number: u32) {
        self.own_apps = pictures::all_apps();
        let Some((id, window)) = self.item(number).and_then(|i| i.app()).map(|a| (a.id.clone(), a.windows.first().copied())) else { return };
        self.fetch(number, window);
        self.start.forget_icon(&id);
        self.load_app_icons();
        self.show_dock();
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
            Switch::Genie | Switch::Hop | Switch::Previews | Switch::Names | Switch::ClickAway => {}
            Switch::MarkColor => self.show_dock(),
            Switch::StartColor => {
                self.draw_start_button();
                self.show_dock();
            }
            Switch::StartAll => self.shape_start(),
            Switch::Seconds => self.tick(TIMER_CLOCK),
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
        self.fetch_own(Place::Start);
        self.show_dock();
    }

    /// Makes everything look like one of `settings::STYLES`.
    pub(super) fn dress(&mut self, style: usize) {
        self.settings.dress(style);
        self.save();
        self.arrange();
        self.update_bar();
        self.face.touch();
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
        self.draw_start_button();
        self.shape_start();
        self.fetch_files();
        self.arrange();
        self.change_clock();
        self.tick(TIMER_CLOCK);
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
