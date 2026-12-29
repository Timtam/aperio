//! Containers against the real local store, cache and sync log, with a provider that says
//! what it was asked and a recording notice.

use std::sync::Mutex;

use async_trait::async_trait;
use cal_core::{
    BusyDetail, BusyReach, CalendarFeature, Contact, DateRange, Event, FreeBusy, ItemRef,
    NewContact, NewEvent, NewTask, Task,
};
use serde_json::json;

use super::*;
use crate::cache::tests::{calendar, contact_list, task_list};
use crate::cache::SyncScope;
use crate::write_fixture::Store;

pub(crate) const ACC: &str = "acc-x";

/// Serves one collection, "both", as a calendar and as a task list, and the address book
/// "book". Where it takes `no_names`, a rename is not supported.
#[derive(Default)]
pub(crate) struct Provider {
    pub asked: Mutex<Vec<String>>,
    pub no_names: bool,
    /// It takes no sections, being busy.
    pub is_busy: bool,
}

impl Provider {
    fn wrote(&self, asked: String) {
        self.asked.lock().unwrap().push(asked);
    }

    fn renamed(&self, id: &str, name: &str) -> Result<()> {
        self.wrote(format!("rename {id} to {name}"));
        match self.no_names {
            true => Err(Error::Unsupported("no names".into())),
            false => Ok(()),
        }
    }

    fn section(&self, list_id: &str, id: &str, name: &str) -> Result<Section> {
        self.wrote(format!("call section {id} of {list_id} {name}"));
        if self.is_busy {
            return Err(Error::provider_busy(
                BusyDetail::ServerBusy,
                BusyReach::Account,
            ));
        }
        Ok(section(id, list_id, name))
    }

    pub fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }
}

/// A section without a colour.
pub(crate) fn section(id: &str, list_id: &str, name: &str) -> Section {
    let section = json!({ "id": id, "list_id": list_id, "name": name, "order": 0 });
    serde_json::from_value(section).unwrap()
}

#[async_trait]
impl CalendarFeature for Provider {
    async fn list_calendars(&self) -> Result<Vec<Calendar>> {
        unreachable!()
    }
    async fn get_events(&self, _: &str, _: DateRange) -> Result<Vec<Event>> {
        unreachable!()
    }
    async fn create_event(&self, _: &str, _: NewEvent) -> Result<Event> {
        unreachable!()
    }
    async fn update_event(&self, _: Event) -> Result<Event> {
        unreachable!()
    }
    async fn delete_event(&self, _: &ItemRef, _: bool) -> Result<()> {
        unreachable!()
    }
    async fn get_free_busy(&self, _: &[&str], _: DateRange) -> Result<Vec<FreeBusy>> {
        unreachable!()
    }
    async fn rename_calendar(&self, id: &str, name: &str) -> Result<()> {
        self.renamed(id, name)
    }
}

#[async_trait]
impl TasksFeature for Provider {
    async fn list_task_lists(&self) -> Result<Vec<TaskList>> {
        unreachable!()
    }
    async fn get_tasks(&self, _: &str) -> Result<Vec<Task>> {
        unreachable!()
    }
    async fn create_task(&self, _: &str, _: NewTask) -> Result<Task> {
        unreachable!()
    }
    async fn update_task(&self, _: Task) -> Result<Task> {
        unreachable!()
    }
    async fn delete_task(&self, _: &ItemRef) -> Result<()> {
        unreachable!()
    }
    async fn rename_task_list(&self, id: &str, name: &str) -> Result<()> {
        self.renamed(id, name)
    }
    async fn create_task_list(&self, name: &str, _: Option<&str>) -> Result<TaskList> {
        self.wrote(format!("create {name}"));
        let list = json!({ "id": "new", "name": name, "read_only": false });
        Ok(serde_json::from_value(list).unwrap())
    }
    async fn delete_task_list(&self, id: &str) -> Result<()> {
        self.wrote(format!("delete {id}"));
        Ok(())
    }
    async fn create_section(&self, list_id: &str, name: &str) -> Result<Section> {
        self.section(list_id, "s-new", name)
    }
    async fn update_section(&self, list_id: &str, id: &str, name: &str) -> Result<Section> {
        self.section(list_id, id, name)
    }
    async fn delete_section(&self, list_id: &str, id: &str) -> Result<()> {
        self.section(list_id, id, "nothing").map(drop)
    }
}

