//! Where the timed items of one day stand on an hour grid: how far down, how tall, and
//! side by side where they overlap. A frontend turns the fractions into its own sizes.
//!
//! The order of the items is the caller's: a screen reader and the keyboard walk them in
//! time, wherever they are drawn.

use chrono::{NaiveTime, Timelike};
use serde::{Deserialize, Serialize};

const DAY: i32 = 24 * 60;

/// The hours the grid shows, in minutes from midnight; its end is no longer on it.
#[derive(Clone, Copy, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct DayWindow {
    pub start_min: i32,
    pub end_min: i32,
}

impl DayWindow {
    /// First and last minute, at least one apart.
    fn edges(self) -> (i32, i32) {
        let start = self.start_min.clamp(0, DAY - 1);
        (start, self.end_min.clamp(start + 1, DAY))
    }
}

/// A timed item of the day.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum GridItem {
    /// An appointment, by its minutes on this day.
    Span { start_min: i32, end_min: i32 },
    /// A task with a time: a point, or as long as you planned it. One whose time cannot
    /// be read stands at midnight, as everything on the grid needs a place.
    Task {
        time: Option<String>,
        end_time: Option<String>,
    },
}

impl GridItem {
    fn span(&self) -> (i32, i32) {
        let (start, end) = match self {
            Self::Span { start_min, end_min } => (*start_min, *end_min),
            Self::Task { time, end_time } => {
                let minute = |text: &Option<String>| minute_of_day(text.as_deref()?);
                let start = minute(time).unwrap_or(0);
                (start, minute(end_time).unwrap_or(start))
            }
        };
        let start = start.clamp(0, DAY);
        (start, end.clamp(start, DAY))
    }
}

fn minute_of_day(text: &str) -> Option<i32> {
    let read = |form| NaiveTime::parse_from_str(text.trim(), form).ok();
    let time = read("%H:%M:%S").or_else(|| read("%H:%M"))?;
    Some((time.num_seconds_from_midnight() / 60) as i32)
}

/// Where an item stands to the shown hours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum GridPlacement {
    In,
    /// Over before they begin: it has no place on the grid.
    Before,
    /// Begins after them.
    After,
}

/// The place of one item, in fractions of the shown hours.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct GridSlot {
    pub placement: GridPlacement,
    pub top_fraction: f64,
    /// Only what lies within the shown hours; nothing for a point.
    pub height_fraction: f64,
    /// Which of the columns it stands in, from 0.
    pub column_index: usize,
    /// How many columns those that overlap share.
    pub column_count: usize,
}

/// The places of a day's `items`, in their order.
///
/// Two overlap where one begins before the other ends: back to back they do not. A point
/// overlaps another at the same minute, but not what begins or ends there.
pub fn day_grid(items: &[GridItem], window: DayWindow) -> Vec<GridSlot> {
    let (first, last) = window.edges();
    let of_window = |minutes: i32| f64::from(minutes) / f64::from(last - first);
    let mut slots: Vec<_> = items
        .iter()
        .map(|item| {
            let (start, end) = item.span();
            let is_over = match start == end {
                true => start < first,
                false => end <= first,
            };
            let (from, to) = (start.max(first), end.min(last));
            let placement = match (is_over, start >= last) {
                (true, _) => GridPlacement::Before,
                (_, true) => GridPlacement::After,
                _ => GridPlacement::In,
            };
            let is_in = placement == GridPlacement::In;
            let part = |minutes| if is_in { of_window(minutes) } else { 0.0 };
            let slot = GridSlot {
                placement,
                top_fraction: part(from - first),
                height_fraction: part(to - from),
                column_index: 0,
                column_count: 1,
            };
            // Half minutes: a point ends within its minute.
            (slot, 2 * from, 2 * to + i32::from(from == to))
        })
        .collect();

    let mut order: Vec<usize> = (0..slots.len())
        .filter(|at| slots[*at].0.placement == GridPlacement::In)
        .collect();
    order.sort_by_key(|at| (slots[*at].1, -slots[*at].2));
    // Those that overlap one another, also by way of a third, share their columns.
    let mut together: Vec<usize> = Vec::new();
    let mut ends: Vec<i32> = Vec::new();
    for at in order {
        let (_, from, to) = slots[at];
        if ends.iter().all(|end| *end <= from) {
            share(&mut slots, &mut together, ends.len());
            ends.clear();
        }
        let free = ends.iter().position(|end| *end <= from);
        let column = free.unwrap_or(ends.len());
        match free {
            Some(column) => ends[column] = to,
            None => ends.push(to),
        }
        slots[at].0.column_index = column;
        together.push(at);
    }
    share(&mut slots, &mut together, ends.len());
    slots.into_iter().map(|(slot, ..)| slot).collect()
}

