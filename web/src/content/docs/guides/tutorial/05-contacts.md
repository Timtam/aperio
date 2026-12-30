---
title: "05 – Contacts"
---

In this chapter you set up your address book, learn how a phone number says
which phone it is, and see where birthdays come from.

Aperio keeps contacts beside your calendars and task lists, out of the same
accounts you connected in
[Chapter 02](/guides/tutorial/02-connecting-accounts/): an iCloud or Nextcloud
account brings its CardDAV address books, a Google or Microsoft account brings
its contacts, an Exchange account brings yours plus the company directory — and
there is a **local address book** that needs no account at all.

Contacts are what the attendee picker offers when you invite people to an
event ([Chapter 03](/guides/tutorial/03-events/)), and what the **birthday
calendars** are built from.

## Finding your way around

Open **Contacts** from the sidebar (on the phone: the **Contacts** tab). The
list is grouped by address book, with the number of entries in each group
heading.

- `Enter` opens the selected contact for editing.
- `Insert` creates a new one.
- `Delete` removes the selected contact (with a confirmation step).
- The Menu key or `Shift+F10` opens its context menu.
- **Search** covers your own address books *and* connected directories such as
  the Global Address List — including people who are not in any book of yours.

On the phone the address books are **collapsed by default**: you get a short
list of book headings and expand only the one you want, so a company directory
with thousands of entries does not bury your personal book. Each contact row
carries **Edit** and **Delete** as accessibility actions on the row itself.

A directory is in the list only once you tick it: in the sidebar on the
desktop, under the address books on the phone. Each device remembers that for
itself. The search finds people in it either way.

> **Read-only books.** Directories — the Global Address List, Google Directory
> and Other Contacts, Microsoft's Suggested People — are read-only by nature.
> Their entries open in a view-only editor: you can read every field, but
> Save and Delete are gone.

## What a contact holds

- **Display name** (required), first name, last name, plus a **title before
  the name** ("Prof. Dr.") and a **suffix after it** ("Jr.") — the same
  prefix/suffix Apple's Contacts offers. The display name **suggests itself**
  from those parts (title, first name, last name, suffix — or the
  organization when there is no name) and keeps following them until you
  change it yourself; from then on your own wording wins.
- **Organization**, **job title** and **department**.
- **Email addresses**, **phone numbers** and **websites** — any number of each,
  every one with its own label (see below).
- **Postal addresses** — street, postal code, city, region, country, each with
  a label: home, work, other or a word of your own.
- **Birthday** and **anniversary**.
- **Notes**.
- A **photo**, which you can set from a file (on the phone from the photo
  library) and remove again. It changes only once you save the contact; *Cancel*
  leaves the old one in place.

A contact can also be a **distribution list**: tick *This is a distribution
list (group)* and the person fields give way to a member editor — one member
per line, either `Name <email@example.com>` or a bare email address. If a new
line has no address, Aperio does not save and tells you which one it is. A
distribution list has an organization and notes too, but no photo.

If somebody else changed the contact while you had it open, or you did on
another device, both changes stay: your new number and the new postal address
from there. Only where both changed the same thing, say both the email
addresses, does Aperio save nothing, and it tells you so. Microsoft 365 does
not work this way yet; there, whatever was saved last stays.

## Labels: which phone number is which

An email address, a phone number or a website is never just the value. Each one
sits in its own row with a **Label** in front of it:

**Home · Work · Mobile · Fax · Other · No label · Custom…**

Pick **Custom…** and a free-text field appears, so a number can be called
*Holiday home* or *Reception* if that is what it is.

On the desktop the label is a dropdown at the top of the row. On the phone it
is a **button** that opens the choice in a dialog; the button says what is
currently chosen, so you hear "Phone number 2, label: mobile" without opening
anything.

Add a row with **Add phone number** (or *Add email address* / *Add website*),
remove one with the **Remove** button at the end of its row.

> **Screen-reader note:** Each row is a small group of its own: the label
> button or dropdown, then the value, then Remove. The label always comes
> before the value — walking down a contact with four numbers, you hear which
> one it is before you hear the digits. The row number is part of every
> control's name ("Remove phone number 2"), so you always know where you are.

### What each provider does with a label

Every system files a phone number under some kind of label, but they do not
agree on how. Aperio stores your word and each account translates it on the
way out:

- **CardDAV / iCloud / Nextcloud** and **Google** keep whatever you typed.
  A custom label like *Holiday home* survives a round trip unchanged.
- **Exchange** has a fixed vocabulary and a fixed number of slots: four voice
  numbers, a fax number, and three email addresses per contact. A label it has
  no word for takes the next free voice slot — **the number always travels,
  only the word may be replaced**. A fifth voice number cannot be stored at
  all.
- **Outlook / Microsoft 365** has three phone collections — one mobile number,
  home numbers, business numbers. A second number labelled *mobile* joins the
  business list rather than pushing the first one out.
- The **local address book** stores everything exactly as you typed it.

The same applies to websites: CardDAV and Google keep as many as you like,
Exchange and Outlook keep exactly one (a *work*-labelled one is preferred, and
otherwise the first).

