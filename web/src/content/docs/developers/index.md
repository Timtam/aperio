---
title: "Aperio — Developer Documentation"
---

Aperio is an accessible, cross-platform calendar and task planner. It aims
to be **fully usable with a screen reader** without ever leaving the
application/focus mode, while remaining a fast, native desktop app.

This book is for **contributors to the application itself**. If you instead
want to write a *plugin* (a new calendar/task/contact provider, a sync
backend, or a video-conferencing integration), read the
[Plugin Developer Documentation](/plugins/).

## The stack at a glance

- **Backend / host:** Rust (`crates/aperio-host` over `crates/host-core`). It
  owns the SQLite database, the sync engine and the plugin host, and answers
  the UI's calls. On the desktop it is packaged in a
  [Tauri 2](https://tauri.app) application, on the phone in a native module.
- **Frontend:** React + TypeScript built with Vite on the desktop
  ([aperio-cal/desktop](https://github.com/aperio-cal/desktop)), and React
  Native on the phone
  ([aperio-cal/mobile](https://github.com/aperio-cal/mobile)). It is a
  thin, accessible view layer — all persistence and provider logic live in
  the backend.
- **Core:** a Cargo workspace under `crates/` — `cal-core` (the shared
  domain types, traits and rules), the host around it, and what adapters
  share.
- **Adapters:** one repository per provider, which each app names in its
  `Cargo.toml`.

## The repositories

| Repository | What it holds |
|---|---|
| [Timtam/aperio](https://github.com/Timtam/aperio) | The core, what the apps share, this documentation, and the issues of all of them |
| [aperio-cal/desktop](https://github.com/aperio-cal/desktop) | The app for Windows, macOS and Linux |
| [aperio-cal/mobile](https://github.com/aperio-cal/mobile) | The app for iOS and Android |
| [aperio-cal/caldav](https://github.com/aperio-cal/caldav) | Adapter: CalDAV and CardDAV: iCloud, Nextcloud, mailbox.org and others |
| [aperio-cal/dropbox](https://github.com/aperio-cal/dropbox) | Adapter: Dropbox, a place for the sync |
| [aperio-cal/ews](https://github.com/aperio-cal/ews) | Adapter: Microsoft Exchange over EWS |
| [aperio-cal/ftp](https://github.com/aperio-cal/ftp) | Adapter: FTPS, a place for the sync |
| [aperio-cal/google](https://github.com/aperio-cal/google) | Adapter: Google, and Google Drive as a place for the sync |
| [aperio-cal/ical](https://github.com/aperio-cal/ical) | Adapter: iCalendar feeds, read only, and .ics files for the import |
| [aperio-cal/microsoft-graph](https://github.com/aperio-cal/microsoft-graph) | Adapter: Microsoft 365 and Outlook.com |
| [aperio-cal/sftp](https://github.com/aperio-cal/sftp) | Adapter: SFTP, a place for the sync |
| [aperio-cal/todoist](https://github.com/aperio-cal/todoist) | Adapter: Todoist |
| [aperio-cal/vikunja](https://github.com/aperio-cal/vikunja) | Adapter: Vikunja |
| [aperio-cal/webdav](https://github.com/aperio-cal/webdav) | Adapter: WebDAV, a place for the sync |
| [aperio-cal/webex](https://github.com/aperio-cal/webex) | Adapter: Cisco Webex meetings |

## How to read this book

| Chapter | What you'll find |
|---|---|
| [Getting Started](/developers/getting-started/) | Prerequisites, cloning, running a dev build, the commands you'll use daily. |
| [Architecture](/developers/architecture/) | How the host, frontend, and plugin system fit together; the data and sync paths. |
| [Contributing](/developers/contributing/) | Branching, commits, the accessibility-as-a-gate rule, code style. |
| [Testing](/developers/testing/) | Unit and adapter tests, the accessibility test matrix, CI. |
| [Adapters](/developers/adapters/overview/) | Per-provider notes: protocol, auth, quirks, how to test. |

The authoritative design spec is `DESIGN.md` at the repository root. This
book distills the parts a contributor needs day to day; when in doubt,
`DESIGN.md` wins.
