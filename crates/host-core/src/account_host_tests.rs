//! What is done with an account, against real adapters: a feed and a calendar server that
//! type their credential, and two providers with a sign-in of their own.

use std::collections::BTreeSet;
use std::sync::Arc;

use plugin_core::manifest::PluginManifest;
use serde_json::json;
use sync_engine::test_support::FakeSecrets;
use sync_engine::SecretError;

use super::*;
use crate::credential_sync::PREF_E2E_ENABLED;
use crate::db::DbHandle;
use crate::startup::{open, Opened};
use crate::sync_target::select_account;
use crate::write_fixture::{learns_caldav, with_google, NoViews};

struct Device {
    parts: Opened,
    operations: Operations,
    shared: SharedConn,
    secrets: Arc<dyn SecretStore>,
    plugins: Arc<PluginManager>,
    // Last: what is open in it closes before.
    dir: tempfile::TempDir,
}

/// Every plugin the tests here ask for. Leaked for the life of the process, as every
/// descriptor is.
fn plugins() -> PluginManager {
    let plugins = with_google();
    learns_caldav(&plugins);
    let learns = |manifest, descriptor, destroy| {
        let manifest = PluginManifest::from_bytes(manifest).unwrap();
        plugins
            .register_static(manifest, descriptor, destroy)
            .unwrap();
    };
    unsafe {
        use {adapter_ical_plugin as ical, adapter_webex_plugin as webex};
        learns(ical::MANIFEST, ical::build_descriptor(), ical::DESTROY_FN);
        learns(
            webex::MANIFEST,
            webex::build_descriptor(),
            webex::DESTROY_FN,
        );
        use adapter_sftp_plugin as sftp;
        learns(sftp::MANIFEST, sftp::build_descriptor(), sftp::DESTROY_FN);
    }
    plugins
}

impl Device {
    /// A device that encrypts, so that what it offers of its credentials is in the log.
    fn new() -> Self {
        Self::with(Arc::new(FakeSecrets::default()))
    }

    fn with(secrets: Arc<dyn SecretStore>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = DbHandle::open(dir.path().join("aperio.sqlite")).unwrap();
        let shared = db.shared();
        let plugins = Arc::new(plugins());
        let parts = open(&db, dir.path(), &secrets, &plugins, "0.0.0");
        UserPrefsRepo::new(&shared)
            .set(PREF_E2E_ENABLED, "true")
            .unwrap();
        Self {
            operations: Operations::new(
                Arc::clone(&parts.registry),
                Arc::clone(&parts.cache),
                db,
                Arc::clone(&parts.sync.writer),
                Arc::new(NoViews),
            ),
            parts,
            shared,
            secrets,
            plugins,
            dir,
        }
    }

    fn host(&self) -> AccountHost<'_> {
        AccountHost {
            db: &self.shared,
            secrets: self.secrets.as_ref(),
            plugins: &self.plugins,
            registry: &self.parts.registry,
            event_log: &self.parts.sync.writer,
        }
    }

    fn adds(&self, kind: &str, values: Value) -> Result<Account> {
        let kind = AdapterKind::new(kind);
        self.host().connect(kind, " Work ", &object(values), None)
    }

    /// Adds an account of `kind` with a registration of its own.
    fn signs_in(&self, kind: &str, tokens: Value) -> Result<Account> {
        let values = object(json!({ "client_id": "mine", "client_secret": "s3cret" }));
        let (_, schema) = self.host().served(kind)?;
        let choice = chosen_client(schema.oauth.as_ref().unwrap(), &values)?;
        let signed_in = Some(SignedIn { choice, tokens });
        let kind = AdapterKind::new(kind);
        self.host().connect(kind, "Work", &values, signed_in)
    }

    fn holds(&self, account: &Account, slot: SecretSlot) -> Option<String> {
        self.secrets.retrieve(&account.id, slot).ok()
    }

    fn opened(&self, account: &Account) -> bool {
        self.parts.registry.has_adapter(&account.id)
    }

    fn added(&self) -> usize {
        self.host().repo().list().unwrap().len() - 1
    }

    fn lacking(&self) -> Vec<String> {
        let rows = self.host().rows_without_credentials(None).unwrap();
        rows.into_iter().map(|row| row.account.id).collect()
    }

    /// What this device wrote for the others since it was last asked.
    async fn told(&self) -> Vec<(String, Value)> {
        assert!(self.parts.sync.writer.flush().await);
        let pending = self.dir.path().join("sync").join("log").join("pending");
        let mut told = Vec::new();
        for file in std::fs::read_dir(pending).unwrap() {
            let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
            for line in text.lines() {
                let line: Value = serde_json::from_str(line).unwrap();
                let op = line["type"].as_str().unwrap_or_default();
                if op.starts_with("account.") || op.starts_with("credential.") {
                    told.push((op.to_string(), line["payload"].clone()));
                }
            }
        }
        told
    }
}

