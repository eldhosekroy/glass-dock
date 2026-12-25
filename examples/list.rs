//! Prints the pinned and open apps the dock would show.
use glass_dock::apps::*;
fn main() {
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED); }
    let pins = taskbar_pins();
    for p in &pins {
        let icon = p.places().iter().find_map(|at| glass_dock::icons::load(at).ok().map(|i| (i.size, at.clone())));
        println!("PIN {:<22} model={} exe={} link={} icon={:?}", p.name, p.id.model, p.id.exe, !p.link.is_empty(), icon.map(|i| i.0));
    }
    let t = std::time::Instant::now();
    let mut w = Windows::default();
    let all = w.list();
    let first = t.elapsed();
    let t = std::time::Instant::now();
    w.list();
    println!("listing took {first:?}, then {:?}", t.elapsed());
    for win in all {
        let pin = pins.iter().find(|p| p.id.owns(&win.id)).map(|p| p.name.as_str()).unwrap_or("-");
        println!("WIN {:<24} model={} exe={} pin={pin} icon={:?}", name_of(&win.id, Some(win.handle)), win.id.model, win.id.exe, win.id.places().iter().find_map(|p| glass_dock::icons::load(p).ok()).map(|i| i.size));
    }
}
