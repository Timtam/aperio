// What the host answers for the page of the sync (`host_core::sync_actions`), for tests of
// what a frontend makes of it.

import type {
  Step,
  SyncDeviceRow,
  SyncDevices,
  SyncLogLine,
  SyncPage,
  SyncPlaceChosen,
  SyncPlaceRow,
} from '../index';

import { outcome } from './accounts';
import { words } from './removals';

/** An account that could hold the dataset and does not. */
export const aPlace = (more: Partial<SyncPlaceRow> = {}): SyncPlaceRow => ({
  account_id: 'acc-nc',
  name: 'Nextcloud',
  summary: words('hält den Sync-Datensatz nicht'),
  note: words('Nextcloud hält den Sync-Datensatz dieses Geräts nicht.'),
  choose: { label: words('Über Nextcloud synchronisieren'), busy_label: words('Wird geprüft') },
  fingerprint: null,
  ...more,
});

/** A device that syncs through none of `places`. */
export const aPage = (places: SyncPlaceRow[] = [], more: Partial<SyncPage> = {}): SyncPage => ({
  current: null,
  state: words('Noch kein Sync-Adapter eingerichtet.'),
  through: null,
  unread: null,
  status: words('Dieses Gerät synchronisiert über kein Konto.'),
  groups: places.length === 0 ? [] : [{ adapter_kind: 'webdav', name: 'WebDAV', places }],
  ...more,
});

export const aDevice = (name: string, more: Partial<SyncDeviceRow> = {}): SyncDeviceRow => ({
  id: name.toLowerCase(),
  name: words(name),
  is_this_device: false,
  facts: words('Zuletzt gesehen: gestern'),
  known_as: words(`Kennung: ${name.toLowerCase()}`),
  ...more,
});

export const someDevices = (...devices: SyncDeviceRow[]): SyncDevices => ({
  status: words(`${devices.length} Geräte`),
  failed: false,
  devices,
});

export const aLine = (id: number, more: Partial<SyncLogLine> = {}): SyncLogLine => ({
  id,
  at: '2026-07-05T09:00:00Z',
  success: true,
  trigger: words('Periodisch'),
  summary: words('1 gesendet'),
  took: words('42 ms'),
  ...more,
});

/** This device syncs through the place asked for. */
export const chosen = (text: string, more: Partial<SyncPlaceChosen> = {}): Step<SyncPlaceChosen> => ({
  step: 'done',
  ...outcome(text),
  asks_passphrase: false,
  joined: false,
  signed_out: [],
  ...more,
});

/** It does not, for the reason `text`. */
export const notChosen = (text: string, more: Partial<SyncPlaceChosen> = {}) =>
  chosen(text, { stands: 'nothing', ...more });
