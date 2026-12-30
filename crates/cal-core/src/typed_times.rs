//! The start and the end of an event while somebody types them, each on the clock its zone
//! gives it (DESIGN-core-frontends.md §3.42).
//!
//! - A field nobody typed in keeps the moment it shows, to the second, also the second time a
//!   clock shows an hour twice. Another clock shows that same moment.
//! - What was typed is read once, and as the earlier moment where the clock shows it twice. A
//!   time the clock skips stands for no moment, on the clock of the device too.
//! - Moving the start takes the end along, by the time that passes between them. Moving the
//!   end makes it longer or shorter; it never comes before the start.
//!
//! The days of an all-day event are those of the device.

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc};
use serde::{Deserialize, Serialize};

use crate::event_days::midnight;
use crate::event_zone_form::{EdgeClock, EdgeMove, EdgeMoves, KeepMode, ZoneEdge};
use crate::message::{key, Message, Slot};
use crate::wall_clock::{clock_of, parse_time};
use crate::zone_list::zone_city;
use crate::{parse_day_key, Zone};
use cal_zone::Reading;

/// A date and a time in their fields.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TypedTime {
    /// `YYYY-MM-DD`, or as much of it as there is.
    pub date: String,
    /// `HH:MM`, or as much of it as there is.
    pub time: String,
    /// The moment they show while nobody types there.
    pub at: Option<DateTime<Utc>>,
    /// They came from another clock as they were typed, for they stood for no moment there.
    /// On the way back they do so again.
    pub is_carried: bool,
}

/// What a date and a time stand for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeRead {
    At(DateTime<Utc>),
    /// The clock skips it. `before` is the moment it would be without that, `on_its_day` the
    /// one beside the gap that is on the day it names.
    Skipped {
        wall: NaiveDateTime,
        before: DateTime<Utc>,
        on_its_day: DateTime<Utc>,
    },
    /// It is no date and time of day, or not yet.
    Unread,
}

impl TimeRead {
    #[must_use]
    pub fn at(self) -> Option<DateTime<Utc>> {
        match self {
            Self::At(at) => Some(at),
            Self::Skipped { .. } | Self::Unread => None,
        }
    }

    /// Why it stands for no moment, where the clock of `zone` skips it.
    pub(crate) fn gap(self, zone: Zone) -> Option<Message> {
        let Self::Skipped { wall, .. } = self else {
            return None;
        };
        let gap = key("dialogs.event.zone.gap")
            .with("time", wall.time())
            .with("date", Slot::Date { date: wall.date() })
            .with("clock", zone_city(zone.name()));
        Some(gap.into())
    }

    /// A moment on the day it names, also for a time the clock skips.
    fn on_its_day(self) -> Option<DateTime<Utc>> {
        match self {
            Self::At(at) | Self::Skipped { on_its_day: at, .. } => Some(at),
            Self::Unread => None,
        }
    }

    /// The moment to measure from, also for a time the clock skips.
    fn measured(self) -> Option<DateTime<Utc>> {
        match self {
            Self::At(at) | Self::Skipped { before: at, .. } => Some(at),
            Self::Unread => None,
        }
    }
}

/// Which of the two fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum TimePart {
    Date,
    Time,
}

/// The zone `clock` goes by.
pub(crate) fn zone_of(clock: &EdgeClock, device: Zone) -> Zone {
    match clock {
        EdgeClock::Device => device,
        EdgeClock::Zone { tzid } => clock_of(tzid.as_deref()).0,
    }
}

fn day_text(day: NaiveDate) -> String {
    day.format("%Y-%m-%d").to_string()
}

impl TypedTime {
    /// The fields that show `at`, and stand for it. `None` past the years a field can show.
    fn showing(at: DateTime<Utc>, zone: Zone) -> Option<Self> {
        let wall = zone.wall(at);
        (0..=9999).contains(&wall.year()).then(|| Self {
            date: day_text(wall.date()),
            time: wall.format("%H:%M").to_string(),
            at: Some(at),
            is_carried: false,
        })
    }

    fn on(at: DateTime<Utc>, zone: Zone) -> Self {
        Self::showing(at, zone).unwrap_or_default()
    }

    /// The day alone, of an event that has no time.
    fn day(day: NaiveDate) -> Self {
        Self {
            date: day_text(day),
            time: "00:00".into(),
            ..Self::default()
        }
    }

    /// What is in the fields, whatever moment it stood for.
    fn typed(&self) -> Self {
        Self {
            date: self.date.clone(),
            time: self.time.clone(),
            ..Self::default()
        }
    }

