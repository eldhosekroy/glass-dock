//! The part of the dock that looks after the menu bar, the Start menu, the search
//! and the Trash.

use super::*;
use crate::bar::MENUS;
use crate::start::Wish;

/// How many apps the search shows.
const RESULTS: usize = 7;

impl Dock {
    // -----------------------------------------------------------------------
    // The menu bar.

    pub(super) fn update_bar(&mut self) {
        self.bar.set(&self.gfx, &self.status, &self.named.name, &self.settings);
        self.dirty = true;
    }

    /// Finds out which app the menu bar should show.
    pub(super) fn name_front(&mut self) {
        if self.post.is_none() {
            return;
        }
        let window = if apps::exists(self.front) && !apps::is_minimized(self.front) { self.front } else { 0 };
        let main = if window == 0 { 0 } else { apps::main_window(window) };
        let owner = |test: &dyn Fn(&App) -> bool| self.items.iter().find(|i| i.app().is_some_and(test));
        let mut front = Front::default();
        let item = if apps::is_desktop(window) {
            // Like the Finder, which is there when nothing else is.
            front.name = "File Explorer".into();
            owner(&|a| a.id.exe.to_lowercase().ends_with(r"\explorer.exe") || a.id.model.eq_ignore_ascii_case("Microsoft.Windows.Explorer"))
        } else {
            front.window = main;
            front.own = main == self.app.handle();
            front.console = matches!(apps::class_of(main).as_str(), "CASCADIA_HOSTING_WINDOW_CLASS" | "ConsoleWindowClass");
            let id = apps::id_of(main);
            owner(&|a| a.windows.contains(&main)).or_else(|| owner(&|a| id.as_ref().is_some_and(|id| a.id.owns(id))))
        };
        if let Some((item, app)) = item.and_then(|i| Some((i, i.app()?))) {
            (front.item, front.pinned, front.windows) = (item.number, app.pin.is_some(), app.windows.clone());
            if front.window != 0 {
                front.name = app.name.clone();
            }
        } else if front.window != 0 {
            front.name = apps::title(main);
        }
        let new = front.name != self.named.name;
        self.named = front;
        if new {
            self.update_bar();
        }
    }

    pub(super) fn on_bar(&mut self, event: Event) {
        match event {
            // Only the line at the edge of the screen is there.
            Event::Move(..) if self.bar.is_away() => {
                if self.bar_notices() && !std::mem::replace(&mut self.revealing, true) {
                    self.timer(TIMER_REVEAL, 160);
                }
                return;
            }
            Event::Move(_, x, y) => {
                self.stop_timer(TIMER_BAR);
                if !self.bar.point(Some((x, y))) {
                    return;
                }
                // With one menu open, the others open as the cursor reaches them.
                let (open, now) = (self.bar.open, self.bar.hover);
                if let (Some(open), Some(now)) = (open, now) {
                    if open != now && open.is_title() && now.is_title() {
                        self.open_part(now);
                    }
                }
            }
            Event::Leave(_) => {
                self.bar.point(None);
                if self.bar_hides() {
                    self.timer(TIMER_BAR, 700);
                }
            }
            _ if self.bar.is_away() => return,
            // Menus open when the button goes down, like on a Mac.
            Event::Down(_, button) => match self.bar.hover {
                Some(Part::Sound) if button == Button::Middle => {
                    if let Some(sound) = &self.sound {
                        sound.toggle_mute();
                    }
                }
                Some(part) if self.bar.open != Some(part) => self.open_part(part),
                _ => self.close_panel(),
            },
            Event::Wheel(_, turns) if self.bar.hover == Some(Part::Sound) => {
                if let Some(sound) = &self.sound {
                    sound.change(turns * 0.02);
                }
            }
            _ => {}
        }
        self.dirty = true;
    }