#[async_trait]
impl ContactsFeature for Provider {
    async fn list_contact_lists(&self) -> Result<Vec<ContactList>> {
        unreachable!()
    }
    async fn get_contacts(&self, _: &str) -> Result<Vec<Contact>> {
        unreachable!()
    }
    async fn search_contacts(&self, _: &str) -> Result<Vec<Contact>> {
        unreachable!()
    }
    async fn create_contact(&self, _: &str, _: NewContact) -> Result<Contact> {
        unreachable!()
    }
    async fn update_contact(&self, _: Contact) -> Result<Contact> {
        unreachable!()
    }
    async fn delete_contact(&self, _: &ItemRef) -> Result<()> {
        unreachable!()
    }
    async fn rename_contact_list(&self, id: &str, name: &str) -> Result<()> {
        self.renamed(id, name)
    }
}

const KINDS: [(&str, ContainerKind, SyncScope); 3] = [
    ("both", ContainerKind::Calendar, SyncScope::Calendars),
    ("both", ContainerKind::TaskList, SyncScope::TaskLists),
    ("book", ContainerKind::ContactList, SyncScope::ContactLists),
];

pub(crate) fn with(provider: Provider) -> (Arc<Provider>, Store) {
    let (provider, store) = (Arc::new(provider), Store::new());
    store.account_row(ACC, "caldav");
    let registry = &store.registry;
    registry.register_host_adapter(ACC, Some(provider.clone()), Some(provider.clone()));
    registry.register_host_contacts(ACC, provider.clone());
    registry.note_calendar_route("both", ACC);
    registry.note_task_list_route("both", ACC);
    registry.note_contact_list_route("book", ACC);
    (provider, store)
}

impl Store {
    pub(crate) fn containers(&self) -> ContainerHost<'_> {
        ContainerHost {
            db: &self.db,
            local: &self.local,
            registry: &self.registry,
            cache: &self.cache,
            event_log: &self.log,
            operations: &self.operations,
            notice: &self.heard,
            observer: &*self.views,
        }
    }

    /// How often what the cache keeps of it was dropped.
    fn dropped(&self, scope: SyncScope, container: &str) -> u64 {
        self.cache.refresh_generation(ACC, scope, container)
    }

    pub(crate) fn name_here(&self, id: &str, kind: ContainerKind) -> Option<String> {
        let shared = self.db.shared();
        let names = OverridesRepo::new(&shared).list().unwrap();
        let named = names
            .into_iter()
            .find(|n| n.container_id == id && n.kind == kind);
        named.map(|named| named.name)
    }
}

/// A name and a colour given to a calendar or a list of the local store reach the other
/// devices.
#[tokio::test]
async fn a_local_container_tells_its_name_and_colour() {
    let store = Store::new();
    let containers = store.containers();
    let calendar = containers.create_calendar("Work", None).unwrap().id;
    let list = containers.create_task_list("Work", LOCAL_ID).await;
    let list = list.unwrap().id;
    let label = store.local.create_color_label("Red", "#ff0000").unwrap().id;
    for (id, kind) in [
        (&calendar, ContainerKind::Calendar),
        (&list, ContainerKind::TaskList),
    ] {
        let renamed = containers.rename(id, kind, "Office").await;
        assert_eq!(renamed.unwrap(), Renamed::Own);
        let colour = Some(label.clone());
        containers.set_colour(id, kind, colour).unwrap();
    }
    let kept = store.local.get_calendar_by_id(&calendar).unwrap().unwrap();
    assert_eq!(kept.name, "Office");
    assert_eq!(kept.color_label, Some(label.clone()));
    let kept = store.local.get_task_list_by_id(&list).unwrap().unwrap();
    assert_eq!(kept.name, "Office");
    assert_eq!(kept.color_label, Some(label.clone()));
    assert_eq!(
        store.told().await,
        [
            format!("calendar.created {calendar}"),
            format!("task_list.created {list}"),
            format!("calendar.updated {calendar}"),
            format!("calendar.updated {calendar}"),
            format!("task_list.updated {list}"),
            format!("task_list.updated {list}"),
        ]
    );
    let gone = containers.rename("gone", ContainerKind::Calendar, "Office");
    assert!(matches!(gone.await, Err(Error::NotFound(_))));
}

