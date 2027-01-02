//! The docks of all screens. Each has its own windows and looks after itself. This
//! brings them the events, and lets them know what was changed on another screen.

use super::*;
use crate::work::Sender;

/// Makes the windows for a dock on another screen, or takes them away again.
pub trait Maker {
    fn make(&self, on: Area) -> Result<Handles>;
    fn remove(&self, windows: &Handles);
}

pub struct Docks {
    /// The one on the main screen comes first. It is always there.
    all: Vec<Dock>,
    sender: Sender,
    maker: Box<dyn Maker>,
}

impl Docks {
    pub fn new(main: Dock, sender: Sender, maker: Box<dyn Maker>) -> Docks {
        Docks { all: vec![main], sender, maker }
    }

    pub fn start(&mut self) {
        // The dock of the main screen starts first, as it hides the taskbars.
        self.all[0].screen = screens::all().first().copied();
        taskbar::hide_everywhere(self.main().settings.is(Switch::Screens));
        self.all[0].start();
        self.all[0].fetch_all();
        self.look_at_screens(false);
        self.settle();
    }

    /// The one on the main screen.
    pub fn main(&self) -> &Dock {
        &self.all[0]
    }

    /// Windows or its graphics driver let the docks down. They have to start again.
    pub fn broken(&self) -> bool {
        self.all.iter().any(|d| d.broken)
    }

    pub fn quit(&self) -> bool {
        self.all.iter().any(|d| d.quit)
    }

    /// Passes on an event to the dock that it is for.
    pub fn handle(&mut self, key: Key, event: Event) {
        if let Event::Down(..) = event {
            // A click on one screen closes what is open on the others.
            self.all.iter_mut().filter(|d| d.key != key).for_each(Dock::rest);
        }
        let copies: Vec<Event> = self.all.iter().skip(1).map_while(|_| event.for_all()).collect();
        if event.for_all().is_some() {
            self.all[0].handle(event);
            for (dock, copy) in self.all.iter_mut().skip(1).zip(copies) {
                dock.handle(copy);
            }
        } else if let Some(dock) = self.all.iter_mut().find(|d| d.key == key) {
            dock.handle(event); // one of a screen that is gone is for nobody
        }
        self.settle();
    }

    /// Lets each dock know what the others have done.
    fn settle(&mut self) {
        // What one of them tells can lead to more.
        while let Some((i, news)) = self.all.iter_mut().enumerate().find_map(|(i, d)| Some((i, d.news.pop()?))) {
            match news {
                News::Settings => {
                    self.all[i].news.retain(|n| *n != News::Settings);
                    let new = self.all[i].settings.clone();
                    self.all.iter_mut().enumerate().filter(|(other, _)| *other != i).for_each(|(_, d)| d.follow(&new));
                }
                News::WinKey => self.toggle_start(),
                News::Screens => self.look_at_screens(true),
            }
        }
        if let [main, others @ ..] = &mut self.all[..] {
            others.iter_mut().for_each(|d| d.mirror(main));
        }
    }

    /// Opens the Start menu on the screen with the cursor, or closes it wherever it is.
    fn toggle_start(&mut self) {
        if let Some(open) = self.all.iter_mut().find(|d| d.start.is_open()) {
            return open.toggle_start();
        }
        let mut at = windows::Win32::Foundation::POINT::default();
        let _ = unsafe { GetCursorPos(&mut at) };
        let i = nearest(self.all.iter().map(|d| d.metrics.monitor), at.x, at.y);
        self.all.iter_mut().enumerate().filter(|(other, _)| *other != i).for_each(|(_, d)| d.rest());
        self.all[i].toggle_start();
    }

