//! Dates and times.

use crate::model::*;

/// A moment on somebody's calendar and clock. This crate never looks at the time itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DateTime {
    pub year: i32,
    /// From 1.
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const DAY: i64 = 24 * 60;

impl DateTime {
    /// The same moment with so many months and minutes more. Days that a month doesn't have run on
    /// into the next, so 31 February is 2 or 3 March.
    fn plus(self, months: i64, minutes: i64) -> Self {
        let month = i64::from(self.year) * 12 + i64::from(self.month) - 1 + months;
        let (year, month) = (month.div_euclid(12), month.rem_euclid(12) + 1);
        let clock = i64::from(self.hour) * 60 + i64::from(self.minute) + minutes;
        let days = days_before(year, month) + i64::from(self.day) + clock.div_euclid(DAY);
        let (year, month, day) = from_days(days);
        let clock = clock.rem_euclid(DAY) as u32;
        DateTime {
            year: year as i32,
            month: month as u32,
            day: day as u32,
            hour: clock / 60,
            minute: clock % 60,
            second: self.second,
        }
    }
}

/// Days from some fixed day to the one before the first of a month. Years start in March here, so
/// that leap days come last.
fn days_before(year: i64, month: i64) -> i64 {
    let year = if month < 3 { year - 1 } else { year };
    let month = (month + 9) % 12;
    365 * year + year.div_euclid(4) - year.div_euclid(100)
        + year.div_euclid(400)
        + (153 * month + 2) / 5
}

/// The other way around, to year, month and day.
fn from_days(days: i64) -> (i64, i64, i64) {
    // Close, and then a year or two on.
    let mut year = (days * 400).div_euclid(146_097) - 1;
    while days_before(year + 1, 3) < days {
        year += 1;
    }
    let (mut year, mut month) = (year, 3);
    loop {
        let (y, m) = if month == 12 {
            (year + 1, 1)
        } else {
            (year, month + 1)
        };
        if days_before(y, m) >= days {
            return (year, month, days - days_before(year, month));
        }
        (year, month) = (y, m);
    }
}

impl Date {
    /// What it says. `now` is only used if it's to show when it's printed.
    pub(crate) fn text(&self, now: Option<DateTime>) -> String {
        let mut t = self.saved;
        let (mut months, mut minutes) = (0, 0);
        if self.at_printing {
            t = now.unwrap_or(t);
            let n = i64::from(self.add);
            match (self.unit, self.is_time) {
                (Unit::Minutes, _) => minutes = n,
                (Unit::Hours, _) => minutes = 60 * n,
                // A time counts all the others as minutes.
                (_, true) => minutes = n,
                (Unit::Days, _) => minutes = DAY * n,
                (Unit::Weeks, _) => minutes = 7 * DAY * n,
                (Unit::Months, _) => months = n,
                (Unit::Years, _) => months = 12 * n,
            }
        }
        let t = t.plus(months, minutes);
        if self.is_time {
            time(self.format, &t)
        } else {
            date(self.format, &t)
        }
    }
}

/// Brother's formats by number, in English. The rest are the usual long date.
fn date(format: u32, t: &DateTime) -> String {
    let (y, m, d) = (t.year, t.month, t.day);
    let short = y.rem_euclid(100);
    let name = MONTHS[(m.clamp(1, 12) - 1) as usize];
    let brief = &name[..3];
    match format {
        7 => format!("{y}/{m:02}/{d:02}"),
        8 => format!("{short:02}/{m:02}/{d:02}"),
        9 => format!("{m}/{d}/{short:02}"),
        10 => format!("{m:02}/{d:02}/{short:02}"),
        11 => format!("{brief}. {d}, {y}"),
        12 => format!("{name} {d:02}, {y}"),
        13 => format!("{d:02} {name} '{short:02}"),
        14 => format!("{d:02} {brief}. '{short:02}"),
        15 => format!("{y}-{m:02}-{d:02}"),
        16 => format!("{short:02}-{m:02}-{d:02}"),
        17 => format!("{m}/{d}/{y}"),
        18 => format!("{d:02}/{m:02}/{y}"),
        19 => format!("{d:02}/{m:02}/{short:02}"),
        20 => format!("{d:02}-{m:02}-{y}"),
        21 => format!("{d:02}-{m:02}-{short:02}"),
        22 => format!("{d:02}.{m:02}.{y}"),
        23 => format!("{d:02}.{m:02}.{short:02}"),
        25 => format!("{brief} {d}, {y}"),
        _ => format!("{name} {d}, {y}"),
    }
}