> **Anniversary on Outlook.** Microsoft 365 contacts have a birthday field but
> **no anniversary field**. An anniversary you enter on an Outlook contact has
> nowhere to be stored and will be empty again after the next sync. Every other
> account type keeps it.

> **Name title and suffix on Exchange (EWS).** Classic Exchange exposes the
> name's title and suffix only in a read-only combined field, so Aperio can
> neither read nor store them there — they will be empty again after the next
> sync. Every other account type keeps both.

### Moving a contact to another address book

Choose another one under **Address book** in the editor and save. Aperio creates
the contact there, with its photo, and only then deletes it in the old one.

If the new address book has no place for something, Aperio asks you first and
names it, such as the fourth email address on Exchange or the anniversary on
Outlook. It does not ask about labels the provider replaces with one of its own.
This is affected as well:

- Exchange address books get no postal addresses from Aperio, and distribution
  lists there neither an organization nor notes;
- Outlook has one place for each kind of address and knows no members of a
  distribution list;
- Google makes the display name itself from the first and last name. On a
  distribution list it keeps neither an organization nor notes, and only members
  who are also contacts in your Google account.

Members without an email address go to no other address book. Aperio names them
beforehand, too.

Before it moves a contact, Aperio reads it from the old address book once more,
so that what others have changed meanwhile goes along, and from Exchange also
what Aperio does not show there otherwise, such as postal addresses. A contact
from Exchange can therefore only be moved while Exchange can be reached. Details
Aperio does not know at all, such as messenger names, do not go along.

If the new address book takes the contact but not its photo or one of the
members, the original stays, and Aperio tells you. If the provider of the new
address book cannot be reached at the moment, the move waits like any other
change. The contact is in the new address book already then, and if you discard
the entry, it stays where it was. If somebody has changed the same thing as you
meanwhile, your version is in the new address book, and Aperio asks you before
it deletes the original. It also does so if something about the original changed
that Aperio cannot see, such as the photo.

## Changes that have not arrived yet

If the provider takes nothing at the moment, because it is busy, there is no
connection or it wants you to sign in again, your change to a contact stays on
this device, and Aperio sends it by itself as soon as it can. The same goes for
new contacts and for deleting. Until then the contact's row says what is
pending, such as “not sent yet” or “being deleted”, and its editor says it in a
sentence.

Under **Settings → Pending changes** you see what it is waiting for, and you can
try it now or discard it. It is the same list as for tasks, described in
[chapter 04](/guides/tutorial/04-tasks/). If somebody else changed the same
thing meanwhile, Aperio asks there which one should count.

A **new contact** that waits stands in its address book at once, with its photo.
You can change it, give it another photo or choose another address book for it.
If you delete it before it was sent, nothing goes out. If the provider did not
answer clearly, Aperio looks there, so that the contact is not created twice. In
CalDAV and Exchange accounts it recognizes the contact for certain; in others it
asks you if there is only a different one by the same name. If the provider
takes the contact but not its photo, Aperio says so. If it turns the contact
down, it stands only in the list of pending changes.

A new photo for a contact the provider already has cannot wait. Aperio then says
at once that it did not work.

## Birthdays in the calendar

Every address book that has birthdays in it also appears as a **read-only
birthday calendar** in the calendar list, which you can show or hide like any
other calendar. Its name follows your app language and the address book's
own name ("Birthdays – Family"): rename the address book and the calendar
follows. Those entries are derived from the contacts
themselves — there is nothing to edit there; change the birthday on the contact
and the calendar follows. When the contact's birthday includes a **year**, the
entry (and the reminder it fires) carries the new age in the name — "Max (42)".

You can give a birthday calendar its own **default reminders**, so you are
warned a few days ahead rather than on the morning itself.

## Sync and privacy

Under **Settings → Contacts** you control:

- a **Sync now** button, which reads your address books at once. On their
  own, contacts refresh with your calendars and task lists, at the **Refresh
  interval** under **Settings → General** (see
  [Chapter 09](/guides/tutorial/09-synchronization/)); the section has a button
  that takes you there;
- whether **read-only directories** (Global Address List, Suggested People,
  Other Contacts, Workspace Directory) are read on every refresh at that
  interval and by Sync now. They are skipped there by default because they can
  be very large; Aperio still reads them when it starts, when you refresh by
  hand and when you add or change an account, and search reaches them either
  way, on demand;
- **Clear cache**, which deletes what Aperio has stored on this device from
  your accounts' address books. Nothing changes at the provider. Your own
  address books on this device stay, and so do contacts with a change that is
  still pending. The next sync fetches the rest again, as does opening an
  address book.

Aperio syncs your contacts **directly with the connected providers** and stores
names, addresses, numbers, birthdays and organisation fields on this device so
that search and the attendee picker stay responsive. What a provider itself collects
and how long it keeps it is governed by that provider's own privacy policy; the
settings page links to Google's and Microsoft's, and for CardDAV, iCloud and
Exchange servers the policy of that server applies.

## Summary

You can keep contacts across several address books, label every phone number,
email address and website, and let birthdays appear in your calendar. In the
next chapter you'll get to know the views.