    /// Finds out which screens there are, and gives each of them a dock. With `anew`,
    /// those that stay are put in their place again too.
    fn look_at_screens(&mut self, anew: bool) {
        let mut screens = screens::all();
        if screens.is_empty() {
            self.all[0].timer(TIMER_SCREENS, 1000); // in the middle of a change
            return;
        }
        let many = screens.len() > 1;
        let everywhere = self.main().settings.is(Switch::Screens);
        if !everywhere {
            screens.truncate(1);
        }
        taskbar::hide_everywhere(everywhere);
        while self.all.len() > screens.len().max(1) {
            if let Some(dock) = self.all.pop() {
                let windows = dock.handles;
                drop(dock); // gives the space back, for which it needs its windows
                self.maker.remove(&windows);
            }
        }
        for (dock, screen) in self.all.iter_mut().zip(&screens) {
            dock.go_to(*screen, anew);
        }
        for screen in &screens[self.all.len()..] {
            // Without windows for it, this screen has no dock. The others stay.
            let Ok(windows) = self.maker.make(screen.area) else { break };
            let key = windows.hub.0 as Key;
            let post = self.main().post.is_some().then(|| Post::new(self.sender.clone(), key, windows.hub));
            let mut dock = Dock::beside(self.main(), windows, post, key);
            dock.screen = Some(*screen);
            dock.start();
            self.all.push(dock);
        }
        // All of them show the same small icons, so those fit the sharpest screen.
        let sharpest = screens.iter().map(|s| s.unit).fold(0.0, f32::max);
        for (i, dock) in self.all.iter_mut().enumerate() {
            let before = std::mem::replace(&mut dock.start.sharpest, sharpest);
            if i == 0 && before > 0.0 && sharpest > before {
                dock.start.forget_icons();
                dock.load_app_icons();
            }
        }
        if self.all[0].many != many {
            self.all[0].many = many;
            self.all[0].app.touch();
        }
    }

    /// Whether something still moves on any screen.
    pub fn moving(&self) -> bool {
        self.all.iter().any(Dock::moving)
    }

    /// One image on every screen where something moves, `dt` seconds after the last.
    pub fn frame(&mut self, dt: f32) {
        // Waiting for the last one is enough, as all of them appear together.
        let last = self.all.iter().rposition(Dock::moving);
        for (i, dock) in self.all.iter_mut().enumerate().filter(|(_, d)| d.moving()) {
            dock.frame(dt, Some(i) == last);
        }
        self.settle();
    }
}

