//! `plugin.json` parser — DESIGN.md §20.4.
//!
//! Every plugin (bundled or community) ships its descriptor as a
//! sibling `plugin.json` file next to the platform shared
//! libraries. The manager reads this BEFORE attempting to dlopen
//! the binary so an obvious mismatch (wrong ABI, app too old) is
//! caught without ever loading code into the process.
//!
//! Example (from DESIGN.md):
//!
//! ```json
//! {
//!   "id": "com.example.myplugin",
//!   "name": "Mein Kalender-Plugin",
//!   "version": "1.0.0",
//!   "plugin_type": "adapter",
//!   "capabilities": ["calendar"],
//!   "abi_version": 1,
//!   "min_app_version": "1.0.0",
//!   "author": "Max Mustermann",
//!   "description": "Verbindet sich mit XY-Kalender"
//! }
//! ```
//!
//! Required fields: `id`, `name`, `version`, `plugin_type`,
//! `abi_version`, `min_app_version`, and for an adapter the
//! `capabilities`. Everything else is optional.
//!
//! Plugin signing — per the project decision recorded at P0 plan
//! time — is intentionally NOT implemented in this phase. Every
//! plugin is treated as unsigned and the install dialog always
//! surfaces the §20.7 warning.

use std::collections::BTreeMap;
use std::path::Path;

use cal_core::pace::LONGEST_GAP_MS;
use cal_core::task_form::TaskListTakes;
use cal_core::task_repeat::RepeatTakes;
use cal_core::{KeepsReminders, RecurrenceFrequency};
use serde::{Deserialize, Serialize};

use crate::account_schema::AccountSchema;
use crate::capability::Capability;
use crate::error::{PluginError, PluginResult};
use crate::plugin_type::PluginType;
use crate::strings::StringCatalogue;
use crate::version::{check_abi_version, check_min_app_version};

/// Filename the manager looks for next to a plugin's shared library.
pub const MANIFEST_FILENAME: &str = "plugin.json";

fn all_frequencies() -> Vec<RecurrenceFrequency> {
    use RecurrenceFrequency::*;
    vec![Daily, Weekly, Monthly, Yearly]
}

fn yes() -> bool {
    true
}

/// What a calendar adapter keeps of an event's reminders beyond one before
/// or at the start, which every calendar provider keeps (TODO B7 222). The
/// editors offer a kind only where it arrives, and where it is
/// written anyway — a copy, an import, an attached default — the adapter
/// leaves it out rather than fail the write.
///
/// Every flag defaults to `false`, the opposite of
/// [`RecurrenceCapabilities`]: a provider that refuses such a reminder fails
/// the whole create, so an absent manifest must not unlock it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ReminderCapabilities {
    /// Keeps a reminder AFTER the start ("10 minutes after the start"; RFC
    /// 5545 a positive `TRIGGER`), and with it an all-day reminder at a clock
    /// time on the day itself ("On the day, 09:00"). CalDAV and iCloud do,
    /// and Aperio's own store; Google, Exchange and Outlook count only
    /// minutes before the start.
    #[serde(default)]
    pub after_start: bool,
    /// Keeps a reminder relative to the END ("5 minutes before the end"; RFC
    /// 5545 `TRIGGER;RELATED=END`). CalDAV and iCloud do, and Aperio's own
    /// store; Google, Exchange and Outlook count every reminder from the
    /// start, and the phone's calendar keeps no reminders at all.
    #[serde(default)]
    pub before_end: bool,
    /// Keeps only ONE reminder before or at the start of an event — Exchange
    /// and Outlook store a single "minutes before" reminder, 0 included, and
    /// the adapter writes the first such one it is handed and leaves out the
    /// rest. The editors, moving, copying and importing appointments, and the
    /// calendar settings ask before a second one is written (Toni, 2026-11-30:
    /// "Zweite Exchange-Erinnerung"). `false` where the manifest says nothing:
    /// an unknown adapter is never asked about.
    #[serde(default)]
    pub one_before_start: bool,
}

/// Which recurrence shapes a calendar adapter can faithfully
/// round-trip. Declared (optionally) in `plugin.json` so the
/// EventDialog can grey out options the source can't store — e.g.
/// EWS has no yearly interval, so it omits `yearly` from
/// `interval_frequencies`.
///
/// **Permissive by default**: every field defaults to "fully
/// supported", and the whole struct defaults to "everything" when
/// the manifest omits the `recurrence` block entirely. A plugin
/// author therefore only spells out what they *restrict* — a one-
/// line override like `{"interval_frequencies": ["daily","weekly",
/// "monthly"]}` keeps all the other axes at full support. That
/// keeps the common case (full RFC-5545) zero-config and existing
/// manifests working unchanged.
///
/// A key it does not know refuses the manifest: the time zones a calendar
/// keeps moved to the calendar itself (`cal_core::Calendar::time_zones`,
/// DESIGN-event-time-zone.md, T8), and a `time_zones` left here would
/// otherwise vanish without a word, reading every zone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct RecurrenceCapabilities {
    /// Frequencies offered in the "Repeat" dropdown.
    #[serde(default = "all_frequencies")]
    pub frequencies: Vec<RecurrenceFrequency>,
    /// Frequencies whose INTERVAL (>1) the source can store. EWS
    /// drops `yearly` here — its AbsoluteYearly/RelativeYearly
    /// patterns carry no Interval element.
    #[serde(default = "all_frequencies")]
    pub interval_frequencies: Vec<RecurrenceFrequency>,
    /// Relative monthly ("third Wednesday") — BYDAY=Nxx on MONTHLY.
    #[serde(default = "yes")]
    pub relative_monthly: bool,
    /// Relative yearly ("first Friday of March").
    #[serde(default = "yes")]
    pub relative_yearly: bool,
    /// The fifth of a weekday in a month ("the fifth Sunday"), where the
    /// relative shapes above are stored. Exchange and Microsoft 365 count to
    /// the fourth and know the last, so they set this `false`: a series that
    /// starts on the 29th to the 31st is then offered "the last Sunday" only.
    #[serde(default = "yes")]
    pub fifth_weekday: bool,
    /// Weekly weekday picker (BYDAY on WEEKLY).
    #[serde(default = "yes")]
    pub weekly_byday: bool,
    /// An explicit monthly day-of-month can be stored. Vikunja's monthly
    /// recurrence repeats on the task's due-date day implicitly and can't
    /// take a separate day number, so it sets this `false`; the task UI
    /// then disables the "day of month" field. Calendar events always
    /// store BYMONTHDAY, so the default stays `true`.
    #[serde(default = "yes")]
    pub monthly_day_of_month: bool,
    /// COUNT end mode ("after N occurrences").
    #[serde(default = "yes")]
    pub count: bool,
    /// UNTIL end mode ("until a date").
    #[serde(default = "yes")]
    pub until: bool,
    /// The adapter creates a series with deleted occurrences without them, and
    /// removes them again one by one after it, in steps that can take up to
    /// half a minute (decisions 202, 227): the provider does not take them with
    /// the series, or Aperio does not trust how it takes them. Changed
    /// occurrences it takes ([`Self::takes_changed_occurrences`]) are written
    /// in the same steps, which then can take up to a minute. The surfaces
    /// show a "please wait" dialog while such a series is created (265).
    ///
    /// The one axis that defaults to `false`: it says how a write behaves, not
    /// a shape the source restricts, and a provider that takes every deletion
    /// with the series itself — RFC 5545 — writes it in one request.
    #[serde(default)]
    pub deletions_in_steps: bool,
    /// The calendar stores a series' end as a date, counted whole on the
    /// series' clock (Exchange: live round 10a). Aperio then counts an
    /// unflagged `…T235959Z`, which the 105a guard would read as a cut,
    /// through its own date, and settles such an end on this fact before it
    /// is moved or carried (DESIGN-series-time-zone.md, 140a;
    /// `cal_core::written_end_day`).
    ///
    /// Defaults to `false`, as `deletions_in_steps`: it says how the store
    /// counts, not a shape the source restricts.
    #[serde(default)]
    pub ends_by_date: bool,
    /// The adapter creates a series together with the occurrences that were
    /// changed on their own (`cal_core::NewEvent::changed_occurrences`), all
    /// of them or nothing: in one write, as CalDAV, where they lie in the
    /// series' own resource, or in steps ([`Self::deletions_in_steps`]), as
    /// Exchange and Google. A move, a copy and a duplicate then keep them; one
    /// written in steps, those that are not over before today and that the
    /// new series has an occurrence for. Elsewhere they are back at their
    /// usual time in the new series, and the surfaces ask before that.
    ///
    /// Defaults to `false`: an adapter that does not know the rows would drop
    /// them, and nobody would be asked.
    #[serde(default)]
    pub takes_changed_occurrences: bool,
}