fn time(format: u32, t: &DateTime) -> String {
    let (h, m) = (t.hour, t.minute);
    let twelve = (h + 11) % 12 + 1;
    let half = if h < 12 { "AM" } else { "PM" };
    match format {
        4 => format!("{twelve:02}:{m:02} {half}"),
        5 => format!("{h:02}:{m:02}"),
        6 => format!("{twelve:02}:{m:02}"),
        // With a narrow space.
        _ => format!("{twelve}:{m:02}\u{202f}{half}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i32, month: u32, day: u32) -> DateTime {
        DateTime {
            year,
            month,
            day,
            hour: 14,
            minute: 7,
            second: 0,
        }
    }

    #[test]
    fn formats_match_p_touch_editor() {
        let t = day(2002, 3, 5);
        for (format, expected) in [
            (0, "March 5, 2002"),
            (7, "2002/03/05"),
            (8, "02/03/05"),
            (9, "3/5/02"),
            (10, "03/05/02"),
            (11, "Mar. 5, 2002"),
            (12, "March 05, 2002"),
            (13, "05 March '02"),
            (14, "05 Mar. '02"),
            (17, "3/5/2002"),
            (18, "05/03/2002"),
            (23, "05.03.02"),
            (24, "March 5, 2002"),
            (25, "Mar 5, 2002"),
            (99, "March 5, 2002"),
        ] {
            assert_eq!(date(format, &t), expected, "{format}");
        }
        let at = |hour, format| time(format, &DateTime { hour, ..t });
        assert_eq!([4, 5, 6].map(|f| at(14, f)), ["02:07 PM", "14:07", "02:07"]);
        assert_eq!(
            [0, 9, 12, 23].map(|h| at(h, 6)),
            ["12:07", "09:07", "12:07", "11:07"]
        );
        assert_eq!([0, 12].map(|h| at(h, 4)), ["12:07 AM", "12:07 PM"]);
    }

    #[test]
    fn dates_add_up() {
        let plus = |t: DateTime, months, days| {
            let t = t.plus(months, days * DAY);
            (t.year, t.month, t.day)
        };
        assert_eq!(plus(day(2024, 2, 31), 0, 0), (2024, 3, 2));
        assert_eq!(plus(day(2026, 12, 27), 0, 10), (2027, 1, 6));
        assert_eq!(plus(day(2026, 12, 27), 0, 280), (2027, 10, 3));
        assert_eq!(plus(day(2026, 12, 27), 40, 0), (2030, 4, 27));
        assert_eq!(plus(day(2026, 12, 27), -10, 0), (2026, 2, 27));
        assert_eq!(plus(day(2024, 2, 29), 12, 0), (2025, 3, 1));
        assert_eq!(plus(day(2000, 3, 1), 0, -1), (2000, 2, 29));
        assert_eq!(plus(day(1900, 3, 1), 0, -1), (1900, 2, 28));
        // Every day of 800 years, one after the other.
        let mut t = day(1600, 1, 1);
        for _ in 0..292_194 {
            let next = t.plus(0, DAY);
            let same_month = (next.month, next.day) == (t.month, t.day + 1);
            assert!(same_month || (next.day == 1 && t.day >= 28), "{t:?}");
            t = next;
        }
        assert_eq!((t.year, t.month, t.day), (2400, 1, 1));
    }

    #[test]
    fn nothing_overflows() {
        for v in [0, 1, u32::MAX] {
            let t = DateTime {
                year: i32::MAX,
                month: v,
                day: v,
                hour: v,
                minute: v,
                second: v,
            };
            for t in [
                t,
                DateTime {
                    year: i32::MIN,
                    ..t
                },
            ] {
                let t = t.plus(12 * i64::from(i32::MAX), 7 * DAY * i64::from(i32::MIN));
                assert!(!date(11, &t).is_empty() && !time(4, &t).is_empty());
            }
        }
    }
}
