//! Which Windows this is. Windows 10 has older fonts, windows with square corners
//! and other shortcuts, and it gives away the Windows key in another way.

use crate::registry;
use std::sync::OnceLock;

/// The first build that is called Windows 11.
const ELEVEN: u32 = 22_000;

static TEN: OnceLock<bool> = OnceLock::new();
static BUILD: OnceLock<String> = OnceLock::new();

/// The number of this version of Windows, for example "26200".
pub fn build() -> &'static str {
    BUILD.get_or_init(|| registry::read_shared_text(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").unwrap_or_default())
}

/// Whether this is Windows 10.
pub fn is_ten() -> bool {
    *TEN.get_or_init(|| {
        let asked = crate::TRIAL && std::env::var_os("GLASSDOCK_TEN").is_some();
        asked || is_before_eleven(build())
    })
}

/// Behaves as on Windows 10 from now on, to see and test that on Windows 11. Only
/// works before anything asked.
pub fn pretend_ten() {
    let _ = TEN.set(true);
}

fn is_before_eleven(build: &str) -> bool {
    build.trim().parse::<u32>().is_ok_and(|b| b < ELEVEN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_are_told_apart() {
        for ten in ["17763", "19045", "19045 "] {
            assert!(is_before_eleven(ten));
        }
        for other in ["22000", "26200", "", "?"] {
            assert!(!is_before_eleven(other));
        }
    }
}