    fn settled(&self) -> Self {
        if self.is_carried {
            self.typed()
        } else {
            self.clone()
        }
    }

    fn part_mut(&mut self, part: TimePart) -> &mut String {
        match part {
            TimePart::Date => &mut self.date,
            TimePart::Time => &mut self.time,
        }
    }

    fn read_day(&self) -> Option<NaiveDate> {
        parse_day_key(&self.date).ok()
    }

    pub(crate) fn read(&self, zone: Zone) -> TimeRead {
        if let Some(at) = self.at {
            return TimeRead::At(at);
        }
        let (Some(day), Some(time)) = (self.read_day(), parse_time(&self.time)) else {
            return TimeRead::Unread;
        };
        let wall = day.and_time(time);
        let with = |offset: chrono::FixedOffset| {
            (wall - Duration::seconds(offset.local_minus_utc().into())).and_utc()
        };
        match zone.reading(wall) {
            Reading::Single(offset) => TimeRead::At(with(offset)),
            Reading::Fold { earlier, .. } => TimeRead::At(with(earlier)),
            Reading::Gap { before, after } => {
                let before = with(before);
                let is_on_it = zone.wall(before).date() == wall.date();
                TimeRead::Skipped {
                    wall,
                    before,
                    on_its_day: if is_on_it { before } else { with(after) },
                }
            }
        }
    }

    /// The moment to measure from, on the minute the fields show.
    fn shown(&self, zone: Zone) -> Option<DateTime<Utc>> {
        let at = self.read(zone).measured()?;
        let wall = zone.wall(at).time();
        let below = wall - wall.with_second(0)?.with_nanosecond(0)?;
        Some(if self.at.is_some() { at - below } else { at })
    }
}

/// A start and an end in their fields. Each is on a clock of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TypedTimes {
    pub start: TypedTime,
    pub end: TypedTime,
    pub start_clock: EdgeClock,
    pub end_clock: EdgeClock,
}

impl TypedTimes {
    /// What is in the fields, whatever moments that stood for.
    pub(crate) fn typed(&self) -> Self {
        Self {
            start: self.start.typed(),
            end: self.end.typed(),
            ..self.clone()
        }
    }

    /// The fields that show these two moments.
    #[must_use]
    pub fn showing(
        [start, end]: [DateTime<Utc>; 2],
        [start_clock, end_clock]: [EdgeClock; 2],
        device: Zone,
    ) -> Self {
        Self {
            start: TypedTime::on(start, zone_of(&start_clock, device)),
            end: TypedTime::on(end, zone_of(&end_clock, device)),
            start_clock,
            end_clock,
        }
    }

    /// The fields that show the days of an all-day event, which ends as the day after its
    /// last one begins.
    #[must_use]
    pub fn of_days([start, end]: [DateTime<Utc>; 2], device: Zone) -> Self {
        let first = device.wall(start).date();
        let after = device.wall(end).date();
        let last = after.pred_opt().unwrap_or(after).max(first);
        Self {
            start: TypedTime::day(first),
            end: TypedTime::day(last),
            start_clock: EdgeClock::Device,
            end_clock: EdgeClock::Device,
        }
    }

    /// An hour for something new, on `clock`, which goes as the one of the device does: on
    /// `day` at `time`, else today soon, or at nine on another day.
    #[must_use]
    pub fn for_new(
        day: Option<NaiveDate>,
        time: Option<NaiveTime>,
        now: DateTime<Utc>,
        [start_clock, end_clock]: [EdgeClock; 2],
        device: Zone,
    ) -> Self {
        let shown = device.wall(now);
        let to_the_next = |minutes: u32| {
            let past = i64::from(shown.minute() % minutes);
            let below = shown.time()
                - shown
                    .time()
                    .with_second(0)
                    .unwrap_or_default()
                    .with_nanosecond(0)
                    .unwrap_or_default();
            now - below + Duration::minutes(i64::from(minutes) - past)
        };
        let on = |day: NaiveDate, time: NaiveTime| TypedTime {
            time: time.format("%H:%M").to_string(),
            ..TypedTime::day(day)
        };
        let nine = NaiveTime::from_hms_opt(9, 0, 0).unwrap_or_default();
        let start = match (day, time) {
            (Some(day), Some(time)) => on(day, time),
            (Some(day), None) if day != shown.date() => on(day, nine),
            (Some(_), None) => TypedTime::on(to_the_next(30), device),
            (None, _) => TypedTime::on(to_the_next(60), device),
        };
        let mut times = Self {
            end: TypedTime::default(),
            start,
            start_clock,
            end_clock,
        };
        times.lasting(Duration::hours(1), device);
        times
    }

