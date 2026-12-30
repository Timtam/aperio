//! What is said and asked around an account, against the adapters of `account_host`'s tests.

use cal_core::message::spoken::say;
use cal_core::outcome::Stands;
use serde_json::{json, Value};
use sync_engine::SecretSlot;

use super::*;
use crate::account_host::tests::{caldav, object, Device};
use crate::account_host::{AccountOffer, AccountRepair};
use crate::account_setup::has_builtin_client;
use crate::accounts::AdapterKind;
use crate::sync_target::select_account;
use crate::user_prefs::UserPrefsRepo;

impl Device {
    fn actions(&self) -> AccountActions<'_> {
        AccountActions {
            host: self.host(),
            lang: "de",
        }
    }
}

fn new(kind: &str) -> AccountFormOn {
    AccountFormOn::New {
        adapter_kind: kind.into(),
    }
}

fn of(account: &Account) -> AccountFormOn {
    AccountFormOn::Account {
        account_id: account.id.clone(),
    }
}

fn save(form: AccountFormOn, name: &str, values: Value) -> AccountToSave {
    AccountToSave {
        form,
        name: Some(name.into()),
        values: FormValues(object(values)),
    }
}

fn german(message: &Message) -> String {
    say("de", message)
}

fn field<'f>(form: &'f AccountForm, key: &str) -> &'f crate::account_form::AccountFormField {
    let mut fields = form.fields.iter();
    fields.find(|field| field.key == key).unwrap()
}

#[tokio::test]
async fn the_form_of_a_new_account_starts_with_what_its_adapter_says() {
    let device = Device::new();
    let form = |kind: &str| device.actions().form(&new(kind)).unwrap();
    let sftp = form("sftp").unwrap();
    assert_eq!(sftp.name, "");
    assert_eq!(field(&sftp, "port").value, "22");
    assert!(field(&sftp, "host").required);
    assert!(!field(&sftp, "auth_method").options.is_empty());
    assert!(sftp.can_test && !sftp.signs_in);
    assert!(sftp.notes.is_empty());
    assert!(form("zoom").is_none());

    // The registration to sign in with is asked for only where this build has none.
    let google = form("google").unwrap();
    let (_, schema) = device.host().served("google").unwrap();
    let is_builtin = has_builtin_client(schema.oauth.as_ref().unwrap());
    let mut fields = google.fields.iter();
    assert_eq!(fields.any(|field| field.key == "client_id"), !is_builtin);
    assert!(google.signs_in);
    assert_eq!(google.notes.len(), if is_builtin { 1 } else { 2 });
}

#[tokio::test]
async fn the_form_of_an_account_holds_what_is_stored_but_its_password() {
    let device = Device::new();
    let account = device.adds("caldav", caldav()).unwrap();
    let form = device.actions().form(&of(&account)).unwrap().unwrap();
    assert_eq!(form.name, "Work");
    assert_eq!(field(&form, "username").value, "alice");
    let secret = field(&form, "secret");
    assert_eq!(secret.value, "");
    assert!(!secret.required, "left empty it stays as it is");
    let notes: Vec<_> = form.notes.iter().map(german).collect();
    assert_eq!(
        notes,
        ["Ein leeres Passwort- oder Token-Feld behält den gespeicherten Wert."]
    );
    assert!(!serde_json::to_string(&form).unwrap().contains("hunter2"));

    let signed_in = json!({ "access_token": "a", "refresh_token": "r" });
    let google = device.signs_in("google", signed_in).unwrap();
    let form = device.actions().form(&of(&google)).unwrap().unwrap();
    let mut fields = form.fields.iter();
    assert!(!fields.any(|field| field.key.starts_with("client_")));
    assert!(!form.signs_in);
}

