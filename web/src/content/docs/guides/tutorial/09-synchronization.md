---
title: "09 – Synchronization"
---

Accounts such as Google or iCloud are synced directly with the respective
provider. **Local** calendars and task lists can additionally be
synchronized across multiple devices through your **own storage**. That's
what this chapter is about.

## How synchronization works

Aperio stores your local data as a change log and reconciles it through a
storage location that **you** choose – for example WebDAV, Dropbox, your
Google account's Drive, or another folder shared between your devices. There is no Aperio server; your
data stays with you.

## Setting up synchronization

In Aperio a storage location is an **account** like any other: you add it
under **Settings → Accounts**, and the synchronization settings only ask
which of your accounts holds the dataset.

1. Open the **settings** and go to **Accounts**.
2. Add an account for your storage location (e.g. WebDAV, SFTP, FTPS or
   Dropbox) and enter its address and credentials. Two entries need no
   account of their own: **a folder on this device** is part of Aperio
   itself, and **Google Drive** rides on a Google account you may already
   have for your calendars. For either, skip this step and pick it in the
   next one. **Google Drive is not a separate entry**: a Google account
   can hold the dataset itself, so if you already have one for your
   calendars, skip this step and pick it in the next one.
   Fields that mean a **path on this machine** — the local store's folder, the
   SSH key file for SFTP — have a **Browse …** button beside the input on the
   desktop. Typing stays equal to it: the button is the convenience, the field
   is the way in. Cancel the picker and whatever was in the field stays there.
   There is no such button on the phone, because no system dialog there hands a
   path back.

3. Switch to **Synchronization**. Under **Sync target** you'll find exactly
   the accounts that can hold a dataset.
4. Pick the one you want in the list and choose **Sync through …**. Aperio
   probes the connection before the choice is saved — if it fails, nothing
   changes. If the target already holds a dataset of other devices, Aperio
   asks first: this device merges its data with it on the next sync, and the
   other devices get it too. If the dataset there is encrypted and this device
   does not know its passphrase yet, a field for it appears at the account.
5. Set up the same storage on your second device. Both devices now share the
   same state.

On the **very first launch** the setup wizard asks for the storage location
directly. If a dataset is already there, Aperio asks before joining whether
this device should take it over, naming its state and the devices already on
it; on an empty target it starts a new one. In the field **Dataset
passphrase** you enter the passphrase of an encrypted dataset. If there is
none yet, the new one is encrypted with it; if you leave the field empty, it
is not. Storage you sign in to in the browser, such as Dropbox or Google Drive,
needs an account first: skip the step, add the account in the settings under
**Accounts**, and then choose it there under **Sync**.

If Aperio cannot start syncing through the chosen account after a restart —
a locked keychain, a credential that is no longer there, a server
fingerprint not confirmed on this device, or a missing plugin — the sync
target says so on that account and offers **Try … again** for it. Pressing
that names the actual reason and, where the repair is a confirmation, offers
it right there. **Disconnect** stays available as well.

Protocols that identify a server by its key — SFTP, for one — ask you to
confirm its fingerprint the first time, and refuse anything that does not
match afterwards. Where the server shows another key than the confirmed one,
Aperio does not sync and says so. **Try … again** then leads to the question
with the old and the new fingerprint. Accept the new one only if you know
why it changed, such as a reinstall of the server. The confirmed fingerprint
is shown on that account, with **Forget pin** next to it: after that, the
next connection asks as it did the first time. The pin belongs to this
device alone and is never sent anywhere.

Which account a device uses is a **device-local** decision: the accounts
themselves travel between your devices, the choice of target does not. So a
laptop can reach the same dataset over the internet while a desktop reaches
it over a share on the local network.

## Reconciliation and conflicts

- Reconciliation happens automatically in the background and on startup, at
  the refresh interval (see below).
- You can also trigger a reconciliation **manually**.
- If two devices edit the same entry, Aperio detects the **conflict** and
  resolves it in a comprehensible way, or asks which version should win.
- Where an event differs in its time zone, the conflict dialog shows two
  fields, **Start time zone** and **End time zone**, with the city on each
  side, such as "Berlin" or "New York". Choose the same side for both, or
  decide the whole event at once with **Keep all my versions** or **Take all
  other versions**. Two spellings of the same zone (such as UTC and no
  zone) are no conflict.
- **Settings** travel too, and they arrive while the app is running: change a
  task setting on your phone and the open desktop window picks it up with the
  next reconciliation, no restart. If the settings page happens to be open, the
  change is announced.

## How often Aperio refreshes

