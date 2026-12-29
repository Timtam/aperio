use host_core::account_setup::{has_builtin_client, OauthClient};
use host_core::accounts::AdapterKind;

use super::pending::spoken;
use super::*;
use crate::calls::accounts::{auth_args, SignInPage};

/// What a page that was closed, or one that was left, hands back.
fn came_back(url: Option<&str>) -> Value {
    json!({ "url": url, "pkce_verifier": "v", "state": "AAAA" })
}

const REDIRECT: &str = "aperio://oauth-callback";

fn accounts_of(host: &Opened) -> Value {
    host.ask("list_accounts", json!({})).unwrap()
}

#[test]
fn a_fresh_host_has_the_store_of_the_device_alone() {
    let (_dir, host) = open_host();
    let accounts = accounts_of(&host);
    assert_eq!(accounts.as_array().unwrap().len(), 1, "{accounts}");
    assert_eq!(accounts[0]["adapter_kind"], "local");
    let gone = delete(&host, "local", json!({}), true);
    assert_eq!(gone["step"], "refused");
}

/// Removes an account and says yes to it; answers the question it asked.
pub(super) fn remove(host: &Opened, id: &str) -> Value {
    let asked = delete(host, id, json!({}), false);
    assert_eq!(asked["step"], "ask", "{asked}");
    let (question, yes) = (asked["id"].as_str().unwrap(), &asked["choices"][0]["id"]);
    let gone = delete(host, id, json!({ question: yes }), true);
    assert_eq!(gone["stands"], "whole", "{gone}");
    asked
}

pub(super) fn delete(host: &Opened, id: &str, answers: Value, go: bool) -> Value {
    let said = json!({ "answers": answers, "go": go });
    let step = json!({ "account_id": id, "said": said });
    host.ask("delete_account", step).unwrap()
}

/// Its token goes to the secret store, and goes with it.
#[test]
fn an_account_goes_with_its_credentials() {
    let (_dir, host) = open_host();
    let account_id = with_tasks(&host, "Tasks");
    let token = || host.secrets.retrieve(&account_id, SecretSlot::ApiToken);
    assert_eq!(token().unwrap(), "tok_123");
    let listed = accounts_of(&host).to_string();
    assert!(listed.contains("Tasks") && !listed.contains("tok_123"));

    remove(&host, &account_id);
    assert!(!accounts_of(&host).to_string().contains("Tasks"));
    assert!(token().is_err());
}

#[test]
fn an_account_is_renamed_where_the_name_is_another() {
    let (_dir, host) = open_host();
    let id = with_tasks(&host, "Tasks");
    let rename = |name: &str| {
        let done = json!({ "id": id, "new_name": name });
        let done = host.ask("rename_account", done).unwrap();
        (spoken(&done["said"]), done["stands"].clone())
    };
    let was = accounts_of(&host);
    assert_eq!(rename(" Tasks "), (String::new(), json!("whole")));
    assert_eq!(accounts_of(&host), was);
    let (said, stands) = rename("Haus");
    assert!(said.contains("Haus"), "{said}");
    assert_eq!(stands, "whole");
    assert!(accounts_of(&host).to_string().contains("Haus"));
    assert_eq!(rename(" ").1, "nothing");
}

#[test]
fn only_an_account_that_signs_in_on_a_page_does_so_again() {
    let (_dir, host) = open_host();
    let redirect = came_back(Some("aperio://oauth-callback?code=c&state=AAAA"));
    let finish = |id: &str| {
        let to = json!({ "to": "renew", "account_id": id, "client_secret": null });
        let done = json!({ "to": to, "redirect": redirect });
        host.ask("finish_sign_in", done).unwrap()
    };
    assert_eq!(finish("nope")["stands"], "nothing");
    // This one has a token that is typed, by what its adapter says of itself.
    let id = with_tasks(&host, "Tasks");
    assert_eq!(finish(&id)["stands"], "nothing");
    let begun = begin(&host, renew(&id));
    assert_eq!(begun["step"], "done");
    assert_eq!(begun["stands"], "nothing");
}