/// A name the provider took is the container's own: one given on this device goes, and
/// the listing is read anew.
#[tokio::test]
async fn a_name_the_provider_took_is_read_anew() {
    let (provider, store) = with(Provider::default());
    let containers = store.containers();
    for (id, kind, listing) in KINDS {
        let shared = store.db.shared();
        if kind != ContainerKind::ContactList {
            OverridesRepo::new(&shared).set(id, kind, "Here").unwrap();
        }
        let before = store.dropped(listing, "");
        let renamed = containers.rename(id, kind, "Office").await;
        assert_eq!(renamed.unwrap(), Renamed::AtTheProvider);
        assert_eq!(provider.asked(), [format!("rename {id} to Office")]);
        assert_eq!(store.name_here(id, kind), None, "{kind:?}");
        assert!(store.dropped(listing, "") > before, "{kind:?}");
    }
    assert_eq!(provider.asked(), [""; 0]);
    assert_eq!(store.told().await, [""; 0]);
}

/// Where the provider takes no names, a calendar and a list are called so on this device;
/// an address book has no name of this device's.
#[tokio::test]
async fn a_name_no_provider_takes_stays_on_this_device() {
    let (_, store) = with(Provider {
        no_names: true,
        ..Default::default()
    });
    let containers = store.containers();
    for (id, kind, _) in KINDS {
        let renamed = containers.rename(id, kind, "Office").await;
        if kind == ContainerKind::ContactList {
            assert!(matches!(renamed, Err(Error::Unsupported(_))));
            assert_eq!(store.name_here(id, kind), None);
        } else {
            assert_eq!(renamed.unwrap(), Renamed::OnThisDevice);
            assert_eq!(store.name_here(id, kind).as_deref(), Some("Office"));
        }
    }
}

/// A list goes below another one, never below itself or one of its own, and one of an
/// account not at all.
#[tokio::test]
async fn a_list_never_goes_below_itself() {
    let (_, store) = with(Provider::default());
    let containers = store.containers();
    let mut lists = Vec::new();
    for name in ["a", "b", "c"] {
        let list = containers.create_task_list(name, LOCAL_ID).await;
        lists.push(list.unwrap().id);
    }
    let [a, b, c] = &lists[..] else {
        unreachable!()
    };
    containers.reparent_task_list(b, Some(a)).unwrap();
    containers.reparent_task_list(c, Some(b)).unwrap();
    for below in [a, b, c] {
        let refused = containers.reparent_task_list(a, Some(below));
        assert!(
            matches!(refused, Err(Error::InvalidInput(_))),
            "{refused:?}"
        );
    }
    containers.reparent_task_list(c, None).unwrap();
    let kept = store.local.get_task_list_by_id(c).unwrap().unwrap();
    assert_eq!(kept.parent_id, None);
    let refused = containers.reparent_task_list("both", Some(a));
    assert!(matches!(refused, Err(Error::Unsupported(_))));
}

/// A deleted collection takes its calendar along, and the scheduling hears of both.
#[tokio::test]
async fn a_deleted_list_takes_its_calendar_along() {
    let (provider, store) = with(Provider::default());
    let gone = [
        (SyncScope::TaskLists, ""),
        (SyncScope::Tasks, "both"),
        (SyncScope::Sections, "both"),
        (SyncScope::Calendars, ""),
        (SyncScope::Events, "both"),
    ];
    let before = gone.map(|(scope, id)| store.dropped(scope, id));
    store.containers().delete_task_list("both").await.unwrap();
    assert_eq!(provider.asked(), ["delete both"]);
    for ((scope, id), before) in gone.into_iter().zip(before) {
        assert!(store.dropped(scope, id) > before, "{scope:?}");
    }
    assert_eq!(
        store.heard.take(),
        ["removed both", "removed calendar both", "changed"]
    );
    assert_eq!(store.told().await, [""; 0]);
}

