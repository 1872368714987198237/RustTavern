//! Time the way the legacy time macros print it (moment.js formats), and the
//! humanised durations they use.
//!
//! Names are English and the clock is 24-hour: the legacy frontend followed
//! the browser's language for `LL`, `LT` and `dddd`; the interface language
//! is not known until the new frontend sets it.

use chrono::{Datelike, NaiveDateTime, Timelike};

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September",
    "October", "November", "December",
];
const MONTHS_SHORT: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const WEEKDAYS_SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// Formats `now` with a moment.js pattern (`YYYY-MM-DD`, `HH:mm`, `LLLL`, …).
pub fn format_moment(now: &NaiveDateTime, pattern: &str) -> String {
    // The locale keys the legacy macros used, resolved first.
    match pattern {
        "LT" => return two(now.hour()) + ":" + &two(now.minute()),
        "L" => return format!("{}/{}/{}", two(now.month()), two(now.day()), now.year()),
        "LL" => return format!("{} {}, {}", MONTHS[now.month0() as usize], now.day(), now.year()),
        "LLL" => return format!("{} {}, {} {}:{}", MONTHS[now.month0() as usize], now.day(), now.year(), two(now.hour()), two(now.minute())),
        "LLLL" => {
            return format!(
                "{}, {} {}, {} {}:{}",
                WEEKDAYS[now.weekday().num_days_from_monday() as usize],
                MONTHS[now.month0() as usize],
                now.day(),
                now.year(),
                two(now.hour()),
                two(now.minute())
            );
        }
        _ => {}
    }

    // `LT` inside a longer pattern: keep it from being read as `L` then `T`.
    let time = two(now.hour()) + ":" + &two(now.minute());
    let pattern = pattern.replace("LT", &time);

    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::with_capacity(pattern.len());
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '[' {
            let end = chars[index + 1..].iter().position(|&c| c == ']').map(|at| index + 1 + at).unwrap_or(chars.len());
            out.extend(&chars[index + 1..end]);
            index = (end + 1).min(chars.len());
            continue;
        }
        if !ch.is_ascii_alphabetic() {
            out.push(ch);
            index += 1;
            continue;
        }
        let run = chars[index..].iter().take_while(|&&c| c == ch).count();
        out.push_str(&token(now, ch, run, &chars[index + run..]));
        // `Do` and `do` are one token each: the `o` is consumed with the `D`.
        let extra = usize::from((ch == 'd' || ch == 'D') && run == 1 && chars.get(index + run) == Some(&'o'));
        index += run + extra;
    }
    out
}

fn token(now: &NaiveDateTime, ch: char, run: usize, next: &[char]) -> String {
    let hour12 = match now.hour12().1 {
        0 => 12,
        hour => hour,
    };
    match (ch, run) {
        ('Y', 2) => two(now.year().rem_euclid(100) as u32),
        ('Y', n) if n >= 3 => pad_year(now.year(), n),
        ('M', 1) => now.month().to_string(),
        ('M', 2) => two(now.month()),
        ('M', 3) => MONTHS_SHORT[now.month0() as usize].to_string(),
        ('M', _) => MONTHS[now.month0() as usize].to_string(),
        // `Do` is the day with its ordinal, `do` the weekday's (1-based, as moment prints it).
        ('D', 1) if next.first() == Some(&'o') => ordinal(now.day()),
        ('D', 1) => now.day().to_string(),
        ('D', _) => two(now.day()),
        ('d', 1) if next.first() == Some(&'o') => ordinal(now.weekday().num_days_from_sunday() + 1),
        ('d', 1) => now.weekday().num_days_from_sunday().to_string(),
        ('d', 2) | ('d', 3) => WEEKDAYS_SHORT[now.weekday().num_days_from_monday() as usize].to_string(),
        ('d', _) => WEEKDAYS[now.weekday().num_days_from_monday() as usize].to_string(),
        ('H', 1) => now.hour().to_string(),
        ('H', _) => two(now.hour()),
        ('h', 1) => hour12.to_string(),
        ('h', _) => two(hour12),
        ('m', 1) => now.minute().to_string(),
        ('m', _) => two(now.minute()),
        ('s', 1) => now.second().to_string(),
        ('s', _) => two(now.second()),
        ('A', _) => if now.hour() < 12 { "AM" } else { "PM" }.to_string(),
        ('a', _) => if now.hour() < 12 { "am" } else { "pm" }.to_string(),
        ('S', _) => {
            let fraction = now.nanosecond() / 1_000_000;
            match run {
                1 => (fraction / 100).to_string(),
                2 => two(fraction / 10),
                _ => three(fraction),
            }
        }
        ('X', _) => now.and_utc().timestamp().to_string(),
        ('x', _) => format!("{}000", now.and_utc().timestamp()),
        // Not a token moment knows: printed as it is.
        (_, n) => std::iter::repeat_n(ch, n).collect(),
    }
}