/// By the name the field has on screen, and the first one from the top.
#[tokio::test]
async fn what_a_form_lacks_is_said_by_the_name_of_its_field() {
    let device = Device::new();
    let refused = |save: AccountToSave| device.actions().refused(&save).map(|why| german(&why));
    let caldav_with = |key: &str, value: &str| {
        let mut values = caldav();
        values[key] = json!(value);
        save(new("caldav"), "Work", values)
    };
    assert_eq!(refused(save(new("caldav"), "Work", caldav())), None);
    assert_eq!(
        refused(save(new("caldav"), "  ", caldav())).unwrap(),
        "Bitte gib einen Anzeigenamen ein."
    );
    let form = device.actions().form(&new("caldav")).unwrap().unwrap();
    for key in ["server_url", "username", "secret"] {
        let label = &field(&form, key).label;
        let why = refused(caldav_with(key, " ")).unwrap();
        assert!(why.contains(label.as_str()), "{why} / {label}");
    }
    assert_eq!(
        refused(save(new("zoom"), "Work", json!({}))).unwrap(),
        "Kein installierter Adapter bedient dieses Konto."
    );

    let sftp = |port: &str| {
        let values =
            json!({ "host": "h", "user": "u", "password": "p", "path": "/a", "port": port });
        refused(AccountToSave {
            name: None,
            ..save(new("sftp"), "", values)
        })
    };
    // A dataset can also be kept in a folder of this device, which no plugin is needed for.
    let folder = |path: &str| {
        refused(AccountToSave {
            name: None,
            ..save(new("local"), "", json!({ "remote_root": path }))
        })
    };
    let form = device.actions().form(&new("local")).unwrap().unwrap();
    assert_eq!(form.fields.len(), 1);
    assert_eq!(field(&form, "remote_root").label, "Ordner");
    assert_eq!(folder("D:\\Aperio"), None);
    assert!(folder(" ").unwrap().contains("Ordner"));

    assert_eq!(sftp("22"), None);
    assert_eq!(
        sftp(""),
        None,
        "it stands for the port the adapter declares"
    );
    assert!(sftp("x").unwrap().contains("eine ganze Zahl"));
    assert!(sftp("70000").unwrap().contains("65535"));
}

/// Its fingerprint is confirmed where the sync is set up.
#[tokio::test]
async fn a_server_nobody_confirmed_is_sent_there() {
    let device = Device::new();
    let values = json!({
        "host": "nas", "user": "alice", "auth_method": "password", "password": "hunter2",
        "path": "/dataset",
    });
    let refused = device.adds("sftp", values).unwrap_err();
    let why = german(&device.actions().why(&new("sftp"), refused));
    assert!(why.contains("bei der Synchronisierung"), "{why}");
}

/// Where a provider cannot be reached or finds nothing at an address, no change is named:
/// none was tried.
#[tokio::test]
async fn what_a_provider_says_is_said_without_a_change() {
    let device = Device::new();
    let why = |err: cal_core::Error| {
        let err = AccountError::Probe(RegistryError::Probe(err));
        german(&device.actions().why(&new("caldav"), err))
    };
    assert_eq!(
        why(cal_core::Error::NotFound("404 /dav".into())),
        "Das hat nicht geklappt: der Anbieter fand es nicht (404 /dav)."
    );
    let unreached = why(cal_core::Error::unreached("no route"));
    let begins = "Das hat nicht geklappt: Aperio hat den Anbieter nicht erreicht";
    assert!(unreached.starts_with(begins), "{unreached}");
    assert!(!unreached.contains("geändert"), "{unreached}");
}

/// An account that is there needs no password typed again.
#[tokio::test]
async fn a_blank_password_is_taken_in_the_form_of_an_account() {
    let device = Device::new();
    let account = device.adds("caldav", caldav()).unwrap();
    let mut values = caldav();
    values["secret"] = json!("");
    let edited = save(of(&account), "Work", values);
    assert_eq!(device.actions().refused(&edited), None);
    device
        .secrets
        .delete(&account.id, SecretSlot::Password)
        .unwrap();
    assert!(device.actions().refused(&edited).is_some());
}

/// Only for the first account that brings contacts, and until it was read.
#[tokio::test]
async fn the_notice_about_contacts_comes_once() {
    let device = Device::new();
    let added = |account: Account| device.actions().added(account);
    let feed = json!({ "feed_url": "https://example.invalid/feed.ics" });
    let feed = added(device.adds("ical", feed).unwrap());
    assert_eq!(german(&feed.outcome.said), "Work hinzugefügt.");
    assert_eq!(feed.outcome.stands, Stands::Whole);
    assert_eq!(feed.notice, None, "a feed has no contacts");

    let account = device.adds("caldav", caldav()).unwrap();
    let notice = added(account.clone()).notice.unwrap();
    assert_eq!(notice.link, None, "the server is one's own");
    assert_eq!(notice.lines.len(), 3);

    let tokens = json!({ "access_token": "a", "refresh_token": "r" });
    let google = device.signs_in("google", tokens).unwrap();
    let notice = added(google).notice.unwrap();
    let link = notice.link.unwrap();
    assert!(german(&link.label).contains("Google"));
    assert!(german(notice.lines.last().unwrap()).contains("Google"));
    assert!(link.url.starts_with("https://"));

    let prefs = UserPrefsRepo::new(&device.shared);
    prefs.set(PRIVACY_NOTICE_READ, "true").unwrap();
    assert_eq!(added(account).notice, None);
}