impl Default for RecurrenceCapabilities {
    fn default() -> Self {
        Self {
            frequencies: all_frequencies(),
            interval_frequencies: all_frequencies(),
            relative_monthly: true,
            relative_yearly: true,
            fifth_weekday: true,
            weekly_byday: true,
            monthly_day_of_month: true,
            count: true,
            until: true,
            deletions_in_steps: false,
            ends_by_date: false,
            takes_changed_occurrences: false,
        }
    }
}

/// Which task-organisation features a `tasks`-capable adapter can
/// faithfully round-trip. Declared (optionally) in `plugin.json` so
/// the task UI can show / grey-out the right affordances — e.g.
/// Vikunja and Todoist nest their projects, Google Tasks keeps flat
/// lists; Todoist groups tasks into sections, the others don't.
///
/// Defaults track what cal-core models *natively* rather than the
/// richest backend: a backend that omits the block (or a field) is
/// assumed flat-but-with-subtasks — the shape the local store and
/// most simple adapters have. Each backend then widens (Vikunja:
/// `nested_projects` + `sections`) or narrows (a step-only backend:
/// `subtasks` with `max_subtask_depth = 1`).
/// How a task adapter adds members to a list (DESIGN §9.7): by searching
/// a user directory (Vikunja) or by inviting a raw email address
/// (Todoist). Drives which control the members dialog renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum MemberAddMethod {
    /// Search the instance/workspace directory and pick a user.
    #[default]
    Search,
    /// Type a raw email address to invite (pending until accepted).
    Email,
}

// How many people a task adapter can hold on one task lives in `cal-core`
// now (`cal_core::TaskAssignment`): the rule that trims a task's assignees to
// it is the core's, and the manifest keeps naming the same three values.
pub use cal_core::TaskAssignment;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskCapabilities {
    /// Task lists (projects) nest into a tree. Flat backends leave
    /// this `false`; the UI then renders a depth-0 forest.
    #[serde(default)]
    pub nested_projects: bool,
    /// Tasks can carry subtasks (`Task.parent_id`). cal-core models
    /// this natively, so it defaults to `true`.
    #[serde(default = "yes")]
    pub subtasks: bool,
    /// Maximum subtask nesting depth. `None` = unlimited. Backends
    /// that only do one level (Google Tasks) set `Some(1)`.
    #[serde(default)]
    pub max_subtask_depth: Option<u32>,
    /// Tasks can be grouped into sections within a container
    /// (Todoist sections, Vikunja buckets).
    #[serde(default)]
    pub sections: bool,
    /// The adapter can create / rename / delete sections at the source
    /// (Todoist sections, Vikunja kanban buckets). Defaults `false`; the
    /// UI gates the section create/rename/delete controls on it. Coloring
    /// a section is independent — it's always a local override, so it's
    /// offered wherever `sections` is true.
    #[serde(default)]
    pub manageable_sections: bool,
    /// Deleting a section at the source deletes the tasks in it (Todoist). Elsewhere they
    /// stay, in none. Asked about before, so an adapter that says nothing where this is so
    /// has its user lose tasks unwarned.
    #[serde(default)]
    pub deletes_tasks_with_section: bool,
    /// Tasks support a recurrence rule.
    #[serde(default = "yes")]
    pub task_recurrence: bool,
    /// The source can store the "in progress" status as a distinct state.
    /// Backends with only open/done (Google Tasks, Vikunja, Todoist) set
    /// this `false`: an `in_progress` write collapses to `open` on
    /// read-back, so the UI skips the auto-schedule-to-today a "started"
    /// task would otherwise trigger (a status that can't stick shouldn't
    /// move the date). Defaults `true` — cal-core-native: local, CalDAV
    /// and Exchange all keep it.
    #[serde(default = "yes")]
    pub supports_in_progress: bool,
    /// A task can be moved to a different container. Todoist defers
    /// cross-project moves, so it sets this `false`.
    #[serde(default = "yes")]
    pub move_between_projects: bool,
    /// ONE occurrence of a repeating task can be moved to an arbitrary day
    /// and stay there.
    ///
    /// False where the source treats the due date as the SERIES anchor rather
    /// than a property of the occurrence — iOS Reminders does, so writing an
    /// arbitrary date to a repeating reminder is not a supported edit and the
    /// value simply does not survive the round trip. It failed silently: the
    /// day-start carry-over reported success, the reminder kept its old date,
    /// and the day it had been carried to went on showing a read-only preview
    /// with no checkbox.
    ///
    /// Where this is false, a caller that wants to move a single occurrence
    /// puts the series on its first turn from the wanted day on
    /// (`cal_core::day_start::day_for`), which is what the source can
    /// actually do; nothing is moved there without being asked for.
    ///
    /// Defaults `true`: every cal-core-native backend stores the date per
    /// task, so only the odd one out has to say so.
    #[serde(default = "yes")]
    pub reschedule_single_occurrence: bool,
    /// The source can store a TIME OF DAY on a task's dates, not just the day.
    ///
    /// False where the backend keeps whole days and normalises anything finer
    /// away: Google Tasks documents that only date information is recorded,
    /// and an Exchange task's dates are specified as a local date whose time
    /// MUST be midnight.
    ///
    /// It is declared because the loss is otherwise SILENT. The editor offered
    /// a time, the write succeeded, the server dropped it, and the next refresh
    /// quietly returned a task with no time — no error anywhere, and the user
    /// only finds out by noticing the time is gone. Where this is false the UI
    /// does not offer the control at all.
    ///
    /// Defaults `true`: cal-core-native backends (local, CalDAV, Vikunja,
    /// Todoist, the device's own reminder store) all keep the time, so only the
    /// ones that cannot have to say so.
    #[serde(default = "yes")]
    pub task_time_of_day: bool,
    /// The source can store the END of a task's planned block, so a task can
    /// occupy a span in the calendar rather than a point
    /// (`Task::scheduled_end_time`).
    ///
    /// Unlike `task_time_of_day` this defaults to `false` and is opted INTO,
    /// because a span is the rarer shape: only the local store, CalDAV
    /// (`DURATION`), Vikunja (`end_date`) and Todoist (`duration`) have
    /// anywhere to put one. A new adapter that says nothing is taken at its
    /// word rather than credited with a field it would silently drop.
    #[serde(default)]
    pub task_span: bool,
    /// The source keeps ONE date per task: a deadline is stored as the planned
    /// day and comes back as that. Google Tasks has a single `due` for both.
    ///
    /// A change that waits is kept the way the source will give it back
    /// (`cal_core::task_diff::on_one_date`). Kept as a deadline, it would be
    /// laid over the planned day the source shows, which then wins, and your
    /// date would be lost without a word.
    ///
    /// Defaults `false`: every other source has a place for each of the two.
    #[serde(default)]
    pub one_task_date: bool,
    /// The adapter can create new task lists (projects) at the source.
    /// Defaults `false` — an adapter opts in once it implements
    /// `TasksFeature::create_task_list`; the UI gates its "new list in
    /// this account" affordance on it.
    #[serde(default)]
    pub create_lists: bool,
    /// The adapter can delete task lists at the source. Same opt-in
    /// shape as `create_lists`.
    #[serde(default)]
    pub delete_lists: bool,
    /// The adapter can manage a list's membership/sharing (the sidebar's
    /// "manage members" entry + the members dialog). Vikunja + Todoist
    /// opt in; flat/personal backends (local, Google Tasks) leave it
    /// `false` so the UI doesn't offer a control they can't fulfil.
    #[serde(default)]
    pub manageable: bool,
    /// How members are added when `manageable`: by user-directory search
    /// (Vikunja) or by raw-email invite (Todoist). Drives the members
    /// dialog's add control; ignored when `manageable` is `false`.
    #[serde(default)]
    pub member_add_by: MemberAddMethod,
    /// How many people a task on this source can be assigned to. Drives
    /// whether the editor offers the assignee picker at all and, when it
    /// does, whether it lets the user pick more than one. See
    /// [`TaskAssignment`] for why the limit is declared rather than
    /// discovered.
    #[serde(default)]
    pub task_assignment: TaskAssignment,
    /// Which recurrence shapes this adapter can store for tasks (mirrors
    /// the calendar side's per-account recurrence caps). Absent → full
    /// support, so the task recurrence editor offers everything. A backend
    /// with a simpler model narrows it — Vikunja stores a plain interval
    /// (`repeat_after` seconds) plus a monthly mode, so it drops yearly,
    /// the weekday picker, an explicit day-of-month and the COUNT / UNTIL
    /// end modes; the editor greys those out instead of dropping them
    /// silently on save.
    #[serde(default)]
    pub recurrence: RecurrenceCapabilities,
}