fn share(slots: &mut [(GridSlot, i32, i32)], together: &mut Vec<usize>, columns: usize) {
    for at in together.drain(..) {
        slots[at].0.column_count = columns;
    }
}

/// How finely something dropped on the grid is placed, in minutes: enough to feel
/// intended, coarse enough to hit.
const DROP_STEP: i32 = 15;

/// The minute of the day something dropped at `fraction` of the shown hours begins, from
/// their top. Always one the grid shows, so that it does not leave it as it is dropped.
pub fn drop_minute(fraction: f64, window: DayWindow) -> i32 {
    let (first, last) = window.edges();
    let at = f64::from(first) + fraction.clamp(0.0, 1.0) * f64::from(last - first);
    let step = (at / f64::from(DROP_STEP)).round() as i32 * DROP_STEP;
    step.min(last - DROP_STEP).max(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: DayWindow = DayWindow {
        start_min: 0,
        end_min: DAY,
    };
    const SEVEN_TO_23: DayWindow = DayWindow {
        start_min: 7 * 60,
        end_min: 23 * 60,
    };

    fn at(hour: i32, minute: i32) -> i32 {
        hour * 60 + minute
    }

    fn span(start_min: i32, end_min: i32) -> GridItem {
        GridItem::Span { start_min, end_min }
    }

    fn task(time: Option<&str>, end_time: Option<&str>) -> GridItem {
        GridItem::Task {
            time: time.map(str::to_owned),
            end_time: end_time.map(str::to_owned),
        }
    }

    fn columns(items: &[GridItem]) -> Vec<(usize, usize)> {
        let slots = day_grid(items, ALL);
        slots
            .iter()
            .map(|slot| (slot.column_index, slot.column_count))
            .collect()
    }

    /// Placement, top and height in minutes of the window.
    fn places(items: &[GridItem], window: DayWindow) -> Vec<(GridPlacement, i32, i32)> {
        let (first, last) = window.edges();
        let minutes = |part: f64| (part * f64::from(last - first)).round() as i32;
        let slots = day_grid(items, window);
        slots
            .iter()
            .map(|slot| {
                let (top, height) = (slot.top_fraction, slot.height_fraction);
                (slot.placement, minutes(top), minutes(height))
            })
            .collect()
    }

    #[test]
    fn an_item_stands_at_its_hour_as_tall_as_it_is_long() {
        let items = [span(at(9, 0), at(10, 30)), span(-30, DAY + 120)];
        let whole = [
            (GridPlacement::In, 540, 90),
            (GridPlacement::In, 0, 24 * 60),
        ];
        assert_eq!(places(&items, ALL), whole);
        assert_eq!(
            places(&items[..1], SEVEN_TO_23),
            [(GridPlacement::In, 120, 90)]
        );
        assert!(day_grid(&[], ALL).is_empty());
    }

    #[test]
    fn only_what_overlaps_stands_side_by_side() {
        let nine = span(at(9, 0), at(10, 0));
        assert_eq!(
            columns(&[nine.clone(), span(at(10, 0), at(11, 0))]),
            [(0, 1), (0, 1)]
        );
        let half_past = span(at(9, 30), at(11, 0));
        assert_eq!(
            columns(&[nine.clone(), half_past.clone()]),
            [(0, 2), (1, 2)]
        );
        // The third overlaps the second alone, and takes the column that is free again.
        let ten = span(at(10, 0), at(12, 0));
        let later = span(at(13, 0), at(14, 0));
        assert_eq!(
            columns(&[later, ten, half_past, nine]),
            [(0, 1), (0, 2), (1, 2), (0, 2)]
        );
        let all = [span(540, 720), span(540, 600), span(570, 630)];
        assert_eq!(columns(&all), [(0, 3), (1, 3), (2, 3)]);
    }

    #[test]
    fn a_point_overlaps_only_what_runs_at_its_minute() {
        let nine = || task(Some("09:00"), None);
        assert_eq!(columns(&[nine(), nine()]), [(0, 2), (1, 2)]);
        assert_eq!(
            columns(&[nine(), span(at(8, 0), at(9, 0))]),
            [(0, 1), (0, 1)]
        );
        assert_eq!(
            columns(&[nine(), span(at(8, 0), at(9, 30))]),
            [(1, 2), (0, 2)]
        );
    }

    #[test]
    fn a_task_takes_the_time_you_planned_for_it() {
        let items = [
            task(Some("09:15:30"), Some("10:00:00")),
            task(Some("09:15"), Some("08:00")),
            task(Some("when I like"), None),
            task(None, None),
        ];
        let places: Vec<_> = places(&items, ALL)
            .iter()
            .map(|(_, top, height)| (*top, *height))
            .collect();
        assert_eq!(places, [(555, 45), (555, 0), (0, 0), (0, 0)]);
    }

    #[test]
    fn what_lies_outside_the_shown_hours_takes_no_column() {
        let items = [
            span(at(6, 0), at(7, 0)),
            task(Some("06:59"), None),
            task(Some("07:00"), None),
            span(at(6, 0), at(9, 0)),
            span(at(22, 0), DAY),
            task(Some("23:00"), None),
        ];
        assert_eq!(
            places(&items, SEVEN_TO_23),
            [
                (GridPlacement::Before, 0, 0),
                (GridPlacement::Before, 0, 0),
                (GridPlacement::In, 0, 0),
                (GridPlacement::In, 0, 120),
                (GridPlacement::In, 900, 60),
                (GridPlacement::After, 0, 0),
            ]
        );
        let slots = day_grid(&items, SEVEN_TO_23);
        assert_eq!((slots[0].column_count, slots[3].column_count), (1, 2));
    }

    #[test]
    fn a_drop_lands_on_a_quarter_the_grid_shows() {
        let drop = |fraction| drop_minute(fraction, SEVEN_TO_23);
        assert_eq!((drop(0.5), drop(0.505), drop(0.52)), (900, 900, 915));
        assert_eq!((drop(-0.2), drop(0.0)), (420, 420));
        // Its end is no longer on it.
        assert_eq!((drop(1.0), drop(1.5), drop(0.995)), (1365, 1365, 1365));
        assert_eq!(drop_minute(1.0, ALL), DAY - 15);
        let short = DayWindow {
            start_min: 1435,
            end_min: DAY,
        };
        assert_eq!(drop_minute(1.0, short), 1435);
    }

    #[test]
    fn a_frontend_reads_its_answer() {
        let ask = r#"[[{"startMin":540,"endMin":600},{"time":"09:00","endTime":null}],
            {"startMin":0,"endMin":1440}]"#;
        let answer = crate::rule_call::call_rule("day_grid", ask).unwrap();
        let answer: serde_json::Value = serde_json::from_str(&answer).unwrap();
        assert_eq!(answer[1]["columnIndex"], 1);
        assert_eq!(answer[0]["placement"], "in");
    }
}