fn object(values: Value) -> Values {
    match values {
        Value::Object(values) => values,
        other => panic!("{other} is no object"),
    }
}

fn ops(told: &[(String, Value)]) -> Vec<&str> {
    told.iter().map(|(op, _)| op.as_str()).collect()
}

fn caldav() -> Value {
    json!({
        "server_url": "https://dav.example.invalid/",
        "username": "alice",
        "secret": "hunter2",
    })
}

fn config(account: &Account) -> Value {
    serde_json::from_str(&account.config_json).unwrap()
}

/// A keychain that does not take anything.
#[derive(Default)]
struct Locked(FakeSecrets);

impl SecretStore for Locked {
    fn store(&self, _: &str, _: SecretSlot, _: &str) -> std::result::Result<(), SecretError> {
        Err(SecretError::Backend("locked".into()))
    }
    fn retrieve(&self, id: &str, slot: SecretSlot) -> std::result::Result<String, SecretError> {
        self.0.retrieve(id, slot)
    }
    fn delete(&self, id: &str, slot: SecretSlot) -> std::result::Result<(), SecretError> {
        self.0.delete(id, slot)
    }
    fn delete_all(&self, id: &str) -> std::result::Result<(), SecretError> {
        self.0.delete_all(id)
    }
}

#[tokio::test]
async fn an_account_is_added_opened_and_told() {
    let device = Device::new();
    let account = device.adds("caldav", caldav()).unwrap();
    assert_eq!(account.display_name, "Work");
    assert!(device.opened(&account));
    let password = device.holds(&account, SecretSlot::Password);
    assert_eq!(password.as_deref(), Some("hunter2"));
    assert!(!account.config_json.contains("hunter2"));

    let told = device.told().await;
    assert_eq!(ops(&told), ["credential.set", "account.created"]);
    assert_eq!(told[0].1["secret"], "hunter2");
    assert_eq!(told[1].1["config_json"], json!(account.config_json));

    // What the list says beside the row comes from the plugin.
    let rows = serde_json::to_value(device.host().rows(Some("de")).unwrap()).unwrap();
    let mut rows = rows.as_array().unwrap().iter();
    let row = rows.find(|row| row["id"] == json!(account.id)).unwrap();
    assert_eq!(row["plugin_loaded"], json!(true));
    assert_eq!(row["is_videoconference"], json!(false));
    assert!(!row["kind_name"].as_str().unwrap().is_empty());
}

#[tokio::test]
async fn an_account_without_a_name_or_an_adapter_is_not_added() {
    let device = Device::new();
    let unnamed = device
        .host()
        .connect(AdapterKind::new("caldav"), "  ", &object(caldav()), None);
    let empty = |err| matches!(err, AccountError::Setup(AccountSetupError::InvalidInput(_)));
    assert!(empty(unnamed.unwrap_err()));
    let unserved = device.adds("zoom", json!({})).unwrap_err();
    assert!(matches!(unserved, AccountError::Unserved(_)));
    assert_eq!(device.added(), 0);
}

