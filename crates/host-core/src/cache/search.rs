//! Full-text search over the external snapshot cache.
//!
//! §13.1 promises search across "alle lokal gecachten Termine und
//! Aufgaben über alle Konten und Container hinweg". The LOCAL tables are
//! covered by `adapter-local`'s FTS indexes (migration 0002); this
//! module queries the cache mirrors from migration 0027
//! (`cache_events_fts` / `cache_tasks_fts`) so items living on external
//! providers (iCloud, Google, EWS, Vikunja, Todoist, …) are findable
//! too. [`crate::reads::ReadHost::search`] merges both result sets.
//!
//! Both halves consume the SAME prepared MATCH string
//! ([`adapter_local::prepare_fts_query`]) and the same
//! [`SearchFilters`], so query semantics (prefix match, AND-combined
//! terms, filter behaviour) stay in lock-step with the local search.

use std::collections::HashSet;

use adapter_local::{EventTypeFilter, SearchFilters, SearchKind};
use cal_core::{Event, Task};
use rusqlite::Connection;

use super::event_rows::said_by_series;
use super::{insert_event, insert_row, CacheStore};
use crate::db::DbResult;
use crate::operations::{changed_items, gives_way, Waits};
use crate::task_reminders::laid_over_all;

/// Same cap as the local search — beyond this the user should refine.
const LIMIT: usize = 200;

impl CacheStore {
    /// FTS search over cached EXTERNAL events, as they are shown: one with a
    /// change that waits is found by what you saved, not by what the provider
    /// still holds. `fts_query` is the prepared MATCH string; an empty string
    /// yields no hits. Rows whose payload no longer decodes are skipped with a
    /// warning — a stale cache row must not sink the whole search.
    pub(crate) fn search_events_fts(
        &self,
        fts_query: &str,
        filters: &SearchFilters,
    ) -> DbResult<Vec<Event>> {
        if fts_query.is_empty() || filters.kind == SearchKind::Tasks {
            return Ok(Vec::new());
        }
        let mut search = Search::of(fts_query);
        search.one_of("e.calendar_id", &filters.calendar_ids);
        let (first, too_late) = filters.starts();
        if let Some(first) = &first {
            search.add(" AND e.start_utc >= ?", first.clone());
        }
        if let Some(too_late) = &too_late {
            search.add(" AND e.start_utc < ?", too_late.clone());
        }
        // `json_extract` maps JSON true/false onto 1/0, so the
        // comparisons below work for the serialized booleans.
        search.filters.push_str(match filters.event_type {
            EventTypeFilter::Any => "",
            EventTypeFilter::Single => {
                " AND json_extract(e.payload, '$.recurrence') IS NULL \
                  AND json_extract(e.payload, '$.all_day') = 0"
            }
            EventTypeFilter::Recurring => {
                " AND json_extract(e.payload, '$.recurrence') IS NOT NULL"
            }
            EventTypeFilter::AllDay => " AND json_extract(e.payload, '$.all_day') = 1",
        });
        // A series whose dates are all rows of their own is found once and not fifty times:
        // a date that reads as it does is left to it, unless the days asked for leave it out.
        search.filters.push_str(OF_A_SERIES);
        if filters.event_type != EventTypeFilter::Single {
            if let Some(first) = &first {
                search.add(" AND head.start_utc >= ?", first.clone());
            }
            if let Some(too_late) = &too_late {
                search.add(" AND head.start_utc < ?", too_late.clone());
            }
        }
        search.filters.push(')');
        self.db.with_conn(|c| search.shown(c))
    }

    /// FTS search over cached EXTERNAL tasks, as they are shown
    /// ([`Self::search_events_fts`]). Filter semantics mirror the local task
    /// search: the date window matches the scheduled or deadline date, and tasks
    /// without any date are excluded while a window is active.
    pub(crate) fn search_tasks_fts(
        &self,
        fts_query: &str,
        filters: &SearchFilters,
    ) -> DbResult<Vec<Task>> {
        if fts_query.is_empty() || filters.kind == SearchKind::Events {
            return Ok(Vec::new());
        }
        let mut search = Search::of(fts_query);
        search.one_of("e.list_id", &filters.list_ids);
        if let Some(since) = filters.since {
            search.add(
                " AND COALESCE(json_extract(e.payload, '$.scheduled_date'), \
                               json_extract(e.payload, '$.deadline_date')) >= ?",
                since.to_string(),
            );
        }
        if let Some(until) = filters.until {
            search.add(
                " AND COALESCE(json_extract(e.payload, '$.scheduled_date'), \
                               json_extract(e.payload, '$.deadline_date')) <= ?",
                until.to_string(),
            );
        }
        let status = "json_extract(e.payload, '$.status')";
        search.one_of(status, &filters.task_statuses);
        self.db
            .with_conn(|c| laid_over_all(c, search.shown::<Task>(c)?))
    }
}

