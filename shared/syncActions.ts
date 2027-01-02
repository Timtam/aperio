// What you do with the sync on this device. The core refuses, asks and says what became of
// it (`host_core::sync_actions`); a frontend shows the questions and says the words.

import { acting, type Became, type Outcome } from './acting';
import type { NewSyncPlaces } from './generated/NewSyncPlaces';
import type { SyncDeviceRow } from './generated/SyncDeviceRow';
import type { SyncDevices } from './generated/SyncDevices';
import type { SyncLogLine } from './generated/SyncLogLine';
import type { SyncPage } from './generated/SyncPage';
import type { SyncPlace } from './generated/SyncPlace';
import type { SyncPlaceChosen } from './generated/SyncPlaceChosen';
import type { SyncPlaceGroup } from './generated/SyncPlaceGroup';
import type { SyncPlaceRow } from './generated/SyncPlaceRow';
import type { SyncWaitsFor } from './generated/SyncWaitsFor';
import { hostCall } from './hostCall';
import type { Asker } from './steps';

export type {
  NewSyncPlaces,
  SyncDeviceRow,
  SyncDevices,
  SyncLogLine,
  SyncPage,
  SyncPlace,
  SyncPlaceChosen,
  SyncPlaceGroup,
  SyncPlaceRow,
  SyncWaitsFor,
};

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** Each of them says what became of it and never rejects. One that asks first answers
 *  `null` where a question was left without an answer: nothing happened then. */
export interface SyncActions {
  /** Sync through `place` from now on. `passphrase`: of the dataset there, or of the one
   *  that begins there; blank for none. */
  choose(
    place: SyncPlace,
    passphrase: string,
    asker: Asker,
  ): Promise<Became<SyncPlaceChosen> | null>;
  /** Stop syncing on this device. */
  disconnect(asker: Asker): Promise<Became | null>;
  /** Trust the server of an account no longer. */
  forgetServer(accountId: string, asker: Asker): Promise<Became | null>;
  encrypt(passphrase: string, asker: Asker): Promise<Became | null>;
  decrypt(passphrase: string, asker: Asker): Promise<Became | null>;
  changePassphrase(old: string, next: string): Promise<Became>;
  /** Say yes to what the sync waits for (`SyncStanding.question`), with the passphrase where
   *  it asks for one. Another dataset is asked about once more, after a look at it. */
  answer(
    about: SyncWaitsFor,
    passphrase: string,
    asker: Asker,
  ): Promise<Became<SyncPlaceChosen> | null>;
  compact(): Promise<Became>;
  /** Call this device something else, or nothing. */
  nameDevice(name: string): Promise<Became>;
  /** Take a device off the list; `name` as it stands there. */
  forgetDevice(id: string, name: string, asker: Asker): Promise<Became | null>;
  clearLog(asker: Asker): Promise<Became | null>;
}

/** What you do with the sync, said in `language`. */
export function syncActions(t: Translate, language: string): SyncActions {
  const { done, asked } = acting(t, language);
  const lang = language;
  return {
    choose: (place, passphrase, asker) =>
      asked<SyncPlaceChosen>(
        (said) => hostCall('choose_sync_place', { place, passphrase, said, lang }),
        asker,
      ),
    disconnect: (asker) =>
      asked<Outcome>((said) => hostCall('disconnect_sync', { said }), asker),
    forgetServer: (account_id, asker) =>
      asked<Outcome>((said) => hostCall('forget_sync_server', { account_id, said }), asker),
    encrypt: (passphrase, asker) =>
      asked<Outcome>((said) => hostCall('enable_sync_encryption', { passphrase, said }), asker),
    decrypt: (passphrase, asker) =>
      asked<Outcome>((said) => hostCall('disable_sync_encryption', { passphrase, said }), asker),
    changePassphrase: (old, next) =>
      done<Outcome>(hostCall('change_sync_passphrase', { old, new: next })),
    answer: (about, passphrase, asker) =>
      asked<SyncPlaceChosen>(
        (said) => hostCall('answer_sync_question', { about, passphrase, said, lang }),
        asker,
      ),
    compact: () => done<Outcome>(hostCall('compact_now')),
    nameDevice: (name) => done<Outcome>(hostCall('set_sync_device_name', { name })),
    forgetDevice: (id, name, asker) =>
      asked<Outcome>(
        (said) => hostCall('forget_sync_device', { device: { id, name }, said }),
        asker,
      ),
    clearLog: (asker) => asked<Outcome>((said) => hostCall('clear_sync_log', { said }), asker),
  };
}