impl Default for TaskCapabilities {
    fn default() -> Self {
        Self {
            nested_projects: false,
            subtasks: true,
            max_subtask_depth: None,
            sections: false,
            manageable_sections: false,
            deletes_tasks_with_section: false,
            task_recurrence: true,
            supports_in_progress: true,
            move_between_projects: true,
            reschedule_single_occurrence: true,
            task_time_of_day: true,
            task_span: false,
            one_task_date: false,
            create_lists: false,
            delete_lists: false,
            manageable: false,
            member_add_by: MemberAddMethod::Search,
            task_assignment: TaskAssignment::None,
            recurrence: RecurrenceCapabilities::default(),
        }
    }
}

impl From<&ReminderCapabilities> for KeepsReminders {
    fn from(can: &ReminderCapabilities) -> Self {
        Self {
            after_start: can.after_start,
            before_end: can.before_end,
        }
    }
}

impl From<&RecurrenceCapabilities> for RepeatTakes {
    fn from(can: &RecurrenceCapabilities) -> Self {
        Self {
            frequencies: can.frequencies.clone(),
            interval_frequencies: can.interval_frequencies.clone(),
            weekly_byday: can.weekly_byday,
            monthly_day_of_month: can.monthly_day_of_month,
            relative_monthly: can.relative_monthly,
            relative_yearly: can.relative_yearly,
            fifth_weekday: can.fifth_weekday,
            count: can.count,
            until: can.until,
        }
    }
}

impl From<&TaskCapabilities> for TaskListTakes {
    fn from(can: &TaskCapabilities) -> Self {
        Self {
            subtasks: can.subtasks,
            sections: can.sections,
            task_recurrence: can.task_recurrence,
            move_between_projects: can.move_between_projects,
            task_time_of_day: can.task_time_of_day,
            task_span: can.task_span,
            task_assignment: can.task_assignment,
            recurrence: RepeatTakes::from(&can.recurrence),
        }
    }
}

/// One file format a plugin reads for an import.
///
/// Named like every other label a manifest declares: verbatim text plus an
/// optional key into [`PluginManifest::strings`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileImportFormat {
    /// Stable within the plugin; the host hands it back on the import call,
    /// so one plugin can read several formats.
    pub id: String,
    /// What the format is called, as the open dialog's filter names it.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_key: Option<String>,
    /// File name extensions, lower case and without the dot (`"ics"`).
    pub extensions: Vec<String>,
    /// Media types the phone's share sheet names the file by
    /// (`"text/calendar"`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mime_types: Vec<String>,
}

/// What one adapter kind is called, in the plugin's own words.
///
/// Same shape as every other label a manifest declares: verbatim text that
/// works with no catalogue at all, plus an optional key into
/// [`PluginManifest::strings`] that takes precedence when the plugin speaks the
/// reader's language.
///
/// Two names rather than one because the app has always had two, and they do
/// not derive from each other. The long one describes ("Exchange on-premise
/// (EWS)", "CalDAV (iCloud, Nextcloud, …)") and is what an account row and the
/// Add-account picker show; the short one identifies ("Exchange (EWS)",
/// "CalDAV") and is what a dense list of accounts shows. Trying to build the
/// long one out of the short one plus a parenthetical worked for most kinds and
/// broke on exactly the two that matter, so both are declared.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindName {
    /// The descriptive name. Used verbatim when [`Self::name_key`] resolves to
    /// nothing, which is the normal case for a plugin with no catalogue.
    pub name: String,

    /// Key into [`PluginManifest::strings`], taking precedence over
    /// [`Self::name`] — the same arrangement the account-field labels use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_key: Option<String>,

    /// The compact name, for surfaces that list many accounts at once. Absent
    /// means "the same as the descriptive one", which is the right answer for
    /// every kind whose name is just a product name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,

    /// Key into [`PluginManifest::strings`], taking precedence over
    /// [`Self::short_name`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_name_key: Option<String>,
}

/// What to call `kind`, resolved in `lang`: the descriptive name and the
/// compact one.
///
/// The manifest's [`PluginManifest::kind_names`] entry when it has one, and the
/// plugin's own [`PluginManifest::name`] when it does not — so a plugin that
/// serves a single adapter is nameable having written nothing extra. The
/// compact form falls back to the descriptive one, which is the right answer
/// for every kind whose name is simply a product name.
///
/// `strings` is the plugin's catalogue as the caller resolved it —
/// `PluginManager::strings_for` for a loaded plugin, the manifest's own
/// `strings` for one the host links in. Passed rather than read off the
/// manifest so the escape-hatch catalogue a plugin exports at runtime wins here
/// too, exactly as it does for account-field labels.
pub fn resolve_kind_name(
    manifest: &PluginManifest,
    strings: &StringCatalogue,
    kind: &str,
    lang: &str,
) -> (String, String) {
    let Some(entry) = manifest.kind_names.get(kind) else {
        return (manifest.name.clone(), manifest.name.clone());
    };
    let name = crate::resolve_label(Some(strings), entry.name_key.as_deref(), &entry.name, lang);
    // The verbatim short name is optional and so is its key, and either alone
    // is enough. A key with no verbatim partner is a plugin that translated the
    // short form and had no English to write — the shape the account-field
    // hints already allow — so the descriptive name stands in only when NEITHER
    // resolves.
    let short = match (entry.short_name.as_deref(), entry.short_name_key.as_deref()) {
        (None, None) => name,
        (verbatim, key) => {
            let resolved =
                crate::resolve_label(Some(strings), key, verbatim.unwrap_or_default(), lang);
            if resolved.is_empty() {
                name
            } else {
                resolved
            }
        }
    };
    (name.to_string(), short.to_string())
}

/// One account-bearing adapter a loaded plugin serves.
///
/// What a connect picker needs and nothing more. It is assembled from the
/// manifests at call time rather than kept anywhere, so enabling or disabling a
/// plugin changes the answer immediately.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AdapterKindInfo {
    /// The value accounts of this adapter carry in `accounts.adapter_kind`.
    pub kind: String,
    /// Whether a NEW account of this kind may be offered.
    ///
    /// False for a kind a plugin only ADOPTED
    /// ([`PluginManifest::adopts_adapter_kinds`]). Such a kind is still listed
    /// here, and deliberately so: accounts that already carry it have to stay
    /// visible, groupable and repairable, and a screen that quietly dropped
    /// them would hide a working sync target with no way for the user to find
    /// out where it went. But nobody should be able to create another one — the
    /// adapter it belonged to is gone.
    ///
    /// So the rule for a caller is simply: filter on this wherever the surface
    /// CREATES something, and ignore it wherever the surface DESCRIBES what
    /// already exists.
    pub offered: bool,
    /// Whether an account of this kind ALREADY exists and cannot be created or
    /// deleted — the built-in store, and nothing else today.
    ///
    /// The companion to [`Self::offered`], because the two answer different
    /// questions and conflating them costs a feature either way. "May a user
    /// create one?" is `offered`, and it is false for the built-in store and
    /// for an adopted kind alike. "May a user CHOOSE this?" is a different
    /// matter: the built-in store can be picked as the place the dataset lives
    /// — it needs no account created, because its account is already there —
    /// while an adopted kind cannot, since the adapter that made its rows is
    /// gone.
    ///
    /// So a surface that creates filters on `offered`; a surface that offers a
    /// CHOICE among things that can already exist accepts `offered || implicit`.
    pub implicit: bool,
    /// Whether at most one account of this kind may exist
    /// ([`PluginManifest::single_instance`]).
    ///
    /// Unlike [`Self::implicit`], such an account does not exist until it is
    /// created, and it can be deleted. The host refuses a second one
    /// regardless of the surface; a picker may combine this with the accounts
    /// it already lists and lead to the existing one, as the phone's "This
    /// device" entry does (the only one today).
    #[serde(default)]
    pub single_instance: bool,
    /// What to call this kind, resolved in the language the caller asked for.
    ///
    /// From the owning manifest's [`PluginManifest::kind_names`] when it names
    /// the kind, and from the plugin's own [`PluginManifest::name`] when it
    /// does not. Either way it is a name a person can read: no caller has to
    /// hold a table of kind strings to render an account row, and no adapter
    /// needs an entry in the app's translation files to be nameable.
    pub name: String,
    /// Whether accounts of this adapter own calendars and task lists.
    pub owns_containers: bool,
    /// Whether it can be connected: it says what an account of it needs.
    pub declares_account_schema: bool,
    /// Whether connecting it involves a provider sign-in rather than a
    /// credential the user can type.
    ///
    /// The connect form gets this from the schema it already fetched. This
    /// field is for the places that must decide WITHOUT fetching one — an
    /// account list rendering a row per account, where the question is "can
    /// this account be repaired by pasting a new password, or does it have to
    /// go back through the browser?". Asking the manifest is what keeps that
    /// decision from being a list of provider names in the UI.
    pub declares_oauth: bool,

    /// Whether this adapter can be chosen as the sync target.
    pub can_sync: bool,
}

