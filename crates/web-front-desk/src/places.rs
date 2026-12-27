//! Where something stands in the grid of the day.
//!
//! That is computed, and a page here has no style of its own: the browser is told not to accept one. So there is a class
//! for every place that there can be. A day has 144 rows of ten minutes.

/// A class for the row in which something begins, and one for the number of rows that it is long.
macro_rules! rows {
    ($($number:literal)+) => {
        concat!($(
            ".or-sched-from-", $number, "{grid-row-start:", $number, "}",
            ".or-sched-for-", $number, "{grid-row-end:span ", $number, "}",
        )+)
    };
}

/// A class for the lane in which a visit stands beside others, and one for the number of lanes there.
macro_rules! lanes {
    ($($number:literal)+) => {
        concat!($(
            ".or-sched-lane-", $number, "{--or-lane:", $number, "}",
            ".or-sched-lanes-", $number, "{--or-lanes:", $number, "}",
        )+)
    };
}

/// A class for the minutes since a row began, for the line that says how late it is.
macro_rules! minutes {
    ($($number:literal)+) => {
        concat!($(".or-sched-past-", $number, "{--or-now-offset:0.", $number, "}",)+)
    };
}

/// A class for each colour of a kind of visit.
macro_rules! hues {
    ($($number:literal)+) => {
        concat!($(".or-sched-hue-", $number, "{--or-block-edge:var(--viz-", $number, ")}",)+)
    };
}

/// All of them, as a stylesheet.
macro_rules! places {
    () => {
        concat!(
            rows!(
        1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25
        26 27 28 29 30 31 32 33 34 35 36 37 38 39 40 41 42 43 44 45 46 47 48 49 50
        51 52 53 54 55 56 57 58 59 60 61 62 63 64 65 66 67 68 69 70 71 72 73 74 75
        76 77 78 79 80 81 82 83 84 85 86 87 88 89 90 91 92 93 94 95 96 97 98 99 100
        101 102 103 104 105 106 107 108 109 110 111 112 113 114 115 116 117 118 119 120 121 122 123 124 125
        126 127 128 129 130 131 132 133 134 135 136 137 138 139 140 141 142 143 144
            ),
            lanes!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30),
            minutes!(0 1 2 3 4 5 6 7 8 9),
            hues!(1 2 3 4 5 6),
        )
    };
}

/// The most visits that stand beside each other. A clinician who has more at once has a mistake in the day, and each of
/// them can still be opened: the last ones cover each other.
const LANES: usize = 30;

/// The class of what begins in this row, counted from 0, and is so many rows long.
pub(crate) fn rows(from: i64, long: i64) -> String {
    format!("or-sched-from-{} or-sched-for-{long}", from + 1)
}

/// The class of what stands in this lane, counted from 0, of so many.
pub(crate) fn lane(lane: usize, of: usize) -> String {
    let of = of.min(LANES);
    format!("or-sched-lane-{} or-sched-lanes-{of}", lane.min(of - 1))
}

/// The class of a line that is drawn so many minutes after a row has begun.
pub(crate) fn past(minutes: i64) -> String {
    format!("or-sched-past-{minutes}")
}

/// The class of the colour that a kind of visit has. Those that a practice has everywhere have one of their own, and
/// any other has the same one each time.
pub(crate) fn hue(code: &str) -> String {
    let code = code.to_uppercase();
    let hue = match code.as_str() {
        "FOLLOWUP" => 1,
        "CHRONIC" | "PROCEDURE" => 2,
        "WELLCHILD" | "TELEHEALTH" => 3,
        "ACUTE" => 4,
        "PHYSICAL" => 5,
        "IMMUNISATION" => 6,
        code => code.chars().map(u32::from).sum::<u32>() % 6 + 1,
    };
    format!("or-sched-hue-{hue}")
}
