fn main() { unsafe { println!("{:?}", windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow()); } }