/// Parsed `plugin.json`. All fields are owned strings so the
/// manifest survives the file handle being dropped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginManifest {
    /// Stable reverse-DNS identifier, e.g.
    /// `"com.aperio.cal-adapter-local"`. Used as the primary key
    /// in the loaded-plugins map; two different shared libraries
    /// can't claim the same id.
    pub id: String,

    /// Human-readable display name. The plugin already localises
    /// it if it cares — host doesn't try to i18n this.
    pub name: String,

    /// SemVer string. Validated via [`crate::Version::parse`] at
    /// load time so the `compare` UI surface can show ordered
    /// numbers in the §20.9 "Plugin aktualisieren" dialog.
    pub version: String,

    /// Plugin-type tag. See [`PluginType`] for the canonical set.
    pub plugin_type: PluginType,

    /// Feature surface for `adapter` plugins — any subset of
    /// `["calendar", "tasks", "contacts", "sync", "videoconference"]`.
    /// Other plugin types MAY leave it absent.
    #[serde(default)]
    pub capabilities: Vec<Capability>,

    /// ABI version emitted by the plugin. MUST equal the host's
    /// [`crate::ABI_VERSION`]; checked at load time.
    pub abi_version: u32,

    /// Minimum Aperio version that can run this plugin. Compared
    /// against [`cal_core::VERSION`] via
    /// [`crate::check_min_app_version`].
    pub min_app_version: String,

    /// Optional author label for the Settings → Plugins panel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,

    /// Optional one-line description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,

    /// Which recurrence shapes this adapter can store, surfaced to
    /// the EventDialog so it can grey out unsupported options.
    /// Absent → [`RecurrenceCapabilities::default`] (full RFC-5545),
    /// so existing manifests and non-calendar plugins need no change.
    #[serde(default)]
    pub recurrence: RecurrenceCapabilities,

    /// What this adapter keeps of an event's reminders beyond those before
    /// the start, surfaced to the reminder editors so they offer only what
    /// arrives. Absent → [`ReminderCapabilities::default`]: nothing more,
    /// which is what Google, Exchange and Outlook can do.
    #[serde(default)]
    pub reminders: ReminderCapabilities,

    /// Which task-organisation features this adapter supports
    /// (nested projects, sections, subtasks, …), surfaced to the
    /// task UI. Absent → [`TaskCapabilities::default`] (flat lists
    /// with subtasks), so existing manifests and non-task plugins
    /// need no change.
    #[serde(default)]
    pub tasks: TaskCapabilities,

    /// What this plugin needs in order to have an account — the fields to ask
    /// for, which of them are secrets, and whether it signs in via OAuth. See
    /// [`AccountSchema`]. Absent means the host has no generic way to connect
    /// this plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<AccountSchema>,

    /// The value this plugin's accounts carry in `accounts.adapter_kind` — the
    /// short, stable routing key that identifies which adapter a row belongs
    /// to (`"caldav"`, `"webex"`, …).
    ///
    /// Declared here rather than enumerated in the host: this is the mapping
    /// that used to force an edit to the core before any adapter could exist.
    /// The host builds the reverse map by asking the loaded plugins.
    ///
    /// It is deliberately NOT the plugin id. The kind is persisted in every
    /// account row and travels in every sync payload, so it has to stay
    /// byte-stable for the life of the data; the plugin id is free to change
    /// when a plugin is renamed or re-homed. A new adapter is free to use its
    /// id as its kind — nothing stops it — but the two are separate promises.
    ///
    /// Absent for plugins whose accounts the host does not route this way
    /// (sync adapters live in `user_prefs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter_kind: Option<String>,

    /// At most one account of [`Self::adapter_kind`] in a database.
    ///
    /// For an adapter whose account stands for something there is only one
    /// of where Aperio runs: the phone's own calendars and reminders. A
    /// second account of it shows every calendar twice, and a write lands in
    /// whichever account last claimed the calendar. The host refuses to
    /// CREATE a second one, at every door that creates accounts
    /// (`host_core::accounts::create_account`); a picker can lead to the
    /// existing one instead, as the phone's "This device" entry does.
    ///
    /// A rule about creation only: rows that already exist, or that arrive
    /// by sync, are neither merged nor refused (a refused peer row would
    /// drop a real account). It covers the plugin's own kind; an adopted
    /// kind cannot be created anyway. Older hosts ignore it, so a plugin that
    /// relies on it raises `min_app_version`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub single_instance: bool,

    /// The least time between the beginnings of two calls for the same account,
    /// in milliseconds (E3, Toni 2026-12-19): what the provider's own limits
    /// leave room for when nobody else asks. A call is one method of the
    /// vtable, however many requests it sends.
    ///
    /// The host keeps it for every call of an account, reads and writes alike
    /// (`host_core::account_traffic`), and knows no provider's limits itself.
    /// After a busy answer it leaves more room by its own rule. Absent means
    /// `0`: calls that ask no server, or one without a limit. At most
    /// [`LONGEST_GAP_MS`]. Older hosts ignore it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub min_call_gap_ms: u32,

    /// Further kinds this plugin ADOPTS — rows written under another adapter's
    /// kind that this plugin now serves.
    ///
    /// The mechanism that lets two adapters become one without touching a
    /// single account row. [`Self::adapter_kind`] is what NEW accounts of this
    /// plugin carry; these are what OLD ones already carry, and they keep
    /// resolving here forever.
    ///
    /// It exists because the alternative is worse. A kind is persisted in every
    /// account row and travels in every sync payload, so folding
    /// `sync-adapter-googledrive` into the Google adapter by renaming the kind
    /// would mean rewriting rows on one device and propagating the rewrite —
    /// with older devices, offline devices and a plugin that may not be
    /// installed everywhere. Adoption changes nothing that was written down.
    ///
    /// The adopting plugin owes the rows it takes on: its `open` has to accept
    /// the config shape they were written with. The host does not translate
    /// between them, and could not — it does not know what the fields mean.
    ///
    /// An adopted kind is LISTED in [`AdapterKindInfo`] with `offered: false`,
    /// not omitted. Both halves are load-bearing: the accounts carrying it are
    /// real, and every surface that groups or describes accounts builds its
    /// groups from that list, so leaving it out makes a working account vanish
    /// with nothing said. `offered: false` is what keeps the Add-account list
    /// from growing an entry for an adapter that no longer exists separately.
    ///
    /// It follows that an adopted kind DOES need a display name, and that the
    /// adopting plugin is the one that owes it — see [`Self::kind_names`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub adopts_adapter_kinds: Vec<String>,

    /// What to call each kind this manifest claims, keyed by the kind.
    ///
    /// The name of an adapter kind used to live in the app's own locale files,
    /// under `dialogs.accounts.kindName.<kind>`. That made a name something
    /// only the app could give, which is the one thing an out-of-tree adapter
    /// can never do for itself: it can be installed, loaded, connected and
    /// synced, and the account row for it would still have to be labelled by an
    /// entry somebody added to Aperio's translation files.
    ///
    /// So the plugin names its own kinds, the same way it names its account
    /// fields — verbatim text plus an optional key into [`Self::strings`],
    /// resolved by [`crate::resolve_label`].
    ///
    /// Both an OWN kind ([`Self::adapter_kind`]) and every ADOPTED one
    /// ([`Self::adopts_adapter_kinds`]) belong here: an adopted kind still
    /// labels the account rows that carry it, and the plugin that took them on
    /// is the only one left who knows what they were.
    ///
    /// Absent is not a crime — [`AdapterKindInfo`] falls back to the plugin's
    /// own [`Self::name`], which is what a one-adapter plugin would have
    /// written anyway.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub kind_names: BTreeMap<String, KindName>,

    /// The files this plugin can read for an import (DESIGN-file-import.md):
    /// each format with the extensions and media types it is known by.
    /// The plugin reads them itself, through its optional
    /// `aperio_plugin_import_file` export; the host never parses a format.
    ///
    /// Without that export the formats are not offered: a declaration the
    /// library cannot answer would put a file type in the open dialog that
    /// fails on every file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_imports: Vec<FileImportFormat>,

    /// This plugin's own text, in the languages it speaks — see
    /// [`crate::strings`] for why it lives here rather than in the host's
    /// locale files, and for the resolution order.
    ///
    /// Keys are referenced from wherever the plugin declares a label: the
    /// `label_key` / `hint_key` of an [`AccountSchema`] field, and the
    /// `label_key` of a join detail on a meeting. Absent is fine and common —
    /// a plugin that writes only verbatim `label`s renders in whatever
    /// language it wrote them.
    ///
    /// This is a DECLARATION as much as a catalogue: the host reads the
    /// language list from it to build the invitation-language picker, and it
    /// has to be able to do that without loading the shared library.
    #[serde(default, skip_serializing_if = "StringCatalogue::is_empty")]
    pub strings: StringCatalogue,
}

