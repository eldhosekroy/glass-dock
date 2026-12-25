//! Months and dates. Only arithmetic, so that it can be tested.

/// Days since 1 January 1970, which was a Thursday.
pub fn days(year: i32, month: i32, day: i32) -> i64 {
    // Counting from March, the leap day comes last and every month fits a formula.
    let y = (year - (month <= 2) as i32) as i64;
    let m = ((month + 9) % 12) as i64;
    y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (m * 306 + 5) / 10 + day as i64 - 1 - 719_468
}

/// 0 = Monday, 6 = Sunday.
pub fn weekday(year: i32, month: i32, day: i32) -> usize {
    (days(year, month, day) + 3).rem_euclid(7) as usize
}

pub fn length(year: i32, month: i32) -> i32 {
    let (y, m) = shift(year, month, 1);
    (days(y, m, 1) - days(year, month, 1)) as i32
}

/// The month `by` months later.
pub fn shift(year: i32, month: i32, by: i32) -> (i32, i32) {
    let all = year * 12 + month - 1 + by;
    (all.div_euclid(12), all.rem_euclid(12) + 1)
}

/// The days of a month in rows of seven; 0 = an empty place. `first` is the day
/// that weeks start with, 0 = Monday.
pub fn grid(year: i32, month: i32, first: usize) -> Vec<[i32; 7]> {
    let start = (weekday(year, month, 1) + 7 - first) % 7;
    let count = length(year, month) as usize;
    let mut rows = vec![[0; 7]; (start + count).div_ceil(7)];
    for day in 0..count {
        rows[(start + day) / 7][(start + day) % 7] = day as i32 + 1;
    }
    rows
}

/// How long ago something was, in short.
pub fn ago(seconds: i64) -> String {
    match seconds {
        ..60 => "now".into(),
        60..3600 => format!("{}m ago", seconds / 60),
        3600..86_400 => format!("{}h ago", seconds / 3600),
        86_400..172_800 => "yesterday".into(),
        _ => format!("{} days ago", seconds / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekdays_are_right() {
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(weekday(2026, 12, 25), 4); // a Friday
        assert_eq!(weekday(2024, 2, 29), 3); // a Thursday
        assert_eq!(weekday(2000, 1, 1), 5); // a Saturday
    }

    #[test]
    fn months_have_the_right_length() {
        assert_eq!([length(2024, 2), length(2026, 2), length(1900, 2), length(2000, 2)], [29, 28, 28, 29]);
        assert_eq!((1..=12).map(|m| length(2026, m)).sum::<i32>(), 365);
        assert_eq!((shift(2026, 12, 1), shift(2026, 1, -1), shift(2026, 6, -18)), ((2027, 1), (2025, 12), (2024, 12)));
    }

    #[test]
    fn the_grid_starts_on_the_chosen_day() {
        let monday = grid(2026, 12, 0); // starts on a Tuesday
        assert_eq!(monday[0], [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(monday.last().unwrap(), &[28, 29, 30, 31, 0, 0, 0]);
        assert_eq!(grid(2026, 12, 6)[0], [0, 0, 1, 2, 3, 4, 5]);
        assert_eq!(grid(2027, 2, 0).len(), 4); // a month that fits exactly
    }

    #[test]
    fn times_are_short() {
        assert_eq!([ago(-5), ago(59), ago(60), ago(7300), ago(90_000), ago(300_000)].join(" "), "now now 1m ago 2h ago yesterday 3 days ago");
    }
}