    fn open_part(&mut self, part: Part) {
        self.close_start(false);
        let kind = match part {
            Part::Tray => {
                self.close_panel();
                self.peeking = true;
                self.peeks = 0;
                self.point(None);
                self.aim();
                taskbar::peek();
                self.timer(TIMER_PEEK, 1500);
                return;
            }
            Part::Search => return self.open_search(),
            Part::Control => {
                if let Some(post) = self.post.clone() {
                    beside(move || post.send(Event::Brightness(system::brightness())));
                }
                self.fetch_radios(0);
                self.fetch_media();
                self.timer(TIMER_REFRESH, 1200);
                PanelKind::Control
            }
            Part::Clock => {
                self.inbox.month = 0;
                self.fetch_notes();
                self.timer(TIMER_REFRESH, 4000);
                PanelKind::Column
            }
            Part::Wifi => {
                self.fetch_radios(0);
                self.fetch_networks();
                PanelKind::Wifi
            }
            Part::Sound => PanelKind::Sound,
            _ => PanelKind::Menu,
        };
        self.controls.alone = part == Part::Wifi;
        let page = if kind == PanelKind::Menu {
            self.name_front(); // its windows may have changed
            let rows = menus::rows(part, &self.named, self.status.battery);
            pages::menu(Kit::new(&self.gfx, self.metrics.unit, self.look(), &mut self.texts), &rows)
        } else {
            self.live_page(kind)
        };
        self.bar.open = Some(part);
        self.open_panel(kind, 0, self.room_below(part), page);
    }

    /// The arrow keys go on to the next menu.
    pub(super) fn next_title(&mut self, forward: bool) {
        let all: Vec<Part> = [Part::Logo, Part::App].into_iter().chain((0..MENUS.len()).map(Part::Menu))
            .filter(|p| self.bar.place(*p).1 > self.bar.place(*p).0).collect();
        let Some(now) = all.iter().position(|p| Some(*p) == self.bar.open) else { return };
        let next = if forward { now + 1 } else { now + all.len() - 1 } % all.len();
        self.open_part(all[next]);
    }

    /// Where the panel of a part of the menu bar hangs.
    pub(super) fn room_below(&self, part: Part) -> Room {
        let (m, u) = (&self.metrics, self.metrics.unit);
        let bar = self.bar.area();
        let under = (bar.y + bar.h) as f32;
        let (l, r) = self.bar.place(part);
        let right = (m.monitor.x + m.monitor.w) as f32 - 9.0 * u;
        let (at, lean) = match part {
            _ if part.is_title() => (l, 0.0),
            Part::Control | Part::Clock => (right, 1.0),
            _ => ((l + r) / 2.0, 0.5),
        };
        if part == Part::Clock {
            let glass = self.layout().0;
            // Down to the edge of the screen, if the dock is not in the way.
            let free = m.monitor.x as f32 + glass.r < right - (pages::COLUMN + 20.0) * u;
            let bottom = if free { m.ground as f32 } else { m.ground as f32 - m.reserved() as f32 };
            return Room { left: m.monitor.x as f32, top: under, right, bottom, at, lean, hangs: Some(under) };
        }
        let top = under + if part.is_title() { 4.0 } else { 7.0 } * u;
        Room { left: m.monitor.x as f32 + 6.0 * u, top, right, bottom: m.ground as f32 - 8.0 * u, at, lean, hangs: Some(under) }
    }

    pub(super) fn room_in_the_middle(&self, down: f32) -> Room {
        let (m, u) = (&self.metrics, self.metrics.unit);
        let bar = self.bar.area();
        Room {
            left: m.monitor.x as f32 + 8.0 * u,
            top: m.monitor.y as f32 + m.monitor.h as f32 * down,
            right: (m.monitor.x + m.monitor.w) as f32 - 8.0 * u,
            bottom: (m.monitor.y + m.monitor.h) as f32 - 8.0 * u,
            at: m.monitor.x as f32 + m.monitor.w as f32 / 2.0,
            lean: 0.5,
            hangs: Some((bar.y + bar.h) as f32),
        }
    }