#[tokio::test]
async fn a_password_typed_again_is_said_and_an_empty_one_refused() {
    let device = Device::new();
    let account = device.adds("caldav", caldav()).unwrap();
    let typed = device.actions().set_secret(&account.id, " new ");
    assert_eq!(
        german(&typed.outcome.said),
        "Zugangsdaten für Work aktualisiert."
    );
    assert_eq!(typed.account.unwrap().account.id, account.id);
    let held = || device.holds(&account, SecretSlot::Password);
    assert_eq!(held().as_deref(), Some("new"));

    let empty = device.actions().set_secret(&account.id, "  ");
    assert_eq!(empty.outcome.stands, Stands::Nothing);
    assert!(german(&empty.outcome.said).starts_with("Bitte fülle"));
    assert_eq!(held().as_deref(), Some("new"));
}

/// Which device lacks the secret of an account's own registration is a thing to ask for,
/// not a failure.
#[tokio::test]
async fn a_registration_whose_secret_is_missing_is_asked_for() {
    let device = Device::new();
    let tokens = json!({ "access_token": "a", "refresh_token": "r" });
    let google = device.signs_in("google", tokens).unwrap();
    let client = SecretSlot::OauthClientSecret;
    device.secrets.delete(&google.id, client).unwrap();
    let host = device.host();
    let lacking = host.renewal(&google.id, None).unwrap();
    let err = lacking.choice().err().unwrap().into();
    let done = device.actions().failed(&of(&google), err);
    assert!(done.needs_client_secret);
    assert!(german(&done.outcome.said).contains("OAuth-Client-Secret"));
    let other = device
        .actions()
        .failed(&of(&google), AccountError::Cancelled);
    assert!(!other.needs_client_secret);
    assert_eq!(german(&other.outcome.said), "Anmeldung abgebrochen.");
}

#[tokio::test]
async fn an_account_is_removed_only_once_you_said_so() {
    let device = Device::new();
    let account = device.adds("caldav", caldav()).unwrap();
    let said = |json: Value| serde_json::from_value::<Said>(json).unwrap();
    let remove = |id: &str, answers: Value| {
        let actions = device.actions();
        actions.remove(id, &device.operations, &said(answers))
    };
    let nothing = json!({ "answers": {}, "go": false });
    let Step::Ask(asked) = remove(&account.id, nothing.clone()) else {
        panic!("it goes without a question");
    };
    assert!(german(&asked.text).contains("Work"));
    assert_eq!(device.added(), 1);

    let Step::Refused { why } = remove("local", nothing.clone()) else {
        panic!("the store of the device went");
    };
    assert_eq!(german(&why), "Das lokale Konto kann nicht entfernt werden.");
    let prefs = UserPrefsRepo::new(&device.shared);
    select_account(&prefs, Some(&account.id)).unwrap();
    let Step::Refused { why } = remove(&account.id, nothing) else {
        panic!("the device goes on syncing into it");
    };
    assert!(german(&why).contains("synchronisiert sich über dieses Konto"));
    select_account(&prefs, None).unwrap();

    let answers = json!({ (asked.id.clone()): asked.choices[0].id });
    let Step::Done(gone) = remove(&account.id, json!({ "answers": answers, "go": true })) else {
        panic!("it asks once more");
    };
    assert_eq!(german(&gone.said), "Work gelöscht.");
    assert_eq!(device.added(), 0);
}

#[tokio::test]
async fn an_account_offers_what_can_be_done_with_it() {
    use AccountOffer::*;
    let device = Device::new();
    let caldav = device.adds("caldav", caldav()).unwrap();
    let tokens = json!({ "access_token": "a", "refresh_token": "r" });
    let google = device.signs_in("google", tokens).unwrap();
    let webex = device
        .signs_in("webex", json!({ "refresh_token": "r" }))
        .unwrap();
    // Its key is not trusted yet, so it does not open.
    let sftp = AdapterKind::new("sftp");
    let sftp = device.host().repo().create(sftp, "Work", "{}").unwrap();
    let rows = device.host().rows(Some("de")).unwrap();
    let row = |id: &str| rows.iter().find(|row| row.account.id == id).unwrap();

    assert_eq!(row("local").offers, [Rename]);
    assert_eq!(row("local").repair, None);
    assert_eq!(row(&caldav.id).offers, [Rename, Edit, Resync, Remove]);
    let form = device.actions().form(&new("caldav")).unwrap().unwrap();
    let label = field(&form, "secret").label.clone();
    assert_eq!(row(&caldav.id).repair, Some(AccountRepair::Enter { label }));
    assert_eq!(row(&google.id).repair, Some(AccountRepair::SignIn));
    // Neither has calendars, lists or address books of its own.
    assert_eq!(row(&webex.id).offers, [Rename, Remove]);
    assert_eq!(row(&sftp.id).offers, [Rename, Remove]);
}