/// Whatever breaks off, the next try starts from nothing.
#[tokio::test]
async fn an_account_that_cannot_be_kept_leaves_nothing() {
    let device = Device::with(Arc::new(Locked::default()));
    let values = json!({
        "host": "sftp.example.invalid",
        "user": "alice",
        "path": "/aperio",
        "auth_method": "key",
        "key_path": "C:/keys/id",
        "key_passphrase": "p",
    });
    let refused = device.adds("sftp", values).unwrap_err();
    assert!(matches!(
        refused,
        AccountError::Setup(AccountSetupError::Secret(_))
    ));
    assert_eq!(device.added(), 0);
    let local = "SELECT COUNT(*) FROM user_prefs WHERE value LIKE '%C:/keys/id%'";
    let left: i64 = {
        let conn = device.shared.lock().unwrap();
        conn.query_row(local, [], |row| row.get(0)).unwrap()
    };
    assert_eq!(left, 0, "nor where its key was");
    assert!(device.told().await.is_empty());
}

/// Every credential that lasts goes to the other devices, the client secret as well: without
/// it their refresh token is worth nothing. The access token does not.
#[tokio::test]
async fn a_sign_in_offers_every_credential_that_lasts() {
    let device = Device::new();
    let tokens = json!({ "refresh_token": "lasts", "access_token": "short" });
    let account = device.signs_in("google", tokens).unwrap();
    assert!(device.opened(&account));
    let access = device.holds(&account, SecretSlot::AccessToken);
    assert_eq!(access.as_deref(), Some("short"));

    let told = device.told().await;
    let offered: BTreeSet<_> = told
        .iter()
        .filter(|(op, _)| op == "credential.set")
        .map(|(_, data)| {
            (
                data["slot"].as_str().unwrap(),
                data["secret"].as_str().unwrap(),
            )
        })
        .collect();
    let lasting = [
        ("oauth_client_secret", "s3cret"),
        ("refresh_token", "lasts"),
    ];
    assert_eq!(offered, BTreeSet::from(lasting));
    assert_eq!(config(&account)["client_id"], "mine");
    assert!(!account.config_json.contains("s3cret"));
}

#[tokio::test]
async fn a_sign_in_without_a_lasting_token_adds_nothing() {
    let device = Device::new();
    for tokens in [json!({}), json!({ "refresh_token": " " })] {
        let refused = device.signs_in("webex", tokens).unwrap_err();
        assert!(matches!(refused, AccountError::Protocol(_)), "{refused}");
    }
    assert_eq!(device.added(), 0);
}

/// A second device has the account and not its client secret: it is asked for, and kept once
/// the sign-in went through with it.
#[tokio::test]
async fn an_account_is_signed_in_anew_with_its_own_registration() {
    let device = Device::new();
    let tokens = json!({ "refresh_token": "first" });
    let account = device.signs_in("webex", tokens).unwrap();
    let slot = SecretSlot::OauthClientSecret;
    let host = device.host();

    // Held here: nothing is asked, and nothing is written again.
    let renewal = host.renewal(&account.id, None).unwrap();
    let choice = renewal.choice().unwrap();
    assert_eq!(choice.client.secret.as_deref(), Some("s3cret"));
    let before = device.told().await.len();
    let tokens = json!({ "refresh_token": "second" });
    let renewed = host.renewed(renewal, &SignedIn { choice, tokens }).unwrap();
    assert_eq!(renewed.id, account.id);
    assert_eq!(config(&renewed)["client_id"], "mine");
    assert!(!renewed.config_json.contains("s3cret"), "{renewed:?}");
    let told = device.told().await.split_off(before);
    assert_eq!(ops(&told), ["credential.set", "account.updated"]);
    assert_eq!(told[0].1["secret"], "second");

    device.secrets.delete(&account.id, slot).unwrap();
    let asked = host.renewal(&account.id, Some(" ")).unwrap().choice();
    assert!(matches!(
        asked,
        Err(AccountSetupError::ClientSecretRequired(_))
    ));
    let renewal = host.renewal(&account.id, Some(" typed ")).unwrap();
    let choice = renewal.choice().unwrap();
    let nothing = SignedIn {
        choice,
        tokens: json!({}),
    };
    let refused = host.renewed(renewal, &nothing).unwrap_err();
    assert!(matches!(refused, AccountError::Protocol(_)));
    assert_eq!(device.holds(&account, slot), None, "not proved yet");

    let renewal = host.renewal(&account.id, Some(" typed ")).unwrap();
    let choice = renewal.choice().unwrap();
    let tokens = json!({ "refresh_token": "third" });
    let renewed = host.renewed(renewal, &SignedIn { choice, tokens }).unwrap();
    assert_eq!(device.holds(&account, slot).as_deref(), Some("typed"));
    assert!(!renewed.config_json.contains("typed"));
}