/// Which of these screens has this place, or is closest to it.
fn nearest(all: impl Iterator<Item = Area>, x: i32, y: i32) -> usize {
    all.enumerate().min_by_key(|(_, a)| a.distance(x, y)).map_or(0, |(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct NoWindows(Rc<Cell<isize>>);

    impl Maker for NoWindows {
        /// Only the number is made up, so that the docks can be told apart.
        fn make(&self, _: Area) -> Result<Handles> {
            self.0.set(self.0.get() + 1);
            Ok(Handles { hub: HWND(self.0.get() as _), ..no_windows() })
        }
        fn remove(&self, _: &Handles) {
            self.0.set(self.0.get() + 100);
        }
    }

    fn no_windows() -> Handles {
        let none = HWND::default;
        Handles { hub: none(), show: none(), touch: none(), panel: none(), bar: none(), start: none(), clock: none(), app: none() }
    }

    fn pin(name: &str) -> Pin {
        Pin { name: name.into(), id: AppId { model: format!("Test.{name}"), exe: String::new() }, link: String::new() }
    }

    /// Two docks side by side that are connected to nothing.
    fn two(pins: &[&str]) -> Docks {
        let mut settings = Settings::default();
        settings.pins = pins.iter().map(|n| pin(n)).collect();
        let main = Dock::new(no_windows(), None, settings).unwrap();
        let (sender, _) = std::sync::mpsc::channel();
        let mut docks = Docks::new(main, sender, Box::new(NoWindows(Rc::new(Cell::new(0)))));
        let side = Dock::beside(docks.main(), no_windows(), None, 7);
        docks.all.push(side);
        for (i, dock) in docks.all.iter_mut().enumerate() {
            let monitor = Area { x: i as i32 * 1920, y: i as i32 * -200, w: 1920, h: 1080 };
            let m = Metrics::new(1.0 + i as f32 * 0.5, monitor, monitor.y + monitor.h, &dock.settings);
            dock.fit(m);
        }
        docks
    }

    fn names(dock: &Dock) -> Vec<String> {
        dock.items.iter().filter(|i| i.pinned() && !i.leaving()).filter_map(|i| Some(i.app()?.name.clone())).collect()
    }

    fn number(dock: &Dock, name: &str) -> u32 {
        dock.items.iter().find(|i| i.app().is_some_and(|a| a.name == name)).unwrap().number
    }

    #[test]
    fn what_is_changed_on_one_screen_changes_on_the_others() {
        let mut docks = two(&["A", "B", "C"]);
        // The order, on the other screen.
        let b = number(&docks.all[1], "B");
        docks.all[1].shift(b, -1);
        docks.settle();
        assert_eq!(names(&docks.all[0]), ["B", "A", "C"]);
        assert!(docks.all[0].moving());
        // One less, on the main screen.
        let a = number(&docks.all[0], "A");
        docks.all[0].unpin(a);
        docks.settle();
        assert_eq!(names(&docks.all[1]), ["B", "C"]);
        // A switch, and with it the Trash. The start and the lines stay where they
        // belong.
        assert!(!docks.all[1].settings.is(Switch::Trash));
        docks.all[0].flip(Switch::Trash);
        docks.settle();
        for dock in &docks.all {
            assert!(matches!(dock.items[0].kind, Kind::Start));
            let order: Vec<_> = dock.items.iter().filter_map(|i| Some(match i.kind { Kind::Divider => 1, Kind::Tail => 2, Kind::Trash => 3, _ => return None })).collect();
            assert_eq!(order, [1, 2, 3]);
        }
        // A setting.
        docks.all[0].change(Number::Gap, 9);
        docks.all[0].changed(Number::Gap);
        docks.settle();
        assert_eq!(docks.all[1].settings.get(Number::Gap), 9);
        assert!(docks.all.iter().all(|d| d.news.is_empty()));
    }

    #[test]
    fn the_icons_come_from_the_main_screen() {
        let mut docks = two(&["A", "B"]);
        let icon = Icon { size: 2, px: vec![255; 16] };
        let a = number(&docks.all[0], "A");
        docks.handle(0, Event::Icon(a, Some(icon), None));
        let has = |dock: &Dock, name: &str| dock.items.iter().any(|i| i.icon.is_some() && i.app().is_some_and(|a| a.name == name));
        assert!(has(&docks.all[1], "A"));
        assert!(!has(&docks.all[1], "B"));
        // An app that only the other screen has found so far waits for its icon.
        let window = Window { handle: 99, id: AppId { model: "Test.New".into(), exe: String::new() } };
        docks.all[1].apply(vec![window.clone()]);
        docks.settle();
        docks.all[0].apply(vec![window]);
        let new = docks.all[0].items.iter().find(|i| i.app().is_some_and(|a| a.windows == [99])).unwrap().number;
        docks.handle(0, Event::Icon(new, Some(Icon { size: 2, px: vec![9; 16] }), Some("New".into())));
        assert!(has(&docks.all[1], "New"));
    }

    #[test]
    fn events_go_to_the_right_dock() {
        let mut docks = two(&["A"]);
        // The middle of the dock on the second screen, which lies higher.
        let on = docks.all[1].metrics.surface();
        let (x, y) = docks.all[1].middle_of(number(&docks.all[1], "A")).unwrap();
        docks.handle(7, Event::Move(From::Dock, on.x + x as i32, on.y + y as i32));
        assert!(docks.all[0].hover.is_none());
        assert!(matches!(docks.all[1].hover, Some(Spot::Item(_))));
        // One for a screen that was just unplugged.
        docks.handle(12345, Event::Move(From::Dock, 0, 0));
        // And one for all.
        let full = !docks.all[0].full;
        docks.handle(0, Event::Trash(full));
        assert!(docks.all.iter().all(|d| d.full == full));
    }

    #[test]
    fn the_start_menu_opens_where_the_cursor_is() {
        let all = [Area { x: 0, y: 0, w: 1920, h: 1080 }, Area { x: -1280, y: 300, w: 1280, h: 1024 }, Area { x: 0, y: -1440, w: 2560, h: 1440 }];
        for (x, y, which) in [(5, 5, 0), (-1, 900, 1), (100, -1, 2), (1919, 1079, 0), (-600, 290, 1), (5000, 700, 0)] {
            assert_eq!(nearest(all.into_iter(), x, y), which, "{x}, {y}");
        }
    }
}