    pub(super) fn room_for_search(&self) -> Room {
        self.room_in_the_middle(0.21)
    }

    // -----------------------------------------------------------------------
    // The search.

    fn open_search(&mut self) {
        self.query.clear();
        self.list_apps();
        let page = self.live_page(PanelKind::Search);
        self.bar.open = Some(Part::Search);
        self.open_panel(PanelKind::Search, 0, self.room_for_search(), page);
    }

    pub(super) fn results(&self) -> Vec<(usize, String, Option<Picture>)> {
        let all = self.start.find(&self.query);
        all.into_iter().take(RESULTS).map(|i| {
            let entry = &self.start.entries[i];
            (i, entry.pin.name.clone(), entry.icon.clone())
        }).collect()
    }

    pub(super) fn write_query(&mut self, letter: char) {
        if self.panel_kind() != Some(PanelKind::Search) {
            return;
        }
        match letter {
            '\u{8}' => {
                self.query.pop();
            }
            '\u{7f}' => self.query.clear(),
            c if c.is_control() || (c == ' ' && self.query.is_empty()) || self.query.chars().count() > 60 => return,
            c => self.query.push(c),
        }
        self.refresh_panel();
    }

    /// Lets Explorer look for files.
    fn find_files(&mut self, what: &str) {
        // Everything that could end the address or mean something in it is written
        // as a number.
        let coded: String = what.trim().bytes().map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        }).collect();
        beside(move || {
            apps::open(&format!("search-ms:query={coded}"));
        });
    }

    // -----------------------------------------------------------------------
    // The Start menu.

    pub(super) fn toggle_start(&mut self) {
        if self.start.is_open() {
            self.close_start(true);
            return;
        }
        if self.peeking {
            return;
        }
        self.close_panel();
        self.list_apps(); // something may have been installed
        self.fetch_files();
        if self.start.user.0.is_empty() {
            self.fetch_user();
        }
        if let (Some(area), Some(post)) = (self.start.open(), self.post.clone()) {
            self.photos += 1;
            self.start_photo = self.photos;
            let (id, blur) = (self.photos, 13.0 * self.metrics.unit);
            // The dock may reach into the picture with large icons and names.
            let without = [self.handles.panel, self.handles.show].map(|w| w.0 as isize);
            beside(move || post.send(Event::Photo(id, scene::capture(area, blur, &without))));
        }
        self.wave_on.to = 0.0;
        self.aim();
    }

    /// `back` = the keyboard goes back to the app from before.
    pub(super) fn close_start(&mut self, back: bool) {
        if !self.start.is_open() {
            return;
        }
        self.start.close();
        if back {
            self.give_back_keyboard();
        }
        self.aim();
        if self.hides() {
            self.timer(TIMER_LEAVE, 500);
        }
        self.dirty = true;
    }

    /// Puts the dock above the shadow of the Start menu.
    pub(super) fn raise(&self) {
        for window in [self.handles.touch, self.handles.show] {
            unsafe {
                let _ = SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    pub(super) fn on_start(&mut self, event: Event) {
        let wish = match event {
            Event::Move(_, x, y) => {
                self.start.point(Some((x, y)));
                None
            }
            Event::Leave(_) => {
                // A menu at the cursor does not take the light from its app.
                if self.panel.is_none() {
                    self.start.point(None);
                }
                None
            }
            Event::Down(..) => {
                // The first click beside an open menu only closes the menu.
                self.start.quiet = self.panel.is_some() || self.leaving.as_ref().is_some_and(Panel::is_menu);
                self.close_panel();
                self.start.down();
                None
            }
            Event::Up(_, button) => self.start.up(button),
            Event::Wheel(_, turns) => {
                self.start.wheel(turns);
                None
            }
            Event::Key(_, key) => self.start.key(VIRTUAL_KEY(key)),
            Event::Char(_, letter) => {
                self.start.write(letter);
                None
            }
            // Its own menu may have the keyboard for a while.
            Event::StartInactive(to) if to != 0 && !self.handles.visible().contains(&to) => {
                self.close_start(false);
                None
            }
            _ => None,
        };
        match wish {
            Some(Wish::Do(Action::FindFiles)) => {
                let query = self.start.query.clone();
                self.close_start(false);
                self.find_files(&query);
            }
            Some(Wish::Do(action)) => self.act(action),
            Some(Wish::Menu(i)) => self.open_entry_menu(i),
            Some(Wish::Close) => self.close_start(true),
            None => {}
        }
        self.dirty = true;
    }

    /// The item on the dock for an app of the Start menu.
    fn item_of(&self, entry: usize) -> Option<u32> {
        let pin = &self.start.entries.get(entry)?.pin;
        self.items.iter().find(|i| i.app().is_some_and(|a| pin.id.owns(&a.id))).map(|i| i.number)
    }

    fn open_entry(&mut self, entry: usize) {
        let Some(pin) = self.start.entries.get(entry).map(|e| e.pin.clone()) else { return };
        let item = self.item_of(entry);
        let window = item.and_then(|n| self.item(n)?.app()?.windows.first().copied());
        self.close_start(false);
        match (window, item) {
            (Some(window), _) => apps::show(window),
            (_, Some(number)) => self.launch(number), // it hops on the dock
            _ => start::open(&pin),
        }
    }

    fn open_entry_menu(&mut self, entry: usize) {
        let kept = self.item_of(entry).and_then(|n| Some((n, self.items.iter().find(|i| i.number == n)?.pinned())));
        let place = self.start.pinned.iter().position(|i| *i == entry);
        let mut rows = vec![Row::Item("Open".into(), Action::Launch(entry)), Row::Line];
        if place.is_some_and(|p| p > 0) {
            rows.push(Row::Item("Move to Front".into(), Action::First(entry)));
        }
        rows.push(Row::Item(if place.is_some() { "Unpin from Start" } else { "Pin to Start" }.into(), Action::PinStart(entry)));
        rows.push(match kept {
            Some((number, true)) => Row::Item("Remove from Dock".into(), Action::Unpin(number)),
            _ => Row::Item("Keep in Dock".into(), Action::Keep(entry)),
        });
        let page = pages::menu(Kit::new(&self.gfx, self.metrics.unit, self.look(), &mut self.texts), &rows);
        let mut at = windows::Win32::Foundation::POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut at);
        }
        let mut room = self.room_in_the_middle(0.0);
        (room.top, room.at, room.lean, room.hangs) = (at.y as f32, at.x as f32, 0.0, Some(self.metrics.monitor.y as f32));
        self.open_panel(PanelKind::Menu, 0, room, page);
    }

    /// The menu of a button at the bottom, above that button.
    fn open_foot_menu(&mut self, button: Action, rows: &[Row]) {
        let Some(place) = self.start.place_of(button) else { return };
        let page = pages::menu(Kit::new(&self.gfx, self.metrics.unit, self.look(), &mut self.texts), rows);
        let mut room = self.room_in_the_middle(0.0);
        (room.top, room.bottom, room.at, room.hangs) = (self.metrics.monitor.y as f32, place.t - 6.0 * self.metrics.unit, place.cx(), None);
        self.open_panel(PanelKind::Menu, 0, room, page);
    }

    /// Shows what is pinned to the Start menu.
    pub(super) fn pin_start(&mut self) {
        if !self.side {
            self.start.set_pins(self.settings.start.as_deref(), &self.settings.pins);
            self.dirty = true;
        }
    }

    /// Takes over another choice of the user: `first` moves the app to the front.
    fn change_start(&mut self, entry: usize, first: bool) {
        let Some(pin) = self.start.entries.get(entry).map(|e| e.pin.clone()) else { return };
        let shown = || self.start.pinned.iter().map(|i| self.start.entries[*i].pin.clone()).collect();
        let mut pins: Vec<Pin> = self.settings.start.clone().unwrap_or_else(shown);
        let was = self.start.pinned.contains(&entry);
        pins.retain(|p| p.id != pin.id && !pin.id.owns(&p.id));
        match (first, was) {
            (true, _) => pins.insert(0, pin),
            (false, false) => pins.push(pin),
            (false, true) => {}
        }
        self.settings.start = Some(pins);
        self.save();
        self.pin_start();
    }

    /// Looks for the files opened lately, or forgets them.
    pub(super) fn fetch_files(&mut self) {
        let Some(post) = self.home.clone() else { return };
        if !self.settings.is(Switch::Recent) {
            if !self.side && !self.start.files.is_empty() {
                self.start.files.clear();
                self.start.renew();
            }
            return;
        }
        let side = self.start.icon_side();
        let known: Vec<String> = self.start.files.iter().filter(|f| f.icon.is_some()).map(|f| f.recent.path.clone()).collect();
        beside(move || {
            let files = user::recent(start::RECENT).into_iter().map(|r| {
                let new = !known.contains(&r.path);
                let icon = new.then(|| icons::load(&r.path).ok()).flatten().map(|i| icons::shrink(i, side));
                (r, icon)
            });
            post.send(Event::Files(files.collect()));
        });
    }

    pub(super) fn set_files(&mut self, files: Vec<(user::Recent, Option<Icon>)>) {
        if self.settings.is(Switch::Recent) {
            let old = std::mem::take(&mut self.start.files);
            self.start.files = files.into_iter().map(|(recent, icon)| {
                let known = || old.iter().find(|f| f.recent.path == recent.path)?.icon.clone();
                let icon = icon.and_then(|i| self.gfx.picture(i.size, i.size, &i.px, true).ok()).or_else(known);
                start::File { recent, icon }
            }).collect();
            self.start.renew();
            self.dirty = true;
        }
    }

    pub(super) fn fetch_user(&self) {
        let Some(post) = self.home.clone() else { return };
        let side = (28.0 * self.metrics.unit).round() as u32;
        beside(move || post.send(Event::User(user::name(), user::picture(side))));
    }

    /// Puts an app of the Start menu on the dock for good.
    fn keep(&mut self, entry: usize) {
        if let Some(number) = self.item_of(entry) {
            self.pin(number);
            return;
        }
        let Some(pin) = self.start.entries.get(entry).map(|e| e.pin.clone()) else { return };
        self.next += 1;
        let app = App { id: pin.id.clone(), name: pin.name.clone(), pin: Some(pin), windows: Vec::new() };
        let at = self.divider();
        self.items.insert(at, Item::new(self.next, Kind::App(app), false));
        self.fetch(self.next, None);
        self.make_pictures();
        self.save_pins();
        self.sync();
    }

    /// Asks Windows which apps there are.
    pub(super) fn list_apps(&self) {
        let Some(post) = self.home.clone() else { return };
        beside(move || post.send(Event::Apps(apps::installed())));
    }

    pub(super) fn set_apps(&mut self, all: Vec<Pin>) {
        if self.start.set_apps(all) {
            self.pin_start();
            self.load_app_icons();
            self.refresh_panel();
            self.app.touch();
        }
    }

    pub(super) fn load_app_icons(&self) {
        let Some(post) = self.post.clone() else { return };
        let (missing, list) = (self.start.missing(), self.start.list);
        let (side, tiles) = (self.start.icon_side(), self.settings.is(Switch::Tiles));
        // The pictures the user chose for apps on the dock are used here too.
        let missing: Vec<_> = missing.into_iter().map(|(i, places)| {
            let id = &self.start.entries[i].pin.id;
            let on_dock = self.items.iter().filter_map(Item::app).find(|a| id.owns(&a.id)).map_or(id, |a| &a.id);
            (i, places, Some(pictures::of_app(on_dock)).filter(|p| self.own_apps.contains(p)))
        }).collect();
        beside(move || {
            unsafe {
                // It is only for later, so everything else goes first.
                use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
            }
            for (i, places, own) in missing {
                let own = own.and_then(|p| pictures::read(&p).ok());
                if let Some(icon) = own.or_else(|| places.iter().find_map(|p| icons::load(p).ok())) {
                    let icon = if tiles { icons::tile(&icon) } else { icon };
                    post.send(Event::AppIcon(list, i, icons::shrink(icon, side)));
                }
            }
            post.send(Event::AppsDone);
        });
    }

    // -----------------------------------------------------------------------
    // The Trash, and what the menus do.

    pub(super) fn look_at_trash(&self) {
        let Some(post) = self.post.clone() else { return };
        beside(move || post.send(Event::Trash(system::trash_full())));
    }

    pub(super) fn act_top(&mut self, action: Action) {
        self.close_panel();
        match action {
            Action::Press(keys) => {
                let front = self.front;
                beside(move || {
                    let windows = keys.first() == Some(&VK_LWIN);
                    // The app gets the keyboard back first. If another one has it
                    // by then, nothing is pressed.
                    for _ in 0..40 {
                        std::thread::sleep(std::time::Duration::from_millis(15));
                        let now = unsafe { GetForegroundWindow() }.0 as isize;
                        if now == front || (windows && now != 0) {
                            std::thread::sleep(std::time::Duration::from_millis(30));
                            taskbar::press(keys);
                            return;
                        }
                    }
                });
            }
            Action::Minimize(window) => match self.named.item {
                0 => apps::minimize(window),
                number => self.minimize(number, window),
            },
            Action::Zoom(window) => apps::zoom(window),
            Action::HideApp(number) => {
                for window in self.item(number).and_then(|i| i.app()).map(|a| a.windows.clone()).unwrap_or_default() {
                    apps::minimize(window);
                }
            }
            Action::HideOthers(number) => {
                for app in self.items.iter().filter(|i| i.number != number).filter_map(Item::app) {
                    app.windows.iter().for_each(|w| apps::minimize(*w));
                }
            }
            Action::Sleep => system::sleep(self.handles.hub),
            Action::Ask(what) => {
                let page = pages::ask(Kit::new(&self.gfx, self.metrics.unit, self.look(), &mut self.texts), what);
                self.open_panel(PanelKind::Ask, 0, self.room_in_the_middle(0.3), page);
            }
            Action::Do(what) => system::power(what),
            Action::Launch(i) => self.open_entry(i),
            Action::Keep(i) => self.keep(i),
            Action::PinStart(i) => self.change_start(i, false),
            Action::First(i) => self.change_start(i, true),
            Action::OpenRecent(i) => {
                let Some(path) = self.start.files.get(i).map(|f| f.recent.path.clone()) else { return };
                self.close_start(false);
                beside(move || {
                    apps::open(&path);
                });
            }
            Action::Account => {
                let rows = [
                    Row::Item("Account Settings…".into(), Action::Uri("ms-settings:yourinfo")),
                    Row::Line,
                    Row::Item("Lock".into(), Action::Lock),
                    Row::Item("Sign Out…".into(), Action::Ask(system::Power::LogOut)),
                ];
                self.open_foot_menu(action, &rows);
            }
            Action::PowerMenu => {
                let rows = [
                    Row::Item("Sleep".into(), Action::Sleep),
                    Row::Item("Shut Down…".into(), Action::Ask(system::Power::ShutDown)),
                    Row::Item("Restart…".into(), Action::Ask(system::Power::Restart)),
                ];
                self.open_foot_menu(action, &rows);
            }
            Action::FindFiles => {
                let query = self.query.clone();
                self.find_files(&query);
            }
            Action::OpenTrash => beside(|| {
                apps::open("shell:RecycleBinFolder");
            }),
            Action::EmptyTrash => beside(system::empty_trash),
            _ => {}
        }
    }
}