/// An account that types its credential has no sign-in to renew, one that signs in nothing to
/// type.
#[tokio::test]
async fn each_account_is_repaired_the_way_its_adapter_says() {
    let device = Device::new();
    let host = device.host();
    let typed = device.adds("caldav", caldav()).unwrap();
    let tokens = json!({ "refresh_token": "lasts" });
    let signed_in = device.signs_in("webex", tokens).unwrap();
    assert!(host.renewal(&typed.id, None).is_err());
    assert!(host.set_secret(&signed_in.id, "x").is_err());
    for unknown in [
        host.renewal("nope", None).err(),
        host.set_secret("nope", "x").err(),
    ] {
        let unknown = unknown.expect("there is no such account");
        assert!(matches!(
            unknown,
            AccountError::Row(AccountsError::NotFound(_))
        ));
    }
}

#[tokio::test]
async fn an_account_without_its_credential_is_named_until_it_has_one() {
    let device = Device::new();
    let feed = json!({ "feed_url": "https://example.invalid/a.ics" });
    device.adds("ical", feed).unwrap();
    let typed = device.adds("caldav", caldav()).unwrap();
    let tokens = json!({ "refresh_token": "lasts" });
    let signed_in = device.signs_in("webex", tokens).unwrap();
    assert!(device.lacking().is_empty(), "a feed needs none");

    device
        .secrets
        .delete(&typed.id, SecretSlot::Password)
        .unwrap();
    let client = SecretSlot::OauthClientSecret;
    device.secrets.delete(&signed_in.id, client).unwrap();
    device.parts.registry.unregister(&typed.id);
    assert_eq!(device.lacking(), [typed.id.clone(), signed_in.id]);

    let before = device.told().await.len();
    device.host().set_secret(&typed.id, "again").unwrap();
    assert!(device.opened(&typed));
    assert_eq!(device.lacking().len(), 1);
    let told = device.told().await.split_off(before);
    assert_eq!(ops(&told), ["credential.set"]);
}

/// The form shows no secret, so a blank one is the one there is.
#[tokio::test]
async fn an_edit_keeps_a_blank_secret_and_what_the_form_does_not_show() {
    let device = Device::new();
    let account = device.adds("caldav", caldav()).unwrap();
    let mut stored = config(&account);
    stored["auth_kind"] = json!("basic");
    let repo = AccountsRepo::new(&device.shared);
    repo.set_config(&account.id, &stored.to_string(), None)
        .unwrap();

    let before = device.told().await.len();
    let mut values = object(json!({
        "server_url": "https://new.example.invalid/",
        "username": "alice",
    }));
    let edited = device.host().update(&account.id, Some("Home"), &values);
    let edited = edited.unwrap();
    assert_eq!(edited.display_name, "Home");
    assert_eq!(
        config(&edited)["server_url"],
        "https://new.example.invalid/"
    );
    assert_eq!(config(&edited)["auth_kind"], "basic");
    let password = || device.holds(&account, SecretSlot::Password);
    assert_eq!(password().as_deref(), Some("hunter2"));
    let told = device.told().await.split_off(before);
    assert_eq!(ops(&told), ["account.updated"]);
    assert_eq!(told[0].1["display_name"], "Home");

    values.insert("secret".into(), json!("hunter3"));
    device.host().update(&account.id, None, &values).unwrap();
    assert_eq!(password().as_deref(), Some("hunter3"));
}