One setting decides how often Aperio, while it is open, does all of this:
**Settings → General → Refresh interval** (1, 5, 15, 30, 60 or 240 minutes;
5 by default). At that interval Aperio

- fetches calendars, task lists and contacts from your accounts again (large
  read-only directories such as a company address list only if you ask for
  them under **Settings → Contacts**),
- reconciles with your other devices, if synchronization is set up,
- and lets reminders follow what it found: an appointment a colleague added
  rings on time, without you opening the calendar.

It works with or without synchronization, and you can set it either way. The
value travels: set it on one device, and your others use it too. The sections
**Sync** and **Contacts** each say where it lives and have a button
that takes you there.

On the phone this happens while Aperio is open. With background sync on, the
phone also wakes Aperio now and then while it is closed; it asks for the
refresh interval, at least 15 minutes, and the system decides when.

A short interval keeps everything current and asks your providers more
often. If you use Aperio on many devices, 10 to 15 minutes is a good choice.

## A new device, and catching up

Every so often a device folds the change log into a **snapshot**, so a new
device does not have to replay months of changes. A new device takes that
snapshot and then every change made since — including those another device
wrote in a session that had already begun before the snapshot. A change a
device made offline and uploads late arrives at the others too.

After the update that brought this, every device **catches up once**: it goes
through every change still kept, its own included. Changes it had missed
arrive, and entries deleted elsewhere mostly disappear. A change only counts where it
is newer than what the device already has, and no conflict is reported. Only
where the device cannot tell when an entry last changed — a setting, a list, a
calendar or a colour untouched since an older version, or a task or
appointment deleted meanwhile — can an older change win once: something may
look set back, or a deleted entry come back. Set it again, or delete it again.
That one round can take a little longer. Nothing that exists only on this
device is removed.

Aperio keeps the change logs for at least two weeks, and deletes none while a
device still has to catch up over them. If you compact by hand, it names the
devices it is waiting for. Once a device on this version has synced,
devices on an older version are asked to update before they sync again.

The same rule holds every day: a change that arrives late — written offline,
say — does not win over a newer one. Deleting an entry wins over an edit made
elsewhere at the same time, so both devices end up the same.

## Your devices

Every device that connects to your dataset registers itself there. **Settings →
Synchronization → Devices** shows you the list and lets you keep it in order.

**Device name.** Enter what this device should be called on your other devices —
"Work PC", "Phone". Without a name it shows up as a long string that tells
nobody which device is meant. Aperio suggests the name your computer or phone
already goes by; it is only stored once you press **Save device name**. The name
belongs to this device alone and reaches the others on the next round.

**Last seen.** Each row says when that device last completed a round. Devices
that have never reported in from a version that records it read as "unknown" —
never as an invented date.

**Removing devices.** After a few reinstalls or test devices, the list holds
entries with no device behind them any more. Those you can remove. What happens,
and what does not:

- **No data is deleted.** Only the entry that counts this device as a
  participant goes.
- Old entries genuinely cost something: when Aperio cleans up, it keeps old log
  files until **every** registered device has read them. An entry with nothing
  behind it keeps them forever.
- You cannot really get this wrong. If the device is still running, it simply
  registers again on its next round.
- The device you are sitting at cannot be removed — it would register itself
  again immediately. To take this device out of syncing, **Disconnect** is the
  right route.

## End-to-end encryption & credentials

In the synchronization settings you can turn on **end-to-end encryption** with a
passphrase. The storage then only ever sees encrypted data – the passphrase
never leaves your device, and without it the data cannot be recovered (so keep
it somewhere safe). Blanks at its beginning and end do not count.

When encryption is on, your **account credentials** (passwords, tokens) are
synced encrypted as well, so your accounts work on every device **without**
re-entering them. This also covers accounts you created **before** turning
encryption on — their credentials are backfilled automatically when you enable
it. **Without** encryption, credentials stay on each device only.
If you turn encryption back off, they are removed from the sync store and kept
locally only.

> **Note:** External accounts (Google, iCloud, Outlook, Vikunja, Todoist) do
> **not** need this setup – they synchronize through their own service. The
> synchronization described here only concerns your **local** calendars and
> lists.

> **Screen-reader note:** The status of the last reconciliation (time,
> success or error) is shown in the synchronization settings and is announced
> through a live region when it changes. Conflict dialogs are marked up as
> dialogs and are fully operable by keyboard.

## Summary

You can synchronize your local data across devices through your own storage
and know how conflicts are handled. To finish, let's look at keyboard
shortcuts.