fn is_zero(gap: &u32) -> bool {
    *gap == 0
}

impl PluginManifest {
    /// Parse a `plugin.json` from disk. Any IO + JSON shape
    /// problems are surfaced through [`PluginError`].
    pub fn read_from(path: impl AsRef<Path>) -> PluginResult<Self> {
        let bytes = std::fs::read(path.as_ref())?;
        Self::from_bytes(&bytes)
    }

    /// Parse a `plugin.json` from in-memory bytes. Used by the
    /// future `.aperio` archive extractor — it pulls the manifest
    /// out of the ZIP before writing anything to disk.
    pub fn from_bytes(bytes: &[u8]) -> PluginResult<Self> {
        let manifest: Self = serde_json::from_slice(bytes)?;
        manifest.validate_basic()?;
        Ok(manifest)
    }

    /// Cheap sanity checks that don't require any host state:
    /// non-empty id + name + version, parseable semver. Heavier
    /// gates (ABI version match, min-app-version against the
    /// running build) live in [`Self::compatible_with`] because
    /// they need the host's own version numbers as inputs.
    fn validate_basic(&self) -> PluginResult<()> {
        if self.id.trim().is_empty() {
            return Err(PluginError::Manifest("id must not be empty".into()));
        }
        if self.name.trim().is_empty() {
            return Err(PluginError::Manifest("name must not be empty".into()));
        }
        if self.version.trim().is_empty() {
            return Err(PluginError::Manifest("version must not be empty".into()));
        }
        if self.min_app_version.trim().is_empty() {
            return Err(PluginError::Manifest(
                "min_app_version must not be empty".into(),
            ));
        }
        // Round-trip both versions through the parser so we fail
        // fast on author typos rather than panicking deep inside a
        // compare on first use.
        crate::Version::parse(&self.version)?;
        crate::Version::parse(&self.min_app_version)?;
        // An adapter that declares nothing does nothing. The tag says only
        // "this is a provider surface"; `capabilities` says which, and an
        // empty list means the host would load the library, open no instance
        // and register the account against no map — a plugin that appears
        // installed and is inert. Cheaper to reject at parse time.
        if self.plugin_type == PluginType::Adapter && self.capabilities.is_empty() {
            return Err(PluginError::Manifest(
                "an adapter must declare at least one capability".into(),
            ));
        }
        // A malformed account schema fails HERE, while the plugin is loading,
        // rather than halfway through creating an account with secrets already
        // written to the keychain.
        if let Some(account) = &self.account {
            account.validate()?;
        }
        // An adopted kind that is blank, duplicated, or the plugin's own is a
        // packaging mistake with quiet consequences — the first two make the
        // resolution order depend on vector position, the third makes the
        // manifest look like it adopts something when it adopts nothing. All
        // three are cheaper to reject here than to debug from an account that
        // renders as "plugin missing".
        for (index, kind) in self.adopts_adapter_kinds.iter().enumerate() {
            if kind.trim().is_empty() {
                return Err(PluginError::Manifest(
                    "adopts_adapter_kinds must not contain an empty kind".into(),
                ));
            }
            if Some(kind.as_str()) == self.adapter_kind.as_deref() {
                return Err(PluginError::Manifest(format!(
                    "adopts_adapter_kinds repeats this plugin's own kind `{kind}`",
                )));
            }
            if self.adopts_adapter_kinds[..index].contains(kind) {
                return Err(PluginError::Manifest(format!(
                    "adopts_adapter_kinds lists `{kind}` twice",
                )));
            }
        }
        // A limit on accounts of no kind limits nothing.
        if self.single_instance && self.adapter_kind.is_none() {
            return Err(PluginError::Manifest(
                "single_instance needs an adapter_kind to limit".into(),
            ));
        }
        // More is a pause, which the host keeps where the provider asks for one.
        if self.min_call_gap_ms > LONGEST_GAP_MS {
            return Err(PluginError::Manifest(format!(
                "min_call_gap_ms must be at most {LONGEST_GAP_MS}",
            )));
        }
        // Adopting without serving anything of its own would leave the plugin
        // with no kind for the accounts a user creates NEXT.
        if !self.adopts_adapter_kinds.is_empty() && self.adapter_kind.is_none() {
            return Err(PluginError::Manifest(
                "adopts_adapter_kinds needs an adapter_kind of its own to adopt into".into(),
            ));
        }
        // A name for a kind this manifest does not claim names nothing: no
        // surface would ever ask for it, so it is either a typo in the kind or
        // a leftover from a kind that was dropped. Both read as "the name is
        // there" to whoever wrote it, and neither is.
        for kind in self.kind_names.keys() {
            if Some(kind.as_str()) != self.adapter_kind.as_deref()
                && !self.adopts_adapter_kinds.contains(kind)
            {
                return Err(PluginError::Manifest(format!(
                    "kind_names names `{kind}`, which this manifest neither declares nor adopts",
                )));
            }
        }
        // An empty name is worse than an absent one: absent falls back to the
        // plugin's own name, empty renders as nothing at all.
        for (kind, entry) in &self.kind_names {
            if entry.name.trim().is_empty() {
                return Err(PluginError::Manifest(format!(
                    "kind_names.{kind} has an empty name; leave the entry out to fall back to the plugin's name",
                )));
            }
            if entry
                .short_name
                .as_ref()
                .is_some_and(|s| s.trim().is_empty())
            {
                return Err(PluginError::Manifest(format!(
                    "kind_names.{kind} has an empty short_name; leave it out to fall back to the descriptive name",
                )));
            }
        }
        // A format the open dialog could not name, filter or route is offered
        // and then fails, which is worse than not offering it.
        for (index, format) in self.file_imports.iter().enumerate() {
            let id = format.id.trim();
            if id.is_empty() {
                return Err(PluginError::Manifest(
                    "file_imports must not contain a format without an id".into(),
                ));
            }
            if self.file_imports[..index].iter().any(|f| f.id == format.id) {
                return Err(PluginError::Manifest(format!(
                    "file_imports lists the format `{id}` twice",
                )));
            }
            if format.name.trim().is_empty() {
                return Err(PluginError::Manifest(format!(
                    "file_imports.{id} has an empty name",
                )));
            }
            if format.extensions.is_empty() {
                return Err(PluginError::Manifest(format!(
                    "file_imports.{id} names no extension",
                )));
            }
            for extension in &format.extensions {
                if extension.is_empty()
                    || extension.starts_with('.')
                    || extension
                        .chars()
                        .any(|c| c.is_uppercase() || c.is_whitespace())
                {
                    return Err(PluginError::Manifest(format!(
                        "file_imports.{id} has the extension `{extension}`; write it lower case, without the dot",
                    )));
                }
            }
        }
        Ok(())
    }

    /// Run the host-side compatibility gates: ABI match + min app
    /// version. Returns `Ok(())` when the manifest can be loaded
    /// against the supplied `app_version` ([`cal_core::VERSION`]).
    pub fn compatible_with(&self, app_version: &str) -> PluginResult<()> {
        check_abi_version(self.abi_version)?;
        check_min_app_version(&self.min_app_version, app_version)?;
        Ok(())
    }