#[tokio::test]
async fn a_name_is_trimmed_and_never_empty() {
    let device = Device::new();
    let account = device.adds("caldav", caldav()).unwrap();
    let before = device.told().await.len();
    let renamed = device.host().rename(&account.id, " Home ").unwrap();
    assert_eq!(renamed.display_name, "Home");
    assert!(device.host().rename(&account.id, "  ").is_err());
    // The store on this device is each device's own.
    device.host().rename("local", "Here").unwrap();
    let told = device.told().await.split_off(before);
    assert_eq!(ops(&told), ["account.updated"]);
}

#[tokio::test]
async fn an_account_goes_with_everything_of_it_unless_the_device_syncs_through_it() {
    let device = Device::new();
    let account = device.adds("caldav", caldav()).unwrap();
    let before = device.told().await.len();
    let goes = || device.host().delete(&account.id, &device.operations);
    let prefs = UserPrefsRepo::new(&device.shared);

    select_account(&prefs, Some(&account.id)).unwrap();
    assert!(matches!(goes().unwrap_err(), AccountError::SyncTarget));
    assert!(device.opened(&account));
    assert!(device.holds(&account, SecretSlot::Password).is_some());

    select_account(&prefs, None).unwrap();
    goes().unwrap();
    assert_eq!(device.added(), 0);
    assert!(!device.opened(&account));
    assert_eq!(device.holds(&account, SecretSlot::Password), None);
    let told = device.told().await.split_off(before);
    assert_eq!(
        told,
        [("account.deleted".into(), json!({ "id": account.id }))]
    );

    assert!(matches!(
        goes().unwrap_err(),
        AccountError::Row(AccountsError::NotFound(_))
    ));
    let local = device.host().delete("local", &device.operations);
    assert!(matches!(
        local.unwrap_err(),
        AccountError::Row(AccountsError::DeleteLocalForbidden)
    ));
}

/// A test keeps nothing, and what its form lacks is said before anyone is asked.
#[tokio::test]
async fn a_test_and_an_action_ask_for_what_they_need_first() {
    let device = Device::new();
    let host = device.host();
    let caldav = AdapterKind::new("caldav");
    let blank = object(json!({ "server_url": "https://dav.example.invalid/" }));
    let lacking = host.test(&caldav, None, &blank).await.unwrap_err();
    assert!(matches!(
        lacking,
        AccountError::Setup(AccountSetupError::InvalidInput(_))
    ));
    let none = host.run_action(&caldav, "discover", &blank).await;
    assert!(matches!(none.unwrap_err(), AccountError::Unserved(_)));
    assert_eq!(device.added(), 0);
}

/// Everything the form or the account says arrives at the provider: without its tenant a
/// Microsoft registration for one organisation could not sign in. Whose registration it is
/// says the one that was settled on, not the row.
#[test]
fn a_sign_in_is_handed_the_whole_form_and_the_settled_registration() {
    let oauth: AccountOauth = serde_json::from_value(json!({
        "client_id_field": "app",
        "client_secret_field": "app_secret",
        "builtin_provider": "google",
    }))
    .unwrap();
    let client = |secret: Option<&str>, builtin| OauthClient {
        id: "C".into(),
        secret: secret.map(str::to_owned),
        builtin,
    };
    let values = object(json!({
        "authority": "contoso",
        "app": "typed",
        "app_secret": "typed",
        "client_source": "builtin",
    }));
    let own = Value::Object(sign_in_args(&oauth, &values, &client(Some("s"), false)));
    let expected = json!({
        "authority": "contoso",
        "app": "C",
        "client_id": "C",
        "app_secret": "s",
        "client_secret": "s",
    });
    assert_eq!(own, expected);
    let builtin = sign_in_args(&oauth, &values, &client(None, true));
    assert_eq!(builtin["client_source"], "builtin");
    assert!(!builtin.contains_key("client_secret"));
    assert!(!builtin.contains_key("app_secret"));
}