/// What was written there shows before the provider is read again.
#[tokio::test]
async fn what_the_provider_took_shows_at_once() {
    let (_, store) = with(Provider::default());
    let containers = store.containers();
    let cache = &store.cache;
    let calendars = [calendar("both"), calendar("other")];
    cache.replace_calendars(ACC, &calendars).unwrap();
    let below = |id: &str, above: Option<&str>| TaskList {
        parent_id: above.map(str::to_owned),
        ..task_list(id)
    };
    let lists = [
        below("both", None),
        below("kitchen", Some("both")),
        below("sink", Some("kitchen")),
        below("other", None),
    ];
    cache.replace_task_lists(ACC, &lists).unwrap();
    cache
        .replace_contact_lists(ACC, &[contact_list("book")])
        .unwrap();
    let names = || {
        let calendars = cache.read_calendars(ACC).unwrap();
        let lists = cache.read_task_lists(ACC).unwrap();
        let books = cache.read_contact_lists(ACC).unwrap();
        let calendars: Vec<String> = calendars.into_iter().map(|one| one.name).collect();
        let lists: Vec<String> = lists.into_iter().map(|one| one.name).collect();
        let books: Vec<String> = books.into_iter().map(|one| one.name).collect();
        (calendars, lists, books)
    };
    // One collection is both, whichever of them is renamed. Who did that shows the one, and
    // is told of the other.
    for (kind, name, other) in [
        (ContainerKind::Calendar, "Office", "task_lists"),
        (ContainerKind::TaskList, "Home", "calendars"),
    ] {
        containers.rename("both", kind, name).await.unwrap();
        let (calendars, lists, _) = names();
        assert_eq!((&*calendars[0], &*lists[0]), (name, name), "{kind:?}");
        assert_eq!(store.views.listings(), [other], "{kind:?}");
    }
    containers
        .rename("book", ContainerKind::ContactList, "Friends")
        .await
        .unwrap();
    assert_eq!(names().2, ["Friends"]);
    assert_eq!(store.views.listings(), [""; 0]);

    let made = containers.create_task_list("Garden", ACC).await.unwrap();
    assert!(names().1.contains(&made.name));

    let shared = store.db.shared();
    let repo = OverridesRepo::new(&shared);
    repo.set("sink", ContainerKind::TaskList, "Spüle").unwrap();
    let below = containers.lists_below(ACC, "both");
    let below: Vec<&str> = below.iter().map(|list| &*list.name).collect();
    assert_eq!(below, ["List kitchen", "Spüle"]);
    store.heard.take();
    containers.delete_task_list("both").await.unwrap();
    assert_eq!(store.views.listings(), ["calendars"]);
    let (calendars, mut lists, _) = names();
    assert_eq!(calendars, ["Cal other"]);
    lists.sort();
    assert_eq!(lists, ["Garden", "List other"]);
    let heard = store.heard.take();
    assert_eq!(
        heard[..3],
        ["removed both", "removed kitchen", "removed sink"]
    );
}

/// The scheduling hears of a deleted container of the local store too.
#[tokio::test]
async fn a_deleted_local_container_is_told_and_heard() {
    let store = Store::new();
    let containers = store.containers();
    let calendar = containers.create_calendar("Work", None).unwrap().id;
    let list = containers.create_task_list("Work", LOCAL_ID).await;
    let list = list.unwrap().id;
    let book = containers.create_contact_list("Work", None).unwrap().id;
    containers.delete_calendar(&calendar).unwrap();
    assert_eq!(store.heard.take(), ["changed"]);
    containers.delete_task_list(&list).await.unwrap();
    assert_eq!(store.heard.take(), ["changed"]);
    containers.delete_contact_list(&book).unwrap();
    assert_eq!(store.heard.take(), ["contacts changed"]);
    assert_eq!(
        store.told().await[2..],
        [
            format!("calendar.deleted {calendar}"),
            format!("task_list.deleted {list}"),
        ]
    );
}
