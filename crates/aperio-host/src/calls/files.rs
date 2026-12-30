//! Calendar files: opening one, and its events on their way into a calendar.

use cal_core::file_import::{label, not_read_words, skipped_words};
use cal_core::import_into::FileIntoCalendar;
use cal_core::message::{key, Message};
use cal_core::question::{Said, Step};
use cal_core::{FileImport, ImportedEvent};
use host_core::event_import::{EventsImported, EventsToImport};
use host_core::file_import::{import_base64, import_file, import_formats, ImportFormat};
use host_core::invitation_reply::ReplyOutcome;
use plugin_core::FALLBACK_LANG;
use serde::{Deserialize, Serialize};

use crate::call::host_calls;
use crate::{Host, HostError};

host_calls! { FileCalls, host;
    /// The files this build can import, named in `lang`.
    Short file_import_formats(lang: String) -> Vec<ImportFormat> =
        Ok::<_, HostError>(import_formats(&host.plugin_manager, &lang));
    /// What is in a calendar file, and what there is to say of it. The answers of guests in
    /// it are entered at their meetings.
    Send open_calendar_file(file: CalendarFile) -> FileOpened =
        Ok::<_, HostError>(host.open_file(file).await);
    /// What events of a file become in a calendar. `language`: the one calendars are named in.
    Lookup look_into_calendar(
        calendar_id: String,
        events: Vec<ImportedEvent>,
        language: String,
    ) -> FileIntoCalendar =
        host.event_moves().look_into(&calendar_id, &events, &language).await;
    /// Create events of a file in a calendar: what comes back is the question before it, or
    /// what became of them.
    Send import_events(events: EventsToImport, said: Said) -> Step<EventsImported> =
        Ok::<_, HostError>(host.event_moves().import(&events, &said).await);
}

/// A calendar file somebody opened.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct CalendarFile {
    /// What it is called; that of its path where this is left out.
    #[serde(default)]
    pub name: Option<String>,
    pub from: FileFrom,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum FileFrom {
    Path(String),
    /// Its bytes in Base64, where it came without a path.
    Content(String),
}

/// What a calendar file holds.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct FileOpened {
    pub events: Vec<EventInFile>,
    /// What became of the answers in it, and what of it is not imported. Without an event also
    /// why there is none.
    pub said: Message,
    /// It brought nothing at all.
    pub in_vain: bool,
}

/// One event of a file.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventInFile {
    pub event: ImportedEvent,
    /// Its title, when it is, and whether it repeats.
    pub label: Message,
}

impl Host {
    async fn open_file(&self, file: CalendarFile) -> FileOpened {
        let CalendarFile { name, from } = file;
        let of_path = |path: &str| path.rsplit(['/', '\\']).next().map(str::to_owned);
        let name = name.or_else(|| match &from {
            FileFrom::Path(path) => of_path(path),
            FileFrom::Content(_) => None,
        });
        let name = name.unwrap_or_default();
        let plugins = &self.plugin_manager;
        let read = match &from {
            FileFrom::Path(path) => import_file(plugins, std::path::Path::new(path)).await,
            FileFrom::Content(content) => import_base64(plugins, &name, content).await,
        };
        let FileImport {
            events,
            skipped,
            replies,
        } = match read {
            Ok(read) => read,
            Err(err) => {
                tracing::warn!(%err, "a file could not be imported");
                return FileOpened::in_vain(not_read_words(&name, &err));
            }
        };
        let answers = match replies.is_empty() {
            true => Vec::new(),
            false => self.apply_replies(replies).await,
        };
        let count = u32::try_from(events.len()).unwrap_or(u32::MAX);
        let mut said = Message::default();
        if count > 1 {
            let holds = key("fileImport.list.summary").with("file", name.as_str());
            said = said.then(holds.with("count", count));
        }
        said = answers
            .iter()
            .map(ReplyOutcome::said)
            .fold(said, Message::then);
        let is_in_vain = events.is_empty() && answers.is_empty();
        if is_in_vain {
            said = said.then(key("fileImport.nothing").with("file", name.as_str()));
        }
        if let Some(skipped) = skipped_words(&skipped) {
            said = said.then(skipped);
        }
        if !events.is_empty() && !self.takes_events().await {
            return FileOpened::in_vain(said.then(key("fileImport.noCalendar")));
        }
        let events = events.into_iter().map(|event| EventInFile {
            label: label(&event),
            event,
        });
        FileOpened {
            events: events.collect(),
            said,
            in_vain: is_in_vain,
        }
    }

    /// Whether anything can be written into any calendar.
    async fn takes_events(&self) -> bool {
        let reads = self.reads();
        let calendars = reads.calendars(&self.plugin_manager, FALLBACK_LANG);
        match calendars.await {
            Ok(calendars) => calendars.iter().any(|row| !row.inner.read_only),
            Err(err) => {
                tracing::warn!(%err, "nobody knows whether a calendar takes events");
                true
            }
        }
    }
}

impl FileOpened {
    fn in_vain(said: Message) -> Self {
        Self {
            events: Vec::new(),
            said,
            in_vain: true,
        }
    }
}