    /// True iff `cap` appears in the manifest's `capabilities`
    /// array. The future `as_calendar_feature(plugin_id)`
    /// resolver uses this to skip plugins that don't actually
    /// declare the right surface.
    pub fn has_capability(&self, cap: &Capability) -> bool {
        self.capabilities.iter().any(|c| c == cap)
    }

    /// True iff the plugin serves at least one family that owns containers —
    /// calendars, task lists or address books.
    ///
    /// What "is this a calendar adapter" used to mean, asked of the capability
    /// list instead of the type tag, so a plugin that serves a calendar AND
    /// something else still answers yes.
    pub fn has_data_family(&self) -> bool {
        self.capabilities.iter().any(Capability::is_data_family)
    }

    /// Whether an account of this adapter holds anything of its own: calendars, task
    /// lists, contacts or meetings. One whose only capability is `sync` is a place to put
    /// the dataset.
    pub fn holds_data(&self) -> bool {
        self.capabilities.iter().any(|c| *c != Capability::Sync)
    }

    /// Whether an account of this adapter is a place for the dataset and nothing else.
    pub fn only_syncs(&self) -> bool {
        self.has_capability(&Capability::Sync) && !self.holds_data()
    }

    /// Whether a device that has no account yet can put the dataset at a place of `kind`: the
    /// form says all there is to know, and nobody has to sign in on a page. Not for a kind
    /// it only adopted, which nothing new is made of.
    pub fn takes_new_place(&self, kind: &str) -> bool {
        self.adapter_kind.as_deref() == Some(kind)
            && self.has_capability(&Capability::Sync)
            && self.account.as_ref().is_some_and(|it| it.oauth.is_none())
    }

    /// Whether this plugin serves `kind` — as its own, or by adoption.
    ///
    /// The single question every resolver asks. It used to be spelled
    /// `manifest.adapter_kind.as_deref() == Some(kind)` in four places, which
    /// is exactly the kind of comparison that gets extended in three of them.
    pub fn serves_kind(&self, kind: &str) -> bool {
        self.adapter_kind.as_deref() == Some(kind) || self.adopts_kind(kind)
    }

    /// Whether it serves `kind` only by ADOPTION — it is somebody else's kind,
    /// taken on so existing rows keep working.
    ///
    /// Separate from [`Self::serves_kind`] because resolution has to prefer an
    /// own kind over an adopted one: while a merged plugin and the plugin it
    /// supersedes are both installed, exactly one of them must win, and it must
    /// be the same one on every launch.
    pub fn adopts_kind(&self, kind: &str) -> bool {
        self.adopts_adapter_kinds.iter().any(|k| k == kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::version::ABI_VERSION;

    /// The frontends hand a list's capabilities to the rules of the task form as they got
    /// them, and the host by [`From`]. A new part must arrive the same way by both.
    #[test]
    fn what_a_list_keeps_is_the_same_by_both_ways() {
        let little: TaskCapabilities = serde_json::from_value(serde_json::json!({
            "subtasks": false, "sections": true, "task_recurrence": false,
            "move_between_projects": false, "task_time_of_day": false, "task_span": true,
            "task_assignment": "single",
            "recurrence": {
                "frequencies": ["daily", "weekly"], "interval_frequencies": ["daily"],
                "weekly_byday": false, "monthly_day_of_month": false,
                "count": false, "until": false,
            },
        }))
        .unwrap();
        for can in [TaskCapabilities::default(), little] {
            let read: TaskListTakes =
                serde_json::from_value(serde_json::to_value(&can).unwrap()).unwrap();
            assert_eq!(read, TaskListTakes::from(&can));
        }
        let said_nothing = TaskListTakes::from(&TaskCapabilities::default());
        assert_eq!(said_nothing, TaskListTakes::default());
    }

    fn sample_manifest_json() -> String {
        format!(
            r#"{{
                "id": "com.aperio.cal-adapter-local",
                "name": "Aperio Local",
                "version": "0.1.0",
                "plugin_type": "adapter",
                "capabilities": ["calendar", "tasks", "contacts"],
                "abi_version": {ABI_VERSION},
                "min_app_version": "0.1.0",
                "author": "Aperio Contributors",
                "description": "Bundled SQLite-backed local adapter."
            }}"#
        )
    }

