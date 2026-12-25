// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Days as whole numbers since 1970-01-01, in UTC (EVE time).

pub const DAY: i64 = 86_400;

pub fn day_of(unix: i64) -> i64 {
    unix.div_euclid(DAY)
}

/// 0 for Monday to 6 for Sunday. 1970-01-01 was a Thursday.
pub fn weekday(day: i64) -> i64 {
    (day + 3).rem_euclid(7)
}

/// The year, month and day of a day number (Howard Hinnant's `civil_from_days`).
pub fn civil(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// The first day of the month `day` is in.
pub fn month_start(day: i64) -> i64 {
    day - civil(day).2 + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_months_and_weekdays() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(day_of(1_709_164_800)), (2024, 2, 29));
        assert_eq!(civil(day_of(1_798_675_200)), (2026, 12, 31));
        assert_eq!(weekday(0), 3);
        // 2026-12-21 is a Monday.
        assert_eq!(weekday(day_of(1_797_811_200)), 0);
        assert_eq!(civil(month_start(day_of(1_709_164_800))), (2024, 2, 1));
    }
}
