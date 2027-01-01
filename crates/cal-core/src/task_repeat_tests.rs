use serde_json::json;

use super::*;

fn rule(facts: serde_json::Value) -> TaskRecurrence {
    let mut rule = json!({ "frequency": "weekly", "interval": 2, "end": { "type": "never" } });
    let facts = facts.as_object().unwrap().clone();
    rule.as_object_mut().unwrap().extend(facts);
    serde_json::from_value(rule).expect("a rule")
}

fn repeat(facts: serde_json::Value) -> TaskRepeat {
    TaskRepeat::from(Some(&rule(facts)))
}

#[test]
fn a_rule_nobody_touched_comes_back_as_it_was() {
    for facts in [
        json!({}),
        json!({ "day_of_week": ["friday", "monday"] }),
        json!({ "frequency": "monthly", "day_of_month": 31 }),
        json!({ "frequency": "daily", "end": { "type": "after", "occurrences": 4 } }),
        json!({ "end": { "type": "on_date", "date": "2027-01-31" } }),
        json!({ "anchor": "from_completion", "placement": "backlog", "interval": 0 }),
        json!({ "frequency": "yearly", "fixed_dates": [{ "month": 4, "day": 1 }] }),
    ] {
        assert_eq!(repeat(facts.clone()).rule(), Some(rule(facts)));
    }
    assert_eq!(TaskRepeat::from(None).rule(), None);
}

#[test]
fn what_does_not_count_now_is_not_saved() {
    let mut monthly = repeat(json!({ "day_of_week": ["monday"] }));
    monthly.frequency = Some(RecurrenceFrequency::Monthly);
    assert_eq!(monthly.rule().unwrap().day_of_week, None);
    let mut weekly = repeat(json!({ "frequency": "monthly", "day_of_month": 3 }));
    weekly.frequency = Some(RecurrenceFrequency::Weekly);
    assert_eq!(weekly.rule().unwrap().day_of_month, None);
    let odd = json!([{ "month": 13, "day": 1 }, { "month": 2, "day": 0 }]);
    assert_eq!(repeat(json!({ "fixed_dates": odd })).fixed_dates, []);
}

#[test]
fn only_one_for_the_backlog_comes_back_at_once() {
    let at_once = json!({ "interval": 0, "placement": "backlog" });
    assert_eq!(repeat(at_once.clone()).rule().unwrap().interval, 0);
    let mut planned = repeat(at_once);
    planned.placement = RecurrencePlacement::Schedule;
    assert_eq!(planned.rule().unwrap().interval, 1);
    let least = |repeat: &TaskRepeat| repeat.shown(&RepeatTakes::default()).interval.unwrap();
    assert_eq!((least(&planned).least, least(&planned).value), (1, 1));
}

/// Vikunja: an interval of days, a month on the day it is due, and no end.
fn vikunja() -> RepeatTakes {
    use RecurrenceFrequency::{Daily, Monthly, Weekly};
    RepeatTakes {
        frequencies: vec![Daily, Weekly, Monthly],
        interval_frequencies: vec![Daily, Weekly],
        weekly_byday: false,
        monthly_day_of_month: false,
        relative_monthly: false,
        relative_yearly: false,
        fifth_weekday: false,
        count: false,
        until: false,
        on_demand: true,
    }
}

/// What Aperio goes on with by itself is kept whole, whatever the list stores of its own, but
/// not where there is no place for it.
#[test]
fn one_on_demand_is_kept_whole() {
    let rule = json!({
        "frequency": "yearly", "interval": 3, "anchor": "from_completion",
        "end": { "type": "after", "occurrences": 2 }
    });
    let it = repeat(rule);
    for takes in [vikunja(), RepeatTakes::none(true)] {
        let shown = it.shown(&takes);
        assert!(shown.frequencies.iter().all(|it| it.kept));
        assert!(shown.interval.unwrap().kept && shown.on_demand.kept);
        assert!(shown.ends.iter().all(|it| it.kept));
        let mut turned = it.clone();
        turned.turn(Some(RecurrenceFrequency::Monthly), &takes);
        assert_eq!(turned.interval, 3);
    }
    let shown = it.shown(&RepeatTakes::none(false));
    assert!(!shown.on_demand.kept);
    assert!(shown.frequencies.iter().all(|it| !it.kept));
}

#[test]
fn what_the_list_does_not_keep_is_named() {
    let shown = repeat(json!({ "frequency": "monthly" })).shown(&vikunja());
    let kept: Vec<_> = shown.frequencies.iter().map(|it| it.kept).collect();
    assert_eq!(kept, [true, true, true, false]);
    let ends: Vec<_> = shown.ends.iter().map(|it| it.kept).collect();
    assert_eq!(ends, [true, false, false]);
    let interval = shown.interval.unwrap();
    assert_eq!((interval.value, interval.kept), (1, false));
    assert_eq!(shown.day_of_month, Some(FieldShown { kept: false }));
    assert_eq!(shown.weekdays, None);
    let weekly = repeat(json!({})).shown(&vikunja());
    assert_eq!(weekly.interval.unwrap().value, 2);
    assert_eq!(weekly.weekdays, Some(FieldShown { kept: false }));
}