    /// A manifest declaring `formats` as its `file_imports`.
    fn with_imports(formats: &str) -> PluginResult<PluginManifest> {
        PluginManifest::from_bytes(
            format!(
                r#"{{
                    "id": "com.example.import",
                    "name": "Import",
                    "version": "0.1.0",
                    "plugin_type": "adapter",
                    "capabilities": ["calendar"],
                    "abi_version": {ABI_VERSION},
                    "min_app_version": "0.1.0",
                    "file_imports": {formats}
                }}"#
            )
            .as_bytes(),
        )
    }

    /// The formats a plugin reads: parsed, absent by default, and refused
    /// where the open dialog could not name, filter or route them.
    #[test]
    fn file_imports_parse_and_refuse_what_cannot_be_offered() {
        let manifest = with_imports(
            r#"[{"id": "ics", "name": "iCalendar", "name_key": "import.ics.name",
                 "extensions": ["ics", "ical"], "mime_types": ["text/calendar"]}]"#,
        )
        .unwrap();
        assert_eq!(manifest.file_imports.len(), 1);
        assert_eq!(manifest.file_imports[0].extensions, ["ics", "ical"]);
        assert!(
            PluginManifest::from_bytes(sample_manifest_json().as_bytes())
                .unwrap()
                .file_imports
                .is_empty()
        );

        let refused = |formats: &str| match with_imports(formats) {
            Err(PluginError::Manifest(message)) => message,
            other => panic!("expected a refusal for {formats}, got {other:?}"),
        };
        let one = |id: &str, name: &str, extensions: &str| {
            format!(r#"{{"id": "{id}", "name": "{name}", "extensions": {extensions}}}"#)
        };
        assert!(refused(&format!("[{}]", one(" ", "iCal", r#"["ics"]"#))).contains("without an id"));
        let ics = one("ics", "iCal", r#"["ics"]"#);
        assert!(refused(&format!("[{ics}, {ics}]")).contains("twice"));
        assert!(refused(&format!("[{}]", one("ics", " ", r#"["ics"]"#))).contains("empty name"));
        assert!(refused(&format!("[{}]", one("ics", "iCal", "[]"))).contains("no extension"));
        for extension in [".ics", "ICS", "i cs", ""] {
            assert!(refused(&format!(
                "[{}]",
                one("ics", "iCal", &format!(r#"["{extension}"]"#))
            ))
            .contains("lower case, without the dot"));
        }
    }

    /// One account per database: read from the manifest, absent from the
    /// serialised form when off, and refused without a kind to limit.
    #[test]
    fn single_instance_needs_a_kind_and_round_trips() {
        let json = |kind: &str| {
            format!(
                r#"{{
                    "id": "com.example.one",
                    "name": "One",
                    "version": "0.1.0",
                    "plugin_type": "adapter",
                    "capabilities": ["calendar"],
                    "abi_version": {ABI_VERSION},
                    "min_app_version": "0.1.0",
                    {kind}
                    "single_instance": true
                }}"#
            )
        };
        let m = PluginManifest::from_bytes(json(r#""adapter_kind": "one","#).as_bytes())
            .expect("parses");
        assert!(m.single_instance);
        let err = PluginManifest::from_bytes(json("").as_bytes()).expect_err("no kind to limit");
        assert!(err.to_string().contains("single_instance"), "{err}");

        let plain = PluginManifest::from_bytes(sample_manifest_json().as_bytes()).expect("parses");
        assert!(!plain.single_instance);
        let round = serde_json::to_string(&plain).expect("serialises");
        assert!(!round.contains("single_instance"), "{round}");
    }

    /// The least time between two calls: absent is none, more than the longest
    /// is refused.
    #[test]
    fn a_gap_between_calls_is_read_and_bounded() {
        let with = |gap: u32| {
            let sample = sample_manifest_json();
            sample.replacen('{', &format!("{{\"min_call_gap_ms\": {gap},"), 1)
        };
        let plain = PluginManifest::from_bytes(sample_manifest_json().as_bytes()).expect("parses");
        assert_eq!(plain.min_call_gap_ms, 0);
        let round = serde_json::to_string(&plain).expect("serialises");
        assert!(!round.contains("min_call_gap_ms"), "{round}");

        let spaced = PluginManifest::from_bytes(with(LONGEST_GAP_MS).as_bytes()).expect("parses");
        assert_eq!(spaced.min_call_gap_ms, LONGEST_GAP_MS);
        let err = PluginManifest::from_bytes(with(LONGEST_GAP_MS + 1).as_bytes());
        let err = err.expect_err("too long");
        assert!(err.to_string().contains("min_call_gap_ms"), "{err}");
    }

    /// A manifest that adopts another adapter's kind, and the two questions
    /// every resolver asks of it.
    #[test]
    fn adoption_round_trips_and_answers_both_questions() {
        let json = format!(
            r#"{{
                "id": "com.aperio.cal-adapter-google",
                "name": "Aperio Google",
                "version": "0.1.0",
                "plugin_type": "adapter",
                "capabilities": ["calendar", "sync"],
                "abi_version": {ABI_VERSION},
                "min_app_version": "0.1.0",
                "adapter_kind": "google",
                "adopts_adapter_kinds": ["googledrive"]
            }}"#
        );
        let m = PluginManifest::from_bytes(json.as_bytes()).expect("parses");
        assert_eq!(m.adopts_adapter_kinds, vec!["googledrive".to_string()]);

        assert!(m.serves_kind("google"));
        assert!(m.serves_kind("googledrive"));
        assert!(!m.serves_kind("dropbox"));

        // Its OWN kind is not an adoption — resolution order depends on the
        // difference.
        assert!(!m.adopts_kind("google"));
        assert!(m.adopts_kind("googledrive"));

        // Absent in an ordinary manifest, and absent from the serialised form
        // when empty, so existing manifests round-trip byte-for-byte.
        let plain = PluginManifest::from_bytes(sample_manifest_json().as_bytes()).expect("parses");
        assert!(plain.adopts_adapter_kinds.is_empty());
        let round = serde_json::to_string(&plain).expect("serialises");
        assert!(!round.contains("adopts_adapter_kinds"), "{round}");
    }

    /// The three packaging mistakes, rejected while the plugin is loading
    /// rather than from an account that renders as "plugin missing".
    #[test]
    fn a_malformed_adoption_list_is_refused_at_parse_time() {
        let manifest = |kind: &str, adopts: &str| {
            format!(
                r#"{{
                    "id": "com.example.adapter",
                    "name": "Example",
                    "version": "0.1.0",
                    "plugin_type": "adapter",
                    "capabilities": ["calendar"],
                    "abi_version": {ABI_VERSION},
                    "min_app_version": "0.1.0",
                    {kind}
                    "adopts_adapter_kinds": {adopts}
                }}"#
            )
        };
        let own = r#""adapter_kind": "example","#;

        for (case, json) in [
            ("blank", manifest(own, r#"["  "]"#)),
            ("its own kind", manifest(own, r#"["example"]"#)),
            ("a duplicate", manifest(own, r#"["a", "a"]"#)),
            ("nothing to adopt into", manifest("", r#"["legacy"]"#)),
        ] {
            assert!(
                PluginManifest::from_bytes(json.as_bytes()).is_err(),
                "{case} was accepted",
            );
        }

        // …and the shape that is fine.
        assert!(PluginManifest::from_bytes(manifest(own, r#"["a", "b"]"#).as_bytes()).is_ok());
    }

    #[test]
    fn parses_full_manifest() {
        let m = PluginManifest::from_bytes(sample_manifest_json().as_bytes()).expect("parses");
        assert_eq!(m.id, "com.aperio.cal-adapter-local");
        assert_eq!(m.name, "Aperio Local");
        assert_eq!(m.version, "0.1.0");
        assert_eq!(m.plugin_type, PluginType::Adapter);
        assert_eq!(
            m.capabilities,
            vec![
                Capability::Calendar,
                Capability::Tasks,
                Capability::Contacts
            ]
        );
        assert_eq!(m.abi_version, ABI_VERSION);
        assert_eq!(m.author.as_deref(), Some("Aperio Contributors"));
    }

    #[test]
    fn parses_minimal_manifest_with_only_required_fields() {
        let json = format!(
            r#"{{
                "id": "x.y",
                "name": "X",
                "version": "1.0.0",
                "plugin_type": "adapter",
                "capabilities": ["calendar"],
                "abi_version": {ABI_VERSION},
                "min_app_version": "1.0.0"
            }}"#
        );
        let m = PluginManifest::from_bytes(json.as_bytes()).expect("parses");
        assert!(m.author.is_none());
        assert!(m.description.is_none());
    }

    #[test]
    fn rejects_empty_id() {
        let json = format!(
            r#"{{
                "id": "",
                "name": "X",
                "version": "1.0.0",
                "plugin_type": "adapter",
                "capabilities": ["calendar"],
                "abi_version": {ABI_VERSION},
                "min_app_version": "1.0.0"
            }}"#
        );
        let err = PluginManifest::from_bytes(json.as_bytes()).unwrap_err();
        match err {
            PluginError::Manifest(msg) => assert!(msg.contains("id")),
            other => panic!("expected Manifest, got {other:?}"),
        }
    }

    #[test]
    fn rejects_an_adapter_that_declares_no_capability() {
        // An adapter is only its capability list now. An empty one would load,
        // open nothing and register against no map — installed and inert.
        let json = format!(
            r#"{{
                "id": "com.example.inert",
                "name": "X",
                "version": "1.0.0",
                "plugin_type": "adapter",
                "abi_version": {ABI_VERSION},
                "min_app_version": "1.0.0"
            }}"#
        );
        let err = PluginManifest::from_bytes(json.as_bytes()).unwrap_err();
        match err {
            PluginError::Manifest(msg) => assert!(msg.contains("capability"), "{msg}"),
            other => panic!("expected Manifest, got {other:?}"),
        }
    }

    #[test]
    fn rejects_malformed_version_string() {
        let json = format!(
            r#"{{
                "id": "x.y",
                "name": "X",
                "version": "not-a-version",
                "plugin_type": "adapter",
                "capabilities": ["calendar"],
                "abi_version": {ABI_VERSION},
                "min_app_version": "1.0.0"
            }}"#
        );
        let err = PluginManifest::from_bytes(json.as_bytes()).unwrap_err();
        assert!(matches!(err, PluginError::Semver { .. }));
    }

    #[test]
    fn unknown_plugin_type_round_trips() {
        let json = format!(
            r#"{{
                "id": "x.y",
                "name": "X",
                "version": "1.0.0",
                "plugin_type": "future-type",
                "abi_version": {ABI_VERSION},
                "min_app_version": "1.0.0"
            }}"#
        );
        let m = PluginManifest::from_bytes(json.as_bytes()).expect("parses");
        assert_eq!(
            m.plugin_type,
            PluginType::Unknown("future-type".to_string())
        );
        assert!(!m.plugin_type.is_known());
    }

    #[test]
    fn compatible_with_passes_for_current_build() {
        let m = PluginManifest::from_bytes(sample_manifest_json().as_bytes()).expect("parses");
        // Sample asks for 0.1.0; pretend the host is the same.
        m.compatible_with("0.1.0").expect("compatible");
    }

    #[test]
    fn compatible_with_rejects_old_running_app() {
        let json = format!(
            r#"{{
                "id": "x.y",
                "name": "X",
                "version": "1.0.0",
                "plugin_type": "adapter",
                "capabilities": ["calendar"],
                "abi_version": {ABI_VERSION},
                "min_app_version": "2.0.0"
            }}"#
        );
        let m = PluginManifest::from_bytes(json.as_bytes()).expect("parses");
        let err = m.compatible_with("0.1.0").unwrap_err();
        assert!(matches!(err, PluginError::AppTooOld { .. }));
    }

    #[test]
    fn compatible_with_rejects_abi_mismatch() {
        let bad_abi = ABI_VERSION + 1;
        let json = format!(
            r#"{{
                "id": "x.y",
                "name": "X",
                "version": "1.0.0",
                "plugin_type": "adapter",
                "capabilities": ["calendar"],
                "abi_version": {bad_abi},
                "min_app_version": "0.1.0"
            }}"#
        );
        let m = PluginManifest::from_bytes(json.as_bytes()).expect("parses");
        let err = m.compatible_with("0.1.0").unwrap_err();
        assert!(matches!(err, PluginError::AbiMismatch { .. }));
    }

    /// Before a device has an account, the dataset goes only where a form says it all.
    #[test]
    fn a_new_place_needs_no_sign_in() {
        let mut m = PluginManifest::from_bytes(sample_manifest_json().as_bytes()).expect("parses");
        m.adapter_kind = Some("files".into());
        m.adopts_adapter_kinds = vec!["old".into()];
        m.capabilities = vec![Capability::Sync];
        assert!(m.only_syncs());
        assert!(!m.takes_new_place("files"), "nobody can say where");
        m.account = Some(Default::default());
        assert!(m.takes_new_place("files"));
        assert!(!m.takes_new_place("old"), "nothing new is of that kind");
        m.capabilities.push(Capability::Calendar);
        assert!(m.takes_new_place("files") && !m.only_syncs());
        let oauth = serde_json::json!({ "oauth": { "client_id_field": "id" }, "fields": [] });
        m.account = Some(serde_json::from_value(oauth).unwrap());
        assert!(!m.takes_new_place("files"));
        m.capabilities = vec![Capability::Calendar];
        m.account = Some(Default::default());
        assert!(!m.takes_new_place("files"));
        assert!(!m.only_syncs());
    }

    #[test]
    fn has_capability_returns_membership() {
        let m = PluginManifest::from_bytes(sample_manifest_json().as_bytes()).expect("parses");
        assert!(m.has_capability(&Capability::Calendar));
        assert!(m.has_capability(&Capability::Tasks));
        assert!(m.has_capability(&Capability::Contacts));
        assert!(!m.has_capability(&Capability::Unknown("nope".into())));
    }

    #[test]
    fn recurrence_absent_defaults_to_full_support() {
        // The sample manifest has no `recurrence` block — every axis
        // must come back fully supported.
        let m = PluginManifest::from_bytes(sample_manifest_json().as_bytes()).expect("parses");
        let r = &m.recurrence;
        assert_eq!(r.frequencies.len(), 4);
        assert_eq!(r.interval_frequencies.len(), 4);
        assert!(r.relative_monthly);
        assert!(r.relative_yearly);
        assert!(r.fifth_weekday);
        assert!(r.weekly_byday);
        assert!(r.count);
        assert!(r.until);
        // A series' deletions go with it, in one request.
        assert!(!r.deletions_in_steps);
    }

    #[test]
    fn deletions_in_steps_is_read_when_declared() {
        let json = format!(
            r#"{{
                "id": "x.y",
                "name": "X",
                "version": "1.0.0",
                "plugin_type": "adapter",
                "capabilities": ["calendar"],
                "abi_version": {ABI_VERSION},
                "min_app_version": "1.0.0",
                "recurrence": {{ "deletions_in_steps": true }}
            }}"#
        );
        let m = PluginManifest::from_bytes(json.as_bytes()).expect("parses");
        assert!(m.recurrence.deletions_in_steps);
        // The task block's recurrence is its own and says nothing of it.
        assert!(!m.tasks.recurrence.deletions_in_steps);
    }

    #[test]
    fn recurrence_ends_by_date_defaults_false_and_reads_true() {
        let m = PluginManifest::from_bytes(sample_manifest_json().as_bytes()).expect("parses");
        assert!(!m.recurrence.ends_by_date);
        let json = format!(
            r#"{{
                "id": "x.y",
                "name": "X",
                "version": "1.0.0",
                "plugin_type": "adapter",
                "capabilities": ["calendar"],
                "abi_version": {ABI_VERSION},
                "min_app_version": "1.0.0",
                "recurrence": {{ "ends_by_date": true }}
            }}"#
        );
        let m = PluginManifest::from_bytes(json.as_bytes()).expect("parses");
        assert!(m.recurrence.ends_by_date);
        // Every other axis stays at its default.
        assert_eq!(
            m.recurrence,
            RecurrenceCapabilities {
                ends_by_date: true,
                ..RecurrenceCapabilities::default()
            }
        );
    }

    /// An adapter that says nothing would drop the changed occurrences it is
    /// handed, so it is handed none.
    #[test]
    fn takes_changed_occurrences_defaults_false_and_reads_true() {
        let silent: RecurrenceCapabilities = serde_json::from_str("{}").expect("parses");
        assert!(!silent.takes_changed_occurrences);
        let declared: RecurrenceCapabilities =
            serde_json::from_str(r#"{ "takes_changed_occurrences": true }"#).expect("parses");
        assert_eq!(
            declared,
            RecurrenceCapabilities {
                takes_changed_occurrences: true,
                ..RecurrenceCapabilities::default()
            }
        );
    }

    /// T8 of DESIGN-event-time-zone.md: the zones a calendar keeps are the
    /// calendar's (`cal_core::Calendar::time_zones`), so a manifest that still
    /// names `recurrence.time_zones` is refused rather than read as every
    /// zone; a recurrence block without it reads as before.
    #[test]
    fn a_manifest_naming_time_zones_in_its_recurrence_is_refused() {
        let manifest = |recurrence: &str| {
            let block = if recurrence.is_empty() {
                String::new()
            } else {
                format!(r#", "recurrence": {{ {recurrence} }}"#)
            };
            let json = format!(
                r#"{{
                    "id": "x.y",
                    "name": "X",
                    "version": "1.0.0",
                    "plugin_type": "adapter",
                    "capabilities": ["calendar"],
                    "abi_version": {ABI_VERSION},
                    "min_app_version": "1.0.0"{block}
                }}"#
            );
            PluginManifest::from_bytes(json.as_bytes())
        };
        for time_zones in [r#""all""#, r#""none""#, r#"["Europe/Berlin"]"#] {
            let refused = manifest(&format!(r#""time_zones": {time_zones}"#));
            assert!(refused.is_err(), "{time_zones}");
        }
        assert_eq!(
            manifest("").expect("parses").recurrence,
            RecurrenceCapabilities::default()
        );
        let restricted = manifest(r#""frequencies": []"#).expect("parses");
        assert!(restricted.recurrence.frequencies.is_empty());
    }

    #[test]
    fn tasks_absent_defaults_to_flat_with_subtasks() {
        let m = PluginManifest::from_bytes(sample_manifest_json().as_bytes()).expect("parses");
        let tk = &m.tasks;
        assert!(!tk.nested_projects);
        assert!(tk.subtasks);
        assert_eq!(tk.max_subtask_depth, None);
        assert!(!tk.sections);
        assert!(tk.task_recurrence);
        assert!(tk.move_between_projects);
    }

    #[test]
    fn tasks_partial_override_keeps_other_axes_default() {
        // Vikunja-style declaration: nested projects + sections on,
        // everything else stays at the cal-core-native default.
        let json = format!(
            r#"{{
                "id": "x.y",
                "name": "X",
                "version": "1.0.0",
                "plugin_type": "adapter",
                "capabilities": ["calendar"],
                "abi_version": {ABI_VERSION},
                "min_app_version": "1.0.0",
                "tasks": {{
                    "nested_projects": true,
                    "sections": true,
                    "move_between_projects": false
                }}
            }}"#
        );
        let m = PluginManifest::from_bytes(json.as_bytes()).expect("parses");
        let tk = &m.tasks;
        assert!(tk.nested_projects);
        assert!(tk.sections);
        assert!(!tk.move_between_projects);
        // Untouched axes keep their defaults.
        assert!(tk.subtasks);
        assert!(tk.task_recurrence);
    }

    #[test]
    fn recurrence_partial_override_keeps_other_axes_full() {
        // EWS-style declaration: only `interval_frequencies` is
        // restricted (no yearly); everything else must stay full.
        let json = format!(
            r#"{{
                "id": "x.y",
                "name": "X",
                "version": "1.0.0",
                "plugin_type": "adapter",
                "capabilities": ["calendar"],
                "abi_version": {ABI_VERSION},
                "min_app_version": "1.0.0",
                "recurrence": {{
                    "interval_frequencies": ["daily", "weekly", "monthly"]
                }}
            }}"#
        );
        let m = PluginManifest::from_bytes(json.as_bytes()).expect("parses");
        let r = &m.recurrence;
        // The restricted axis took the override.
        assert_eq!(
            r.interval_frequencies,
            vec![
                RecurrenceFrequency::Daily,
                RecurrenceFrequency::Weekly,
                RecurrenceFrequency::Monthly,
            ],
        );
        // Every other axis stayed at the permissive default.
        assert_eq!(r.frequencies.len(), 4);
        assert!(r.relative_monthly);
        assert!(r.relative_yearly);
        assert!(r.weekly_byday);
        assert!(r.count);
        assert!(r.until);
    }

    #[test]
    fn manifest_round_trips_through_serde() {
        let original =
            PluginManifest::from_bytes(sample_manifest_json().as_bytes()).expect("parses");
        let json = serde_json::to_string(&original).expect("serialise");
        let back = PluginManifest::from_bytes(json.as_bytes()).expect("re-parses");
        assert_eq!(original, back);
    }
}