/// Filters out the dates of a series whose dates are rows (`EventRecurrence::dates_are_rows`)
/// that say what it says; what it must be besides and the closing bracket are added.
const OF_A_SERIES: &str = r#"
  AND NOT EXISTS (SELECT 1 FROM cache_events head
    WHERE instr(e.id, '::rid::') > 0
      AND head.account_id = e.account_id AND head.calendar_id = e.calendar_id
      AND head.id = substr(e.id, 1, instr(e.id, '::rid::') - 1)
      AND head.payload LIKE '%"dates_are_rows":true%'
      AND json_extract(head.payload, '$.title', '$.description', '$.location')
        = json_extract(e.payload, '$.title', '$.description', '$.location')"#;

/// What the store is searched for.
trait Searched: Waits {
    /// Its table; the index and what fills it are named after it.
    const TABLE: &'static str;
    /// The column that names the container.
    const CONTAINER: &'static str;

    /// Put it into the table of the store `c`.
    fn insert(&self, c: &Connection, account: &str, container: &str) -> DbResult<()>;

    /// It with what changes of something else say about it. `None` where one takes it
    /// away.
    fn beside_others(
        self,
        c: &Connection,
        account: &str,
        container: &str,
    ) -> DbResult<Option<Self>>;
}

impl Searched for Event {
    const TABLE: &'static str = "cache_events";
    const CONTAINER: &'static str = "calendar_id";

    fn insert(&self, c: &Connection, account: &str, container: &str) -> DbResult<()> {
        insert_event(c, account, container, self, "")
    }

    fn beside_others(
        self,
        c: &Connection,
        account: &str,
        container: &str,
    ) -> DbResult<Option<Self>> {
        said_by_series(c, account, container, self)
    }
}

impl Searched for Task {
    const TABLE: &'static str = "cache_tasks";
    const CONTAINER: &'static str = "list_id";

    fn insert(&self, c: &Connection, account: &str, container: &str) -> DbResult<()> {
        insert_row(c, Self::TABLE, (account, container, &self.id), self)
    }

    fn beside_others(
        self,
        c: &Connection,
        account: &str,
        container: &str,
    ) -> DbResult<Option<Self>> {
        let place = (account, container);
        let is_moved = gives_way(c, place, &Self::key(c, place, &self.id)?)?;
        Ok((!is_moved).then_some(self))
    }
}

/// One item with its account and its container.
type Placed<T> = (String, String, T);

/// One search of a table: its filters, and the words and values they bind.
struct Search {
    filters: String,
    binds: Vec<String>,
}

impl Search {
    fn of(words: &str) -> Self {
        Self {
            filters: String::new(),
            binds: vec![words.to_owned()],
        }
    }

    /// A filter with the one value it binds.
    fn add(&mut self, filter: &str, value: String) {
        self.filters.push_str(filter);
        self.binds.push(value);
    }

    /// `column` says one of `values`, where there are any.
    fn one_of(&mut self, column: &str, values: &[String]) {
        if !values.is_empty() {
            self.filters
                .push_str(&in_placeholders(column, values.len()));
            self.binds.extend_from_slice(values);
        }
    }

    /// What it finds in the store `c`, as it is shown.
    fn shown<T: Searched>(&self, c: &Connection) -> DbResult<Vec<T>> {
        let hits: Vec<Placed<T>> = self.hits(c)?;
        let changed: Vec<Placed<T>> = changed_items(c)?;
        let place = |(account, container, item): &Placed<T>| {
            (account.clone(), container.clone(), item.id().to_owned())
        };
        let elsewhere: HashSet<_> = changed.iter().map(place).collect();
        if changed.is_empty() {
            return Ok(hits.into_iter().map(|(_, _, item)| item).collect());
        }
        let shown: Vec<Placed<T>> = self.hits(&beside(c, &changed)?)?;
        let hits = hits
            .into_iter()
            .filter(|hit| !elsewhere.contains(&place(hit)));
        hits.chain(shown)
            .filter_map(|(account, container, item)| {
                let said = item.beside_others(c, &account, &container);
                said.transpose()
            })
            .collect()
    }

    /// What it finds among the rows of the store `c`.
    fn hits<T: Searched>(&self, c: &Connection) -> DbResult<Vec<Placed<T>>> {
        let (table, container, filters) = (T::TABLE, T::CONTAINER, &self.filters);
        let sql = format!(
            "SELECT e.account_id, e.{container}, e.payload
               FROM {table}_fts f
               JOIN {table} e
                 ON e.account_id = f.account_id
                AND e.{container} = f.{container}
                AND e.id = f.id
              WHERE {table}_fts MATCH ?{filters}
              ORDER BY rank
              LIMIT {LIMIT}"
        );
        let mut stmt = c.prepare(&sql)?;
        let binds = rusqlite::params_from_iter(&self.binds);
        let rows = stmt.query_map(binds, |r| {
            Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?))
        })?;
        let mut hits = Vec::new();
        for row in rows {
            let (account, container, payload) = row?;
            match serde_json::from_str::<T>(&payload) {
                Ok(item) => hits.push((account, container, item)),
                Err(err) => {
                    tracing::warn!(table, ?err, "cache search: skipping an undecodable payload")
                }
            }
        }
        Ok(hits)
    }
}

/// A store beside `c` with only these items in it, indexed as `c` indexes its
/// own, so that the same search reads their words the same way.
fn beside<T: Searched>(c: &Connection, items: &[Placed<T>]) -> DbResult<Connection> {
    let beside = Connection::open_in_memory()?;
    // Only the items are there, not their accounts.
    beside.pragma_update(None, "foreign_keys", false)?;
    let table = T::TABLE;
    for name in [table, &format!("{table}_fts"), &format!("{table}_fts_ai")] {
        let sql: String = c.query_row(
            "SELECT sql FROM sqlite_master WHERE name = ?1",
            [name],
            |r| r.get(0),
        )?;
        beside.execute_batch(&sql)?;
    }
    for (account, container, item) in items {
        item.insert(&beside, account, container)?;
    }
    Ok(beside)
}

/// ` AND column IN (?, ?, …)` for an arbitrary value count — same shape
/// as the local search helper.
fn in_placeholders(column: &str, n: usize) -> String {
    let placeholders = std::iter::repeat_n("?", n).collect::<Vec<_>>().join(",");
    format!(" AND {column} IN ({placeholders})")
}