    /// The start of something new of which nothing else is asked, on the clock of the device.
    #[must_use]
    pub fn first_start(day: Option<NaiveDate>, now: DateTime<Utc>, device: Zone) -> TypedTime {
        let clocks = [EdgeClock::Device, EdgeClock::Device];
        Self::for_new(day, None, now, clocks, device).start
    }

    /// Lets it last that long. Where the start stands for no moment, nothing happens.
    pub fn lasting(&mut self, long: Duration, device: Zone) {
        let start = self.start.read(self.zone(ZoneEdge::Start, device));
        let end = start.measured().and_then(|at| {
            let at = at.checked_add_signed(long)?;
            TypedTime::showing(at, self.zone(ZoneEdge::End, device))
        });
        if let Some(end) = end {
            self.end = end;
        }
    }

    /// Lets it end `more` after its first day.
    pub fn lasting_days(&mut self, more: Duration) {
        let last = self
            .start
            .read_day()
            .and_then(|day| day.checked_add_signed(more));
        if let Some(last) = last {
            self.end = TypedTime {
                date: day_text(last),
                ..self.end.typed()
            };
        }
    }

    fn zone(&self, edge: ZoneEdge, device: Zone) -> Zone {
        zone_of(self.clock(edge), device)
    }

    #[must_use]
    pub fn clock(&self, edge: ZoneEdge) -> &EdgeClock {
        match edge {
            ZoneEdge::Start => &self.start_clock,
            ZoneEdge::End => &self.end_clock,
        }
    }

    #[must_use]
    pub fn edge(&self, edge: ZoneEdge) -> &TypedTime {
        match edge {
            ZoneEdge::Start => &self.start,
            ZoneEdge::End => &self.end,
        }
    }

    #[must_use]
    pub fn read(&self, edge: ZoneEdge, device: Zone) -> TimeRead {
        self.edge(edge).read(self.zone(edge, device))
    }

    /// Why the time at `edge` stands for no moment, where its clock skips it.
    #[must_use]
    pub fn gap(&self, edge: ZoneEdge, device: Zone) -> Option<Message> {
        self.read(edge, device).gap(self.zone(edge, device))
    }

    /// The first and the last day of an all-day event.
    #[must_use]
    pub fn days(&self) -> Option<[NaiveDate; 2]> {
        let [first, last] = self.days_typed();
        Some([first?, last?])
    }

    #[must_use]
    pub fn days_typed(&self) -> [Option<NaiveDate>; 2] {
        [self.start.read_day(), self.end.read_day()]
    }

    /// The moments the days of a rule are read from: where a clock skips the time, one on the
    /// day that is typed.
    #[must_use]
    pub fn on_their_days(&self, all_day: bool, device: Zone) -> [Option<DateTime<Utc>>; 2] {
        if all_day {
            return self.moments(true, device);
        }
        [ZoneEdge::Start, ZoneEdge::End].map(|edge| self.read(edge, device).on_its_day())
    }

    /// Both later by `long`, but for one that stands for no moment.
    #[must_use]
    pub fn shifted(&self, long: Duration, device: Zone) -> Self {
        if long.is_zero() {
            return self.clone();
        }
        let shifted = |edge| {
            let at = self.read(edge, device).at()?.checked_add_signed(long)?;
            TypedTime::showing(at, self.zone(edge, device))
        };
        Self {
            start: shifted(ZoneEdge::Start).unwrap_or_else(|| self.start.clone()),
            end: shifted(ZoneEdge::End).unwrap_or_else(|| self.end.clone()),
            ..self.clone()
        }
    }

    /// The fields on the clocks `now` is on.
    #[must_use]
    pub fn on_clocks_of(&self, now: &Self, keep: KeepMode, device: Zone) -> Self {
        let to = |edge| {
            let clock = now.clock(edge);
            (self.clock(edge) != clock).then(|| EdgeMove {
                clock: clock.clone(),
                keep,
            })
        };
        let moves = EdgeMoves {
            start: to(ZoneEdge::Start),
            end: to(ZoneEdge::End),
        };
        self.moved(&moves, device)
    }

    /// When it begins and ends, as it is stored: an all-day event ends as the day after its
    /// last one begins.
    #[must_use]
    pub fn moments(&self, all_day: bool, device: Zone) -> [Option<DateTime<Utc>>; 2] {
        if all_day {
            let begins = |day: Option<NaiveDate>| midnight(day?, device);
            let after = self.end.read_day().and_then(|day| day.succ_opt());
            return [begins(self.start.read_day()), begins(after)];
        }
        [ZoneEdge::Start, ZoneEdge::End].map(|edge| self.read(edge, device).at())
    }

