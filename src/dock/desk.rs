//! The part of the dock that looks after the clock on the desktop.

use super::*;
use crate::clock::{Form, Tone};

impl Dock {
    /// Fits the clock to the screen and to the settings.
    pub(super) fn fit_clock(&mut self) {
        let s = &self.settings;
        let form = Form {
            on: s.is(Switch::Clock) && !self.side,
            size: s.get(Number::ClockSize) as usize,
            date: s.is(Switch::ClockDate),
            locked: s.is(Switch::ClockLock),
            bare: s.get(Number::ClockGlass) == 1,
            weight: s.get(Number::ClockWeight) as usize,
            colored: s.get(Number::ClockColor) == 1,
            place: (s.get(Number::ClockX), s.get(Number::ClockY)),
        };
        let m = &self.metrics;
        let room = (self.top(), m.monitor.y + m.monitor.h - m.reserved());
        self.broken |= !self.face.fit(&self.gfx, m.unit, m.monitor, room, form);
        self.tell_time();
        self.lay_clock(); // the desktop may lie on top of everything right now
        self.dirty = true;
    }

    /// The glass and the colours that the user has chosen.
    pub(super) fn tone(&self) -> Tone {
        let s = &self.settings;
        Tone { glass: s.get(Number::Glass), tint: s.get(Number::Tint), hue: s.get(Number::Hue), accent: self.accent() }
    }

    /// The same after a change in the settings, which may need another part of the
    /// wallpaper.
    pub(super) fn change_clock(&mut self) {
        self.fit_clock();
        if self.face.is_on() {
            self.ask_clock_back();
        } else {
            self.timer(TIMER_TRIM, 4000);
        }
    }

    pub(super) fn tell_time(&mut self) {
        let (time, date) = status::desk_clock(self.settings.get(Number::ClockTime));
        self.face.tell(&self.gfx, time, date);
    }

    /// Loads only what lies behind the clock. While it is moved, that is everything.
    fn ask_clock_back(&mut self) {
        let Some(post) = self.post.clone() else { return };
        self.clock_asked += 1;
        let id = self.clock_asked;
        let want = self.clock_wants();
        beside(move || {
            if let Loaded::New(mut strips) = wallpaper::load(&[want], 0, false) {
                post.send(Event::ClockBack(id, strips.remove(0)));
            }
        });
    }

    pub(super) fn clock_wants(&self) -> Wanted {
        let monitor = self.metrics.monitor;
        let strip = if self.face.is_moved() { monitor } else { self.face.needs() };
        Wanted { monitor, desktop: desktop(), strip, blur: 9.0 * self.metrics.unit, rough: false }
    }

    /// Something for the clock from the wallpaper that was just loaded.
    pub(super) fn set_clock_back(&mut self, id: Option<u32>, strip: Strip) {
        let late = id.is_some_and(|id| id != self.clock_asked);
        if late || !self.face.is_on() {
            return;
        }
        // A small part does not help while it is moved, and afterwards the right
        // one is on its way.
        if id.is_none() && self.face.is_moved() {
            return;
        }
        if !self.face.set_back(&self.gfx, strip) {
            self.ask_clock_back();
        }
        self.dirty = true;
    }

    /// Puts the clock where it belongs: above the desktop, below everything else.
    pub(super) fn lay_clock(&mut self) {
        if self.face.is_on() && !self.handles.clock.is_invalid() {
            taskbar::lay_on_desktop(self.handles.clock);
        }
    }

    pub(super) fn on_clock(&mut self, event: Event) {
        match event {
            Event::Move(_, x, y) => {
                // Something else took the mouse, for example a question from Windows.
                if self.face.is_held() && unsafe { GetKeyState(VK_LBUTTON.0 as i32) } >= 0 {
                    self.drop_clock();
                }
                if self.face.point(Some((x, y))) {
                    self.close_panel();
                    self.ask_clock_back();
                }
            }
            Event::Leave(_) if !self.face.is_held() => {
                self.face.point(None);
            }
            Event::Down(_, button) => {
                self.close_panel();
                if button == Button::Left {
                    self.face.down();
                }
            }
            Event::Up(_, Button::Left) => self.drop_clock(),
            Event::Up(_, Button::Right) => {
                if let Some(at) = self.face.at() {
                    self.open_clock_menu(at);
                }
            }
            _ => {}
        }
        self.dirty = true;
    }

    fn drop_clock(&mut self) {
        if let Some((x, y)) = self.face.up() {
            self.settings.set(Number::ClockX, x);
            self.settings.set(Number::ClockY, y);
            self.save();
            self.ask_clock_back();
            self.timer(TIMER_TRIM, 4000); // the whole wallpaper is no longer needed
        }
    }

    fn open_clock_menu(&mut self, (x, y): (i32, i32)) {
        let locked = self.settings.is(Switch::ClockLock);
        let rows = [
            Row::Item("Clock Settings…".into(), Action::Settings(Section::Clock)),
            Row::Item(if locked { "Unlock Its Place" } else { "Lock Its Place" }.into(), Action::Flip(Switch::ClockLock)),
            Row::Line,
            Row::Item("Hide Clock".into(), Action::Flip(Switch::Clock)),
        ];
        let page = pages::menu(Kit::new(&self.gfx, self.metrics.unit, self.look(), &mut self.texts), &rows);
        let high = page.as_ref().map_or(0.0, |p| p.size.1);
        let mut room = self.room_in_the_middle(0.0);
        room.top = (y as f32).min(room.bottom - high);
        (room.at, room.lean, room.hangs) = (x as f32, 0.0, Some(self.metrics.monitor.y as f32));
        self.bar.open = None;
        self.open_panel(PanelKind::Menu, 0, room, page);
    }

    // -----------------------------------------------------------------------
    // For the preview picture.

    pub fn pretend_clock(&mut self, time: &str, turn: Option<(&str, f32)>) -> Area {
        self.settings.set(Number::ClockTime, 1);
        self.face.tell(&self.gfx, time.into(), status::desk_clock(1).1);
        self.face.pretend();
        if let Some((from, turn)) = turn {
            self.face.pretend_turn(&self.gfx, from, turn);
        }
        self.face.area()
    }

    pub fn draw_clock(&self, target: &Target) {
        self.face.draw(&mut self.gfx.frame(target, self.face.scale()), &self.tone());
    }
}

/// All screens together.
pub(super) fn desktop() -> Area {
    unsafe {
        Area {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN),
            y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            w: GetSystemMetrics(SM_CXVIRTUALSCREEN),
            h: GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}
