---
title: "The `plugin.json` manifest"
---

Every plugin ships a `plugin.json` next to its shared library. The host
reads it to discover the plugin before loading any code.

## Full example

```json
{
  "id": "com.aperio.cal-adapter-todoist",
  "name": "Aperio Todoist",
  "version": "0.1.0",
  "plugin_type": "adapter",
  "capabilities": ["tasks"],
  "abi_version": 7,
  "min_app_version": "0.1.0",
  "author": "Aperio Contributors",
  "description": "Bundled tasks adapter for Todoist (REST API v2).",
  "tasks": {
    "nested_projects": true,
    "sections": true,
    "manageable_sections": true,
    "deletes_tasks_with_section": true,
    "subtasks": true,
    "move_between_projects": false,
    "create_lists": true,
    "delete_lists": true,
    "manageable": true,
    "member_add_by": "email"
  }
}
```

## Top-level fields

| Field | Type | Required | Meaning |
|---|---|---|---|
| `id` | string | ✅ | Stable reverse-DNS identifier, e.g. `com.example.my-plugin`. The primary key — two plugins can't share it. |
| `name` | string | ✅ | Human-readable display name. |
| `version` | string | ✅ | Plugin version (semver). |
| `plugin_type` | string | ✅ | `"adapter"`, for every provider surface. There is no per-surface type — what a plugin does is its `capabilities`. |
| `capabilities` | string[] | ✅ | Which feature surfaces the plugin fills: any combination of `"calendar"`, `"tasks"`, `"contacts"`, `"sync"`, `"videoconference"`. Must match the non-null pointers in the vtable exactly; the host checks at load time. An adapter that declares none is rejected. A family a new version stops declaring loses its cached data and sync state for every account at the next start (the user's names and colours for its containers stay); a plugin that is missing or does not load keeps everything. |
| `abi_version` | number | ✅ | The ABI the plugin was built against (current: `7`). Must be in the range the host supports — just 7 today, and never above the host's own. See [ABI versions](/plugins/abi-versions/). |
| `min_app_version` | string | ✅ | Lowest version of Aperio's core that can load this plugin. The core has a version of its own (`cal_core::VERSION`); the desktop and phone apps may count differently. |
| `author` | string | ✅ | Author/maintainer. |
| `description` | string | ✅ | One-line description shown in plugin settings. |
| `adapter_kind` | string | — | The value accounts of this adapter carry in the `adapter_kind` column, e.g. `"caldav"`, `"webex"`. Set it if your plugin has accounts; the host builds its kind→plugin map from these. See below. |
| `single_instance` | boolean | — | At most one account of your `adapter_kind` in a database. The host refuses a second one wherever accounts are created. See below. |
| `min_call_gap_ms` | number | — | The least time between the beginnings of two calls for one account, in milliseconds, at most 5000. Absent means none. See below. |
| `adopts_adapter_kinds` | string[] | — | Kinds written by an adapter this plugin has absorbed, so the rows keep resolving here. Resolution only — never offered as its own entry. See below. |
| `kind_names` | object | — | What to call each kind you claim or adopt, keyed by the kind. Without it your accounts are labelled with your plugin's `name` — which is wrong the moment you serve more than one kind. See below. |
| `account` | object | — | What the plugin needs in order to have an account: the fields to ask for, which are secrets, and whether it signs in via OAuth. See below. |
| `file_imports` | object[] | — | The files your plugin reads for an import: a format id, its extensions and media types. You read the file yourself through `aperio_plugin_import_file`. See below. |

## Capability detail blocks

Optional per-capability objects refine what the UI offers. Most flags default
permissively when absent, so you only set what differs. A few are opted into
instead (`task_span`, `one_task_date`, `reminders.after_start`,
`reminders.before_end`): they default to `false`, because claiming them
wrongly costs more than missing them.

### `tasks`

| Field | Meaning |
|---|---|
| `nested_projects` | Task lists nest into a tree (`TaskList.parent_id`). |
| `sections` | Tasks group into sections within a list. |
| `manageable_sections` | The adapter can create/rename/delete sections at the source (`create_section`/`update_section`/`delete_section`). Section *color* is a separate, always-local override, so it doesn't need this. |
| `deletes_tasks_with_section` | Deleting a section at the source deletes the tasks in it too (Todoist). Default `false`: they stay in the list. The host asks before it deletes a section, and says which of the two will happen. |
| `subtasks` | Tasks can carry subtasks. |
| `move_between_projects` | A task can move to a different list. |
| `task_span` | The source can store the END of a task's planned block, so a task can occupy a span in the calendar. Default `false` — opted into, because only the local store, CalDAV (`DURATION`), Vikunja (`end_date`) and Todoist (`duration`) have anywhere to put one. |
| `task_time_of_day` | The source stores a TIME on a task's dates, not just the day. Default `true`. Set `false` where the backend keeps whole days and drops anything finer without complaining (Google Tasks, Exchange) — the editor then leaves the time control out instead of losing the value on the round trip. |
| `one_task_date` | The source has ONE date per task, so a deadline comes back as the planned day (Google Tasks). Default `false`. A change that waits to be sent is then kept the way the source will give it back. |
| `create_lists` / `delete_lists` | The adapter can create/delete task lists at the source. |
| `manageable` | The adapter supports managing list membership/sharing (shows the "manage members" UI). |
| `member_add_by` | How members are added when `manageable`: `"search"` (directory search, e.g. Vikunja) or `"email"` (raw-email invite, e.g. Todoist). |

A calendar-capability block exists analogously for things like recurrence
support. Set only the flags that apply; everything else falls back to the
cal-core-native default.

### `recurrence`

What a series can be in your calendars. Every shape is supported unless the
block says otherwise; these three say how your adapter writes a series, and
default to `false`:

| Field | Meaning |
|---|---|
| `deletions_in_steps` | A new series is created first and its deleted occurrences are removed one by one afterwards (Exchange, Google, Microsoft 365), and the changed ones it takes are written in the same steps. The surfaces then show a wait. |
| `ends_by_date` | The source stores the end of a series as a date in the series' own zone (Exchange, Microsoft 365). |
| `takes_changed_occurrences` | `create_event` writes the occurrences changed on their own (`NewEvent::changed_occurrences`) together with their series, all of them or nothing: in one write (CalDAV), or in steps where `deletions_in_steps` says so (Exchange, Google). With steps, the surfaces leave behind, and count, those that are over before today and those the new series has no occurrence for. Without it the host hands the adapter none, and the surfaces ask before a move, a copy or a duplicate loses them. |

### `reminders`

What your calendars keep of an event's reminders beyond one before or at the
start, which every calendar backend keeps.

| Field | Meaning |
|---|---|
| `after_start` | The backend stores a reminder AFTER the start ("10 minutes after the start"; in iCalendar a positive `TRIGGER`), and with it an all-day reminder at a clock time on the day itself ("on the day, 09:00"). Default `false`. Set it only where such a reminder survives the round trip: the CalDAV adapter and the local store do; Google, Exchange and Outlook count only minutes before the start, and their adapters leave such a reminder out rather than fail the write. The reminder editors offer the kind only where this is `true`, or for a reminder that stays in Aperio. |
| `before_end` | The backend stores a reminder counted from the END ("5 minutes before the end"; in iCalendar `TRIGGER;RELATED=END`). Default `false`. The CalDAV adapter and the local store do; Google, Exchange and Outlook count every reminder from the start, and their adapters leave such a reminder out rather than fail the write (the phone's calendar keeps no reminders at all). The reminder editors offer "before the end" and "at the end" only where this is `true`, or for a reminder that stays in Aperio. |
| `one_before_start` | The backend keeps only ONE reminder before or at the start ("minutes before", 0 included) per event, and the adapter writes the first such reminder it is handed and leaves out the rest. Default `false`. Exchange and Outlook set it. The event editors, moving, copying and importing appointments, and the calendar settings ask before a second one is written, so nothing vanishes without a word. |

```json
"reminders": { "after_start": true, "before_end": true }
```

## `adapter_kind` — the routing key

An account row records which adapter it belongs to as a short string, and that
string is what routes every read and write back to your plugin. Declare the one
your accounts use:

```json
"adapter_kind": "webex"
```

The host holds no list of these. It asks the loaded plugins, so an adapter it
has never seen routes exactly like a bundled one.

Two constraints worth knowing:

- **It is not the plugin id.** The kind is written into every account row and
  travels in every sync payload, so it has to stay byte-stable for the life of
  the data; the plugin id may change when a plugin is renamed or re-homed. You
  are free to use your id as your kind — nothing stops you — but they are two
  separate promises, and only one of them is forever.
- **Two values are reserved:** `local` (the built-in store) and
  `device_calendar` (the device's own calendar over a native bridge). Neither is
  a plugin.

An account whose kind no plugin serves is not an error. It lists like any other
and shows as "plugin missing" — which is exactly what a user sees on a device
that has not installed your plugin yet.

## `kind_names` — what your kinds are called

Every kind you claim in `adapter_kind` or `adopts_adapter_kinds` needs a name a
person can read, because that is what labels an account row, groups the
accounts list and fills the Add-account picker.

```json
"kind_names": {
  "acme": {
    "name": "Acme Calendar (acme.example)",
    "name_key": "kind.acme.name",
    "short_name": "Acme",
    "short_name_key": "kind.acme.short"
  }
}
```

| Field | Meaning |
|---|---|
| `name` | Your own string, used verbatim when no key resolves. Required. |
| `name_key` | Optional key into your `strings` catalogue; takes precedence over `name`. |
| `short_name` | Optional compact form, for surfaces listing many accounts at once. Absent means "the same as `name`", which is right when your name is simply the product's. |
| `short_name_key` | Optional key for the compact form. Either half is enough — a key with no verbatim partner resolves fine. |

The same arrangement as the account-field labels: verbatim text that works with
no catalogue at all, plus a key that wins when you speak the reader's language.

**Aperio does not name your adapter, and cannot.** The names used to live in the
app's own translation files, which meant an adapter it had never heard of could
be installed, connected and synced — and its accounts would still have had no
name. Nothing is worse than it sounds: the app renders a missing translation key
as the key itself, so a screen reader read out "dialogs dot accounts dot kind
name dot acme", once per account, with nothing on screen looking wrong.

If you leave `kind_names` out, your accounts fall back to the plugin's own
`name`. That is survivable for a plugin serving one kind and wrong for one
serving two — both rows get the same label.

The same goes for an address book your provider has no name for, such as a
company directory. Give its `ContactList` a `name_key` into your `strings`; its
`name` is what shows without them. The key must not change with the language, and
a book your provider does name has none.

## `file_imports` — files your plugin reads for an import

Aperio imports files (a `.ics` invitation, a calendar export) without parsing
any format itself. A plugin that can read one declares it here and answers the
optional export `aperio_plugin_import_file`, which needs no account: the file
is all there is.

```json
"file_imports": [
  {
    "id": "ics",
    "name": "iCalendar file",
    "name_key": "import.ics.name",
    "extensions": ["ics", "ical"],
    "mime_types": ["text/calendar"]
  }
]
```

- **`id`** is yours, stable within the plugin; the host hands it back on the
  call, so one plugin can read several formats.
- **`name`** is what the open dialog's filter says, verbatim or through
  `name_key` into your `strings`.
- **`extensions`** are lower case and without the dot. The host routes a file
  by its extension; if two plugins claim one, the first in load order reads it.
- **`mime_types`** are the names a phone's share sheet gives the file.

The call gets `{"format": "<id>", "file_name": "…", "content": "<base64>"}` and
answers a JSON `cal_core::FileImport`: the events read, and every part it left
out, named (a task, a note, a part it could not read). A file you cannot read
answers `PLUGIN_CALL_ERR_INVALID` with a short reason: the host says in the
person's language that the file could not be read, and writes your reason to
the log.

A manifest that declares formats without the export offers none of them, and
the host logs a warning at load: a file type in the open dialog that fails on
every file is worse than none. The Rust SDK's `declare_import_file!` writes the
export; see [the Rust SDK](/plugins/rust-sdk/#reading-files-for-an-import).

## `single_instance` — one account per database

For an adapter whose account stands for something there is only one of where
Aperio runs. The in-tree user is the phone's own calendars and reminders: a
second account of them showed every calendar twice.

```json
"adapter_kind": "device_calendar",
"single_instance": true
```

- **Creation only.** The host refuses to create a second account of your
  `adapter_kind`, at every door that creates accounts (both hosts' connect
  paths and the sync-target form). The generic connect paths ask before a
  provider sign-in starts; the phone's OAuth sign-in and the desktop's older
  Google and Microsoft commands are refused at the insert, after it. Rows that
  already exist, or that arrive from another device by sync, are neither
  merged nor refused.
- **Your own kind.** It limits `adapter_kind`, never an adopted kind (those
  cannot be created anyway). A manifest that sets it without an
  `adapter_kind` is refused at load time.
- **Pickers.** `AdapterKindInfo.single_instance` tells an Add-account picker
  that a second account is not possible. Today only the phone's "This device"
  entry acts on it and leads to the existing account; other pickers still
  offer the kind, and a second attempt is refused with `conflict`.
- **Older hosts** ignore the key. If your plugin relies on it, raise
  `min_app_version`. It is ABI-transparent.

## `min_call_gap_ms` — how fast you may be asked

Providers limit how many requests an account may send. The host spaces its calls
so that an account stays below that limit, and it knows no provider's numbers:
you declare them.

```json
"min_call_gap_ms": 100
```

- **A call is one method of your vtable.** If a method sends several requests,
  leave more room.
- **Every call of an account keeps the gap**, reads and writes, across all the
  families you serve. What the user does goes first, then what they opened, then
  changes that waited, then the background refresh.
- **When you answer busy, the host leaves more room by itself**: a second at
  first, twice as much after each further busy answer, up to five seconds, and
  less again with every call you answer. Only changes that waited and the
  background refresh keep that longer gap. Report busy as such, with the wait the
  provider named if there is one, instead of sleeping inside the call.
- **Leave the slot of a call you do not offer empty** (`NULL`) rather than
  answering "unsupported". The changes since the last time, the sections of a list
  and the current user, which Aperio asks for by itself again and again, then take
  no turn at all.
- **Leave it out** if you ask no server, or one without a limit.
- **Older hosts** ignore the key. It is ABI-transparent.

## `adopts_adapter_kinds` — taking over another adapter's rows

Two adapters sometimes become one: a provider you served with two plugins turns
out to be one account with two capabilities. The problem is the rows that are
already out there. A kind is written into every account row and travels in every
sync payload, so renaming it means rewriting rows on one device and propagating
the rewrite — across devices that are offline, devices on an older version, and
devices where the plugin is not installed at all.

Declare instead that you now serve the old kind:

```json
"adapter_kind": "acme",
"adopts_adapter_kinds": ["acme-drive"]
```

Nothing that was written down changes. `adapter_kind` is what accounts created
from now on carry; the adopted kinds are what existing ones already carry, and
they keep resolving to you.

What you take on with them:

- **Your `open` must accept the config those rows were written with.** The host
  does not translate between the two shapes and could not — it does not know
  what your fields mean. Accept both, or migrate inside your own plugin where
  you know what a value means.
- **Adopted kinds are for resolution, not for offering.** They still appear
  wherever the app DESCRIBES accounts — an account that already carries one has
  to stay visible, groupable and repairable — but never where it CREATES one.
  The Add-account picker and the sync-target form both skip them, so a merged
  adapter is offered once, under one name.
- **An adopted kind still needs its display name.** Account rows are labelled
  from the kind, so give the adopted kind its own `kind_names` entry. You are
  the only one left who knows what those rows were: the adapter that named them
  is gone.
- **Delete the plugin you adopted from.** While both are installed the one that
  declares the kind as its own keeps it, so the adopting half serves nothing —
  and which one a user's accounts bind to depends on what they have installed.

The manifest is rejected at load time if an adopted kind is blank, is listed
twice, repeats your own `adapter_kind`, or appears without one.

## `account` — the connect form

Declare what connecting an account needs, and the host does the rest: it renders
the form on both platforms, collects the values, runs the sign-in, keeps secrets
out of the account row, and hands your plugin back the init config it asked for.

```json
"account": {
  "fields": [
    { "key": "server_url", "kind": "url", "label": "Server URL", "required": true },
    { "key": "username", "kind": "text", "label": "User name", "required": true },
    { "key": "password", "kind": "secret", "secret_slot": "password",
      "label": "Password", "required": true }
  ]
}
```

### Fields

| Field | Meaning |
|---|---|
| `key` | Identifier, and the key this value appears under in your plugin's init config. A non-secret field is persisted in `config_json` under the same key. |
| `kind` | One of the seven below. Drives the control the user gets — including the on-screen keyboard on mobile, which is why `url` is worth distinguishing from `text`. |
| `label` | Your own string. Used verbatim when the app has no translation, which is the normal case for a third-party plugin. |
| `label_key` | Optional key into your own `strings` catalogue, resolved in the user's language; it takes precedence over `label`. |
| `hint` / `hint_key` | Optional explanatory line under the field. Same arrangement. |
| `required` | Whether the form refuses to submit without it. |
| `default` | Starting value — a boolean for `bool`, a string otherwise. A `number` default is a string too (`"22"`), and it must parse. |
| `secret_slot` | Present exactly when the field is a secret. One of `access_token`, `refresh_token`, `password`, `api_token`, `oauth_client_secret`, `key_passphrase`. With end-to-end encryption a credential goes to the user's other devices, except in `access_token` and `key_passphrase`: do not require a field in one of those, or the account opens on no other device. An account that only stores Aperio's own data stays on its device, and so do its credentials. |
| `options` | The choices, for `kind: "choice"`. Each is `{ "value", "label" }` with an optional `label_key`. Rejected on any other kind. |
| `min` / `max` | Accepted range, for `kind: "number"`. Rejected on any other kind. |
| `device_local` | Whether this value stays on the machine that entered it. See below. |
| `sync_only` | Whether this value matters only where the account is the place Aperio's own data is stored, such as a folder name. When another setting changes, Aperio takes the account for another one: it drops what it has cached and asks about the changes that still wait. Secrets, the OAuth client, `device_local` values and an optional value left empty or at its default never count, so a value that decides which data the account shows must not be `device_local`. |

### Kinds

| Kind | Control | Notes |
|---|---|---|
| `text` | Single-line text | The default. |
| `url` | Single-line text | Mobile gets a URL keyboard. |
| `secret` | Masked | Requires — and is required by — `secret_slot`. |
| `bool` | Checkbox | Its value is a JSON boolean. |
| `number` | Numeric entry | Reaches you as a JSON **number**, not as text. |
| `choice` | Closed list | Requires `options`. |
| `directory` / `file` | Path entry | A path on the user's machine. Mark these `device_local`. |

Two of those are worth a paragraph.

**`number` exists because both frontends produce strings.** If your init config
declares `port: u16`, serde will not accept `"22"` — and the failure is the
whole struct, so your adapter never opens and the user sees a deserialisation
error naming a Rust type instead of the field they typed in. Declaring `number`
makes the host convert before you see it, and reject a non-number where the
message can name the field. Declare `min` and `max` as well: only you know that
a port is a `u16`, and without the bound `70000` still reaches you.

**`choice` exists because several adapters do not reject a value outside their
set.** A free-text box lets a typo pick a different transport, and the
connection then behaves differently than the user asked with nothing said. The
set belongs in your manifest, where the host can enforce it.

### Values that stay on one device

An account row travels between a user's devices. Most of what it carries
travels well — a server address, a user name, a client id, the name of a folder
in someone's cloud storage. Some values do not: an SSH private key lives at
`/home/anna/.ssh/id_ed25519` on one machine and somewhere else entirely on the
next, and a folder on a local disk means nothing anywhere else.

Mark those `device_local: true`. They are kept out of the synced part of the
account and stored per device instead; the host merges them back into your init
config before your instance is opened, so you read them under the same key
either way. On a device that has not configured the account, they are simply
absent — give those fields a serde default, or handle their absence.

Only you can answer this. The host cannot tell a filesystem path from a URL by
looking, and guessing wrong is costly in both directions: too eager and the
user retypes settings on every device they own, too shy and one machine's paths
overwrite another's.

A secret needs no such mark. It lives in the platform keychain, never in the
account row, and its slot says whether it goes to the other devices.

**A field is a secret only together with its slot, and a secret never reaches
`config_json`.** That column is documented as non-secret and is appended to the
sync event log unencrypted whenever end-to-end encryption is off, so a secret
there would travel to the user's own sync target in the clear. Both directions
are checked when your manifest loads: a `secret` without a slot and a slot on a
non-secret field both fail the load, with a message saying why.

The cross-device encryption key is **not** in the slot list, and not because it
is filtered — there is no name for it. A manifest cannot ask for it.

### OAuth

Add an `oauth` block when connecting means signing in. The host drives the flow
— system browser on the desktop, a native auth session on mobile, and the
two-phase exchange in between — and knows nothing about your provider.
Endpoints, scopes and the token exchange are yours, behind your
`aperio_plugin_interactive_auth` export.

```json
"oauth": {
  "builtin_provider": "webex",
  "client_id_field": "client_id",
  "client_secret_field": "client_secret",
  "refresh_token_field": "refresh_token"
}
```

| Field | Meaning |
|---|---|
| `client_id_field` | Which declared field holds the client id. Must not be a secret — a client id travels in every authorization URL anyway, and the host needs it in the row to record which registration an account belongs to. |
| `client_secret_field` | Which field holds the client secret, for providers that require one. Omit for a public PKCE client. Must be a secret in the `oauth_client_secret` slot. That field's `required` flag also decides what opening an account does when the keychain holds no client secret: a required one refuses, an optional one opens without it. A keychain that will not *answer* is refused either way. |
| `refresh_token_field` | Init-config key the refresh token is merged under at open time. Omit if you do not want one kept. |
| `access_token_field` | The same for the access token, on the device it was given to: it never goes to the user's other devices, so your adapter has to open without it. Usually omitted, as an adapter that gets one with its first request works the same everywhere. |
| `builtin_provider` | Names a credential set the app build may carry for your provider. Optional. |
| `app_redirect_uri` | The redirect the host hands you where it cannot run a loopback listener — mobile. Defaults to `aperio://oauth-callback`. |

When `builtin_provider` is set **and** the build carries that credential, the
two client fields become optional: leaving both blank signs in with the app's
own registration, and the account records only *which* one it was (a marker plus
a short fingerprint), never the credential. Half a pair — an id typed with the
secret left blank — is refused rather than quietly completed.

Every auth phase is told which registration it signs in with: the arguments
carry `"client_source": "builtin"` for the app's own, and no `client_source`
for a client the user typed in. A plugin may ask for fewer scopes on the app's
own registration. Google, for one, leaves out the Workspace directory there.

A failed phase comes back to the host as an error object (see
[When a call fails](/plugins/abi-reference/#when-a-call-fails)). In Rust, the
handler returns a `plugin_sdk::AuthFailure`, which a `cal_core::Error` or a
text converts into (`?` or `.into()`). Build that error with
`plugin_sdk::auth_error(phase, error)` from the `cal_core::Error` your adapter
maps the failure to: an error that says more than its kind (a throttled token
endpoint's busy answer) stays as it is, so the host says the provider is busy
instead of asking to sign in again; anything else reads `phase: error`.

### `privacy_policy`

```json
"privacy_policy": {
  "provider": "Example",
  "url": "https://example.com/privacy"
}
```

Where your provider says what it keeps of the data an account holds. When a user
adds the first account that brings contacts, Aperio explains once what it stores
itself, and offers a link to this page. `provider` is the provider's name as the
user knows it, and `url` must begin with `https://`. Leave the block out where
the server is the user's own: Aperio then says that the server's policy applies.

### `named_after`

```json
"named_after": "url"
```

The key of the field that says best which place an account is, for an adapter
with `sync`. When a device starts, its owner can describe such a place before
there is an account for it, and nobody asks them for a name. Aperio then calls
the account after what stands in this field, and after the host where the field is
a `url`. The field must be one of `fields`, no `secret` and not `device_local`,
as the name travels to the other devices where the account holds data too.

Without `named_after` the account is called by the kind's short name.
`adapter-checks` accepts that only where no field could name it, or where the
adapter has an `oauth` block: signing in takes an account, which the user names.

### `host_channel`

```json
"host_channel": true
```

Set it if your instances need a capability token to report a rotated credential
back for the host to persist. Off unless asked for: the token is authority, and
authority nobody requested is authority nobody audited.

## Where the host looks

The bundled plugins keep their manifest at `adapter-<provider>-plugin/plugin.json`
in their repository (`aperio-cal/<provider>`) — one per provider, whatever it
serves, because an adapter is no longer a calendar thing or a storage thing but
whichever of those its capabilities say. A distributed
plugin ships the manifest inside its `.aperio` archive alongside the shared
library.