    /// The fields after `value` came into one of them. A value it had before changes nothing,
    /// so a picker that is only confirmed leaves the moment as it is.
    #[must_use]
    pub fn with(
        &self,
        edge: ZoneEdge,
        part: TimePart,
        value: String,
        all_day: bool,
        device: Zone,
    ) -> Self {
        let mut typed = self.edge(edge).typed();
        let field = typed.part_mut(part);
        if *field == value {
            return self.clone();
        }
        *field = value;
        match (all_day, edge) {
            (true, ZoneEdge::Start) => self.with_first_day(typed),
            (true, ZoneEdge::End) => self.with_last_day(typed),
            (false, ZoneEdge::Start) => self.with_start(typed, device),
            (false, ZoneEdge::End) => self.with_end(typed, device),
        }
    }

    fn with_first_day(&self, start: TypedTime) -> Self {
        let mut end = self.end.typed();
        let moved = |[first, last]: [NaiveDate; 2]| {
            let by = start.read_day()?.signed_duration_since(first);
            last.checked_add_signed(by)
        };
        if let Some(last) = self.days().and_then(moved) {
            end.date = day_text(last);
        }
        Self {
            start,
            end,
            ..self.clone()
        }
    }

    fn with_last_day(&self, mut end: TypedTime) -> Self {
        let start = self.start.typed();
        if let (Some(first), Some(last)) = (start.read_day(), end.read_day()) {
            end.date = day_text(last.max(first));
        }
        Self {
            start,
            end,
            ..self.clone()
        }
    }

    fn with_start(&self, start: TypedTime, device: Zone) -> Self {
        let from = self.zone(ZoneEdge::Start, device);
        let to = self.zone(ZoneEdge::End, device);
        let moved = || {
            self.end.read(to).at()?;
            let by = start.shown(from)? - self.start.shown(from)?;
            TypedTime::showing(self.end.shown(to)?.checked_add_signed(by)?, to)
        };
        let end = moved().unwrap_or_else(|| self.end.settled());
        Self {
            start,
            end,
            ..self.clone()
        }
    }

    fn with_end(&self, end: TypedTime, device: Zone) -> Self {
        let from = self.zone(ZoneEdge::Start, device);
        let to = self.zone(ZoneEdge::End, device);
        let start = self.start.settled();
        let earliest = start.read(from).measured();
        let is_before = |first| end.read(to).measured().is_some_and(|last| last < first);
        let end = match earliest.filter(|first| is_before(*first)) {
            // The very same fields, where they mean the same there.
            Some(_) if from == to && start.read(from).at().is_some() => start.clone(),
            Some(first) => TypedTime::showing(first, to).unwrap_or(end),
            None => end,
        };
        Self {
            start,
            end,
            ..self.clone()
        }
    }

    /// The fields on the clocks `moves` puts them on. Two that move together and are not both
    /// a moment stay as they were typed: moving one of them alone would tear them apart.
    #[must_use]
    pub fn moved(&self, moves: &EdgeMoves, device: Zone) -> Self {
        let mut next = self.clone();
        let is_pair = match (&moves.start, &moves.end) {
            (Some(start), Some(end)) => start.keep == end.keep,
            _ => false,
        };
        let read = |edge| self.read(edge, device).at();
        let are_moments = read(ZoneEdge::Start).is_some() && read(ZoneEdge::End).is_some();
        for (edge, to) in [(ZoneEdge::Start, &moves.start), (ZoneEdge::End, &moves.end)] {
            let Some(to) = to else { continue };
            let field = self.edge(edge);
            let shown = match to.keep {
                KeepMode::WallTimes => field.typed(),
                KeepMode::Instants => match read(edge) {
                    Some(at) if are_moments || !is_pair => {
                        if field.is_carried {
                            field.clone()
                        } else {
                            TypedTime::on(at, zone_of(&to.clock, device))
                        }
                    }
                    _ => TypedTime {
                        is_carried: true,
                        ..field.typed()
                    },
                },
            };
            let clock = to.clock.clone();
            match edge {
                ZoneEdge::Start => (next.start, next.start_clock) = (shown, clock),
                ZoneEdge::End => (next.end, next.end_clock) = (shown, clock),
            }
        }
        next
    }
}

#[cfg(test)]
#[path = "typed_times_tests.rs"]
mod tests;