/// The two apps said 0 and 1 of one that goes to the backlog.
#[test]
fn an_interval_that_is_not_kept_is_one() {
    let facts = json!({ "frequency": "monthly", "placement": "backlog", "interval": 0 });
    let takes = RepeatTakes {
        on_demand: false,
        ..vikunja()
    };
    let shown = repeat(facts).shown(&takes).interval.unwrap();
    assert_eq!((shown.value, shown.least), (1, 0));
}

#[test]
fn days_of_the_week_belong_to_a_planned_weekly_one() {
    let shown = |repeat: TaskRepeat| {
        let shown = repeat.shown(&RepeatTakes::default());
        (shown.interval.is_some(), shown.weekdays.is_some())
    };
    assert_eq!(shown(TaskRepeat::default()), (false, false));
    assert_eq!(shown(repeat(json!({}))), (true, true));
    assert_eq!(
        shown(repeat(json!({ "frequency": "daily" }))),
        (true, false)
    );
    assert_eq!(
        shown(repeat(json!({ "placement": "backlog" }))),
        (true, false)
    );
    let fixed = json!({ "fixed_dates": [{ "month": 4, "day": 1 }] });
    assert_eq!(shown(repeat(fixed)), (false, false));
}

#[test]
fn another_frequency_takes_only_what_it_can_have() {
    let mondays = repeat(json!({ "day_of_week": ["monday"] }));
    for (to, interval) in [
        (RecurrenceFrequency::Monthly, 1),
        (RecurrenceFrequency::Daily, 2),
    ] {
        let mut turned = mondays.clone();
        turned.turn(Some(to), &vikunja());
        let rule = turned.rule().unwrap();
        assert_eq!((rule.interval, rule.day_of_week), (interval, None));
    }
}

#[test]
fn back_at_every_week_it_falls_on_its_days_again() {
    let mondays = repeat(json!({ "day_of_week": ["monday"] }));
    let mut turned = mondays.clone();
    turned.turn(Some(RecurrenceFrequency::Monthly), &RepeatTakes::default());
    turned.turn(Some(RecurrenceFrequency::Weekly), &RepeatTakes::default());
    assert_eq!(turned, mondays);
}

#[test]
fn an_interval_longer_than_a_year_can_stay() {
    let most = |interval: u32| {
        let shown = repeat(json!({ "interval": interval })).shown(&RepeatTakes::default());
        shown.interval.unwrap().most
    };
    assert_eq!((most(2), most(730)), (365, 730));
}

#[test]
fn an_end_on_a_date_starts_with_one() {
    let day = |month, day| NaiveDate::from_ymd_opt(2026, month, day).unwrap();
    let ends = |mut repeat: TaskRepeat| {
        repeat.end(RepeatEnds::OnDate, day(8, 3));
        (repeat.ends, repeat.until)
    };
    let on = |date| (RepeatEnds::OnDate, Some(date));
    let daily = json!({ "frequency": "daily", "interval": 1 });
    assert_eq!(ends(repeat(daily)), on(day(8, 12)));
    // One that ended after three turns is not cut short by them.
    let three = json!({ "interval": 1, "end": { "type": "after", "occurrences": 3 } });
    assert_eq!(ends(repeat(three)), on(day(10, 5)));
    let named = json!({ "end": { "type": "on_date", "date": "2026-09-01" } });
    let mut named = repeat(named);
    named.end(RepeatEnds::Never, day(8, 3));
    assert_eq!(named.rule().unwrap().end, Some(RecurrenceEnd::Never));
    assert_eq!(ends(named), on(day(9, 1)), "it is remembered");
    let at_once = json!({ "placement": "backlog", "interval": 0 });
    assert!(ends(repeat(at_once)).1.is_some());
}

#[test]
fn the_days_stand_in_the_order_of_the_week() {
    use Weekday::{Friday, Monday, Sunday};
    let mut repeat = repeat(json!({}));
    repeat.fall_on(vec![Sunday, Friday, Monday, Friday]);
    assert_eq!(repeat.weekdays, [Monday, Friday, Sunday]);
}

#[test]
fn a_number_counts_once_it_is_one() {
    let typed = |text| number_typed(text, 1, 365);
    assert_eq!(typed(" 12 "), Some(12));
    assert_eq!(typed("400"), Some(365));
    assert_eq!(typed("99999999999"), Some(365));
    for none in ["", "0", "-3", "1.5", "+4", "x"] {
        assert_eq!(typed(none), None, "{none}");
    }
    assert_eq!(number_typed("0", 0, 365), Some(0));
}
