//! What an older build wrote down is still read: an update must not turn the changes that wait
//! into ones you can only discard.

use serde_json::Value;

use super::*;

/// What a build of each [`VERSION`] wrote, every field of it filled. One that was released is
/// never edited: where it is not read any more, the version goes up, [`Kept::read`] lifts the
/// older form, and the new one gets a file of its own.
const WRITTEN: [&str; VERSION as usize] = [include_str!("written/v1.json")];

#[derive(serde::Deserialize)]
struct Build {
    kinds: Vec<String>,
    task: Sample,
    contact: Sample,
    event: Sample,
    meeting: Sample,
}

#[derive(serde::Deserialize)]
struct Sample {
    item: Value,
    fields: Vec<String>,
}

/// Read as an edit and as a deletion, and nothing of it is lost.
fn reads<T: KeptItem>(sample: &Sample, edit: OperationKind, deletion: OperationKind) {
    let item = sample.item.to_string();
    let row = |target: Option<String>, fields: &[String]| Written {
        base: item.clone(),
        target,
        fields: json(&fields).unwrap(),
    };
    let edited = Change::<T>::read(edit, &row(Some(item.clone()), &sample.fields));
    let edited = edited.unwrap_or_else(|| panic!("{} is not read", edit.word()));
    assert_eq!(edited.fields.len(), sample.fields.len());
    let again: Value = serde_json::from_str(&edited.written().unwrap().base).unwrap();
    for (name, value) in sample.item.as_object().unwrap() {
        assert_eq!(&again[name], value, "{name} of {}", edit.word());
    }
    let deleted = Change::<T>::read(deletion, &row(None, &[]));
    assert!(deleted.is_some(), "{} is not read", deletion.word());
}

#[test]
fn what_every_version_wrote_is_read() {
    use OperationKind as Kind;
    for written in WRITTEN {
        let build: Build = serde_json::from_str(written).unwrap();
        for kind in &build.kinds {
            assert!(Kind::from_word(kind).is_some(), "{kind} is not known");
        }
        reads::<Task>(&build.task, Kind::EditTask, Kind::DeleteTask);
        reads::<Contact>(&build.contact, Kind::EditContact, Kind::DeleteContact);
        reads::<Event>(&build.event, Kind::EditEvent, Kind::DeleteEvent);
        reads::<BookedMeeting>(&build.meeting, Kind::EditMeeting, Kind::DeleteMeeting);
    }
}
