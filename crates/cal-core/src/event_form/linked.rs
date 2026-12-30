//! A meeting that is made, taken over or removed while its event is open in an editor. Each of
//! these is a save of its own, which puts the meeting's lines into the stored event or takes
//! them out. Of its texts only what that save changed comes into the form.

use super::*;
use crate::event_edit::is_override;

/// The form, and what it is open on, after such a save.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventFormLinked {
    pub form: EventForm,
    pub on: EventFormOn,
}

type Texts<'a> = (Option<&'a str>, Option<&'a str>);

fn texts_of(event: &Event) -> Texts<'_> {
    (event.location.as_deref(), event.description.as_deref())
}

/// `event` with the texts of `saved`. Its other fields stay as they were opened: measured
/// from the texts before, the link would pass for a change another device made, and one you
/// take out for a field left alone.
fn with_texts(event: &Event, saved: &Event) -> Event {
    Event {
        location: saved.location.clone(),
        description: saved.description.clone(),
        ..event.clone()
    }
}

/// The form once `saved` came back from making or removing a meeting: the event it is open
/// on, its series, or the one occurrence shown. `of_series`: the meeting was that of the whole
/// series, whichever of them came back.
#[must_use]
pub fn event_form_linked(
    form: &EventForm,
    saved: &Event,
    of_series: bool,
    given: &EventFormGiven,
) -> EventFormLinked {
    let EventFormOn::Stored {
        shown,
        slot,
        series,
        is_scope_asked,
        knows_private,
    } = &given.on
    else {
        return EventFormLinked {
            form: form.clone(),
            on: given.on.clone(),
        };
    };
    let is_occurrence = is_override(saved);
    // An occurrence with texts of its own keeps them when its series is saved.
    let is_apart = is_override(shown)
        || (series.as_ref()).is_some_and(|series| texts_of(series) != texts_of(shown));
    let now = match is_occurrence || !is_apart {
        true => with_texts(shown, saved),
        false => shown.clone(),
    };
    let is_in_series = !is_occurrence || (of_series && !is_apart);
    let (from, to) = (texts_of(shown), texts_of(&now));
    EventFormLinked {
        form: EventForm {
            location: place_with_link(&form.location, from.0, to.0),
            description: text_with_link(&form.description, from.1, to.1),
            ..form.clone()
        },
        on: EventFormOn::Stored {
            series: series.as_ref().map(|series| match is_in_series {
                true => with_texts(series, saved),
                false => series.clone(),
            }),
            shown: now,
            slot: *slot,
            is_scope_asked: *is_scope_asked,
            knows_private: *knows_private,
        },
    }
}

impl Form<'_> {
    /// The series an occurrence is shown of, where the save reaches it.
    fn series_reached(&self) -> Option<(&Event, &Event)> {
        let shown = self.given.shown().filter(|_| !self.is_one_occurrence())?;
        Some((shown, self.given.series()?))
    }

    /// The place and the description to save. The link of one occurrence is not that of its
    /// series, nor is it gone from there with it.
    pub(super) fn texts(&self) -> (String, String) {
        let EventForm {
            location,
            description,
            ..
        } = self.held;
        let Some((shown, series)) = self.series_reached() else {
            return (location.clone(), description.clone());
        };
        let (from, to) = (texts_of(shown), texts_of(series));
        (
            place_with_link(location, from.0, to.0),
            text_with_link(description, from.1, to.1),
        )
    }

    /// The row a save measures its changes from.
    pub(super) fn opened_on(&self) -> Option<Event> {
        match self.series_reached() {
            Some((shown, series)) => Some(with_texts(shown, series)),
            None => self.given.shown().cloned(),
        }
    }
}

/// The place once the link went from `before` to `after`. One typed meanwhile stays: people
/// sit there.
fn place_with_link(typed: &str, before: Option<&str>, after: Option<&str>) -> String {
    match typed == before.unwrap_or_default() {
        true => after.unwrap_or_default().to_owned(),
        false => typed.to_owned(),
    }
}

/// The description once the lines of a meeting went from `before` to `after`. Of a text typed
/// meanwhile only those change: the ones that came stand under it, as they do in the event,
/// and the ones that went are taken out wherever they stand by now.
fn text_with_link(typed: &str, before: Option<&str>, after: Option<&str>) -> String {
    let (before, after) = (before.unwrap_or_default(), after.unwrap_or_default());
    if typed == before {
        return after.to_owned();
    }
    let (had, has) = (lines_of(before), lines_of(after));
    let came = without(&has, &had);
    let went = without(&had, &has);
    let mut text = typed.to_owned();
    if !went.is_empty() {
        let lines: Vec<_> = typed.lines_kept().collect();
        text = without(&lines, &went).join("\n");
        while text.contains("\n\n\n") {
            text = text.replace("\n\n\n", "\n\n");
        }
        text = text.trim_start_matches('\n').to_owned();
        text = text.strip_suffix('\n').unwrap_or(&text).to_owned();
    }
    if came.is_empty() {
        return text;
    }
    let came = came.join("\n");
    if text.trim().is_empty() {
        return came;
    }
    // What was typed stays to the letter, a space at its end too: more is to follow it.
    let breaks = text.len() - text.trim_end_matches('\n').len();
    let missing = "\n".repeat(2_usize.saturating_sub(breaks));
    format!("{text}{missing}{came}")
}

trait Lines {
    /// Every line, the empty one at the end too, which `str::lines` leaves out.
    fn lines_kept(&self) -> impl Iterator<Item = &str>;
}

impl Lines for str {
    fn lines_kept(&self) -> impl Iterator<Item = &str> {
        self.split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
    }
}

fn lines_of(text: &str) -> Vec<&str> {
    let lines = text.lines().map(str::trim_end);
    lines.filter(|line| !line.is_empty()).collect()
}

/// `lines` less each line of `gone`, once.
fn without<'a>(lines: &[&'a str], gone: &[&str]) -> Vec<&'a str> {
    let mut left = gone.to_vec();
    let mut lines = lines.to_vec();
    lines.retain(|line| {
        let at = left.iter().position(|gone| *gone == line.trim_end());
        at.map(|at| left.swap_remove(at)).is_none()
    });
    lines
}

#[cfg(test)]
#[path = "linked_tests.rs"]
mod tests;