fn pad_year(year: i32, width: usize) -> String {
    let digits = year.rem_euclid(10_i32.pow(width.min(9) as u32)).to_string();
    format!("{digits:0>width$}")
}

fn ordinal(day: u32) -> String {
    let suffix = match day % 10 {
        1 if day % 100 != 11 => "st",
        2 if day % 100 != 12 => "nd",
        3 if day % 100 != 13 => "rd",
        _ => "th",
    };
    format!("{day}{suffix}")
}

fn two(value: u32) -> String {
    format!("{value:02}")
}

fn three(value: u32) -> String {
    format!("{value:03}")
}

/// `moment.duration(…).humanize()` in English: "a few seconds", "3 minutes",
/// "an hour", "2 days", "5 months", "a year".
pub fn humanize_duration(seconds: f64) -> String {
    let seconds = seconds.abs();
    let minutes = seconds / 60.0;
    let hours = minutes / 60.0;
    let days = hours / 24.0;
    let months = days / 30.436875;
    let years = months / 12.0;
    if seconds < 45.0 {
        "a few seconds".to_string()
    } else if seconds < 90.0 {
        "a minute".to_string()
    } else if minutes < 45.0 {
        format!("{} minutes", minutes.round())
    } else if minutes < 90.0 {
        "an hour".to_string()
    } else if hours < 22.0 {
        format!("{} hours", hours.round())
    } else if hours < 36.0 {
        "a day".to_string()
    } else if days < 25.0 {
        format!("{} days", days.round())
    } else if days < 45.0 {
        "a month".to_string()
    } else if days < 320.0 {
        format!("{} months", months.round())
    } else if days < 548.0 {
        "a year".to_string()
    } else {
        format!("{} years", years.round())
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn sample() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2025, 9, 4)
            .unwrap()
            .and_hms_opt(15, 5, 9)
            .unwrap()
    }

    #[test]
    fn the_locale_keys_the_macros_use() {
        let now = sample();
        assert_eq!(format_moment(&now, "LT"), "15:05");
        assert_eq!(format_moment(&now, "L"), "09/04/2025");
        assert_eq!(format_moment(&now, "LL"), "September 4, 2025");
        assert_eq!(format_moment(&now, "LLLL"), "Thursday, September 4, 2025 15:05");
        assert_eq!(format_moment(&now, "dddd"), "Thursday");
    }

    #[test]
    fn moment_tokens() {
        let now = sample();
        assert_eq!(format_moment(&now, "YYYY-MM-DD"), "2025-09-04");
        assert_eq!(format_moment(&now, "HH:mm"), "15:05");
        assert_eq!(format_moment(&now, "HH:mm:ss"), "15:05:09");
        assert_eq!(format_moment(&now, "h:mm A"), "3:05 PM");
        assert_eq!(format_moment(&now, "MMM Do, YY ddd"), "Sep 4th, 25 Thu");
        assert_eq!(format_moment(&now, "[at] HH:mm"), "at 15:05");
        assert_eq!(format_moment(&now, "YYYY-MM-DD LT"), "2025-09-04 15:05");
        assert_eq!(format_moment(&now, "Q"), "Q", "an unknown token is printed as written");
    }

    #[test]
    fn midnight_and_noon_in_the_twelve_hour_clock() {
        let date = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let midnight = date.and_hms_opt(0, 0, 0).unwrap();
        let noon = date.and_hms_opt(12, 0, 0).unwrap();
        assert_eq!(format_moment(&midnight, "h:mm A"), "12:00 AM");
        assert_eq!(format_moment(&noon, "h:mm A"), "12:00 PM");
        assert_eq!(format_moment(&noon, "dddd"), "Wednesday");
    }

    #[test]
    fn durations_read_like_moment() {
        assert_eq!(humanize_duration(10.0), "a few seconds");
        assert_eq!(humanize_duration(60.0), "a minute");
        assert_eq!(humanize_duration(5.0 * 60.0), "5 minutes");
        assert_eq!(humanize_duration(50.0 * 60.0), "an hour");
        assert_eq!(humanize_duration(3.0 * 3600.0), "3 hours");
        assert_eq!(humanize_duration(30.0 * 3600.0), "a day");
        assert_eq!(humanize_duration(-3.0 * 86400.0), "3 days");
        assert_eq!(humanize_duration(40.0 * 86400.0), "a month");
        assert_eq!(humanize_duration(400.0 * 86400.0), "a year");
        assert_eq!(humanize_duration(900.0 * 86400.0), "2 years");
    }
}