fn begin(host: &Opened, to: Value) -> Value {
    host.ask("begin_sign_in", json!({ "to": to })).unwrap()
}

fn renew(id: &str) -> Value {
    json!({ "to": "renew", "account_id": id, "client_secret": null })
}

/// To add an account of `kind` called Work.
fn add(kind: &str, values: Value) -> Value {
    let form = json!({ "opens": "new", "adapter_kind": kind });
    json!({ "to": "add", "save": { "form": form, "name": "Work", "values": values } })
}

/// Opening the host discards the cache of a family an account's adapter does
/// not serve: an iCal feed has calendars only, so task rows cached for it (a
/// plugin that stopped declaring tasks leaves exactly these) go, and its
/// calendars stay.
#[test]
fn opening_discards_the_cache_of_a_family_the_adapter_does_not_serve() {
    let (dir, host) = open_host();
    host.db
        .with_conn(|c| {
            c.execute_batch(
                "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
                   VALUES ('feed', 'ical', 'Feed', '{\"feed_url\":\"https://example.invalid/feed.ics\"}',
                           '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
                 INSERT INTO cache_calendars (account_id, id, payload, cached_at)
                   VALUES ('feed', 'cal-1', '{}', '2026-01-01T00:00:00Z');
                 INSERT INTO cache_task_lists (account_id, id, payload, cached_at)
                   VALUES ('feed', 'list-1', '{}', '2026-01-01T00:00:00Z');
                 INSERT INTO cache_sync_state (account_id, scope, container_id, last_error)
                   VALUES ('feed', 'task_lists', '', 'down');",
            )
        })
        .unwrap();
    drop(host);

    let host = open_named(&dir, "aperio");
    let left = |of: &str| -> i64 {
        let sql = format!("SELECT COUNT(*) FROM {of}");
        host.db
            .with_conn(|c| c.query_row(&sql, [], |r| r.get(0)))
            .unwrap()
    };
    assert_eq!(left("cache_task_lists WHERE account_id = 'feed'"), 0);
    assert_eq!(
        left("cache_sync_state WHERE account_id = 'feed' AND scope = 'task_lists'"),
        0,
        "its old error went too"
    );
    assert_eq!(left("cache_calendars WHERE account_id = 'feed'"), 1);
}

/// Each linked plugin answers with the page of its provider: the first half of
/// a sign-in reaches no network.
#[test]
fn a_linked_plugin_says_where_to_sign_in() {
    let (_dir, host) = open_host();
    for (plugin, client, page) in [
        (
            "com.aperio.cal-adapter-google",
            "abc.apps.googleusercontent.com",
            "accounts.google.com/o/oauth2/v2/auth",
        ),
        (
            "com.aperio.cal-adapter-microsoft-graph",
            "11111111-2222-3333-4444-555555555555",
            "login.microsoftonline.com/common/oauth2/v2.0/authorize",
        ),
        (
            "com.aperio.sync-adapter-dropbox",
            "dbx-client",
            "dropbox.com/oauth2/authorize",
        ),
    ] {
        let args = json!({
            "phase": "authorize", "client_id": client, "redirect_uri": REDIRECT,
            "authority": "common",
        });
        let answer = host
            .runtime
            .block_on(
                host.plugin_manager
                    .interactive_auth(plugin, &args.to_string()),
            )
            .unwrap();
        let sign_in: SignInPage = serde_json::from_slice(&answer).unwrap();
        let url = sign_in.authorize_url;
        assert!(url.contains(page) && url.contains(client), "{url}");
        assert!(url.contains("aperio%3A%2F%2Foauth-callback"), "{url}");
        assert_eq!(sign_in.pkce_verifier.len(), 43);
        // One sign-in covers what the account can hold for the sync, too.
        assert!(
            !page.contains("google") || url.contains("drive.file"),
            "{url}"
        );
    }
}

/// The page Google is opened with for `client`.
fn google_page(host: &Opened, client: OauthClient) -> String {
    let shared = host.db.shared();
    let (plugin_id, schema) = host.accounts(&shared).served("google").unwrap();
    let oauth = schema.oauth.as_ref().unwrap();
    let args = auth_args(oauth, &serde_json::Map::new(), &client, "authorize", &[]);
    let answer = host
        .runtime
        .block_on(
            host.plugin_manager
                .interactive_auth(&plugin_id, &args.to_string()),
        )
        .unwrap();
    serde_json::from_slice::<SignInPage>(&answer)
        .unwrap()
        .authorize_url
}

/// A sign-in through the build's own registration tells the plugin so, and
/// Google then asks for no Workspace directory; a client the user brought keeps
/// it. Neither asks for the full Calendar scope.
#[test]
fn google_hears_whose_registration_signs_in() {
    let (_dir, host) = open_host();
    let client = |builtin| OauthClient {
        id: "abc.apps.googleusercontent.com".into(),
        secret: None,
        builtin,
    };
    let builtin = google_page(&host, client(true));
    assert!(!builtin.contains("directory.readonly"), "{builtin}");
    assert!(builtin.contains("calendar.events"), "{builtin}");
    let own = google_page(&host, client(false));
    assert!(own.contains("directory.readonly"), "{own}");
    for url in [&builtin, &own] {
        assert!(
            !url.contains("auth%2Fcalendar+") && !url.contains("auth%2Fcalendar&"),
            "{url}"
        );
    }
}

/// A registration typed into the form is the user's own.
#[test]
fn a_typed_google_pair_keeps_the_directory() {
    let (_dir, host) = open_host();
    let values = json!({ "client_id": "abc.apps.googleusercontent.com", "client_secret": "s" });
    let page = begin(&host, add("google", values));
    assert_eq!(page["step"], "open", "{page}");
    let url = page["authorize_url"].as_str().unwrap();
    assert!(url.contains("directory.readonly"), "{url}");
}

/// Signing in again asks for the scopes of the registration the account uses. A
/// row with an id is the user's own client, whatever else it says; one on the
/// build's own registration asks for no directory, or is refused where this
/// build carries none.
#[test]
fn signing_in_to_google_again_keeps_the_registration() {
    let (_dir, host) = open_host();
    let again = |config: &str| {
        let id = AccountsRepo::new(&host.db.shared())
            .create(AdapterKind::new("google"), "G", config)
            .unwrap()
            .id;
        let begun = begin(&host, renew(&id));
        begun["authorize_url"].as_str().map(str::to_owned)
    };
    let own = again(r#"{"client_id":"abc.apps.googleusercontent.com","client_source":"builtin"}"#)
        .unwrap();
    assert!(own.contains("directory.readonly"), "{own}");

    let builtin = again(r#"{"client_source":"builtin"}"#);
    let shared = host.db.shared();
    let (_, schema) = host.accounts(&shared).served("google").unwrap();
    assert_eq!(
        builtin.is_some(),
        has_builtin_client(schema.oauth.as_ref().unwrap())
    );
    if let Some(url) = builtin {
        assert!(!url.contains("directory.readonly"), "{url}");
    }
}

/// A redirect that carries another `state` than the page was opened with
/// (CSRF) is refused by the plugin before any token is asked for, and leaves no
/// account behind. Nor does one that says no, or that says nothing.
#[test]
fn a_sign_in_that_does_not_come_through_adds_nothing() {
    let (_dir, host) = open_host();
    let before = accounts_of(&host);
    let to = add(
        "dropbox",
        json!({ "client_id": "dbx-client", "client_secret": "dbx-secret" }),
    );
    let page = "aperio://oauth-callback";
    for (url, why) in [
        (Some(format!("{page}?code=c&state=BBBB")), "state mismatch"),
        (Some(format!("{page}?error=access_denied")), "abgebrochen"),
        (None, "abgebrochen"),
        (Some(format!("{page}?state=AAAA")), "Autorisierungscode"),
        (Some(format!("{page}?error=server_error")), "server_error"),
    ] {
        let redirect = came_back(url.as_deref());
        let done = json!({ "to": to, "redirect": redirect });
        let done = host.ask("finish_sign_in", done).unwrap();
        assert_eq!(done["stands"], "nothing");
        let said = spoken(&done["said"]);
        assert!(said.contains(why), "{said} / {why}");
    }
    assert_eq!(accounts_of(&host), before);
}

/// What the form lacks is said before the provider's page opens.
#[test]
fn a_page_opens_only_for_a_form_that_can_be_taken() {
    let (_dir, host) = open_host();
    let mut to = add("google", json!({ "client_id": "c", "client_secret": "s" }));
    assert_eq!(begin(&host, to.clone())["step"], "open");
    to["save"]["name"] = json!(" ");
    let refused = begin(&host, to);
    assert_eq!(refused["step"], "done");
    assert!(spoken(&refused["said"]).contains("Anzeigenamen"));
}

/// A button of the form reaches its plugin, which says itself what is wrong
/// with an address it could not look up; an empty one is not even asked for.
#[test]
fn an_action_of_the_form_reaches_its_plugin() {
    let (_dir, host) = open_host();
    for (username, why) in [("nobody", "not a valid email address"), ("", "E-Mail")] {
        let save = json!({
            "form": { "opens": "new", "adapter_kind": "ews" },
            "name": null,
            "values": { "username": username, "password": "x" },
        });
        let asked = json!({ "save": save, "action_key": "discover", "lang": "de" });
        let done = host.ask("run_account_action", asked).unwrap();
        assert_eq!(done["stands"], "nothing");
        let said = spoken(&done["said"]);
        assert!(said.contains(why), "{said}");
    }
}

/// An account is saved from its form, and a stored password stays where its field is empty.
#[test]
fn an_account_is_saved_from_its_form() {
    let (_dir, host) = open_host();
    let id = with_tasks(&host, "Tasks");
    let form = json!({ "opens": "account", "account_id": id });
    let shown = json!({ "form": form, "lang": "de" });
    let shown = host.ask("account_form", shown).unwrap();
    assert_eq!(shown["name"], "Tasks");
    let mut values = serde_json::Map::new();
    for field in shown["fields"].as_array().unwrap() {
        let key = field["key"].as_str().unwrap();
        values.insert(key.to_owned(), field["value"].clone());
    }
    let mut save = json!({ "form": form, "name": "Haus", "values": values });
    let saved = host.ask("save_account", json!({ "save": save })).unwrap();
    assert_eq!(spoken(&saved["said"]), "Haus gespeichert.");
    assert_eq!(saved["account"]["display_name"], "Haus");
    let token = host.secrets.retrieve(&id, SecretSlot::ApiToken);
    assert_eq!(token.unwrap(), "tok_123");

    save["name"] = json!("");
    let refused = json!({ "save": save });
    let refused = host.ask("account_refused", refused).unwrap();
    assert!(spoken(&refused).contains("Anzeigenamen"));
}

/// A plugin switched off on this device is not there for anything, whichever
/// frontend opened the host.
#[test]
fn a_plugin_switched_off_is_not_there_the_next_time() {
    let (dir, host) = open_host();
    let offered = |host: &Opened| {
        let kinds = host.ask("list_adapter_kinds", json!({})).unwrap();
        let mut kinds = kinds.as_array().unwrap().iter();
        kinds.any(|kind| kind["kind"] == "google")
    };
    assert!(offered(&host));
    let key = host_core::user_prefs::plugin_switched_off_key("com.aperio.cal-adapter-google");
    host.ask("set_user_pref", json!({ "key": key, "value": "true" }))
        .unwrap();
    drop(host);
    assert!(!offered(&open_named(&dir, "aperio")));
}
