// What you set, for a frontend to draw by.
//
// The host has one record of it, the same on all your devices; which keys and
// texts it is stored as only Rust knows. A frontend keeps that record here, so
// that everything on screen shows the same: a change shows at once, and what
// the host answers is what stands then.

import { coreRule } from './core';
import type { Message } from './generated/Message';
import type { SettingChange } from './generated/SettingChange';
import type { SettingChoices } from './generated/SettingChoices';
import type { Settings } from './generated/Settings';
import type { TaskListEffective } from './generated/TaskListEffective';
import { hostCall } from './hostCall';
import { onHostEvent } from './hostEvents';

export type { SettingChange, SettingChoices, Settings, TaskListEffective };

let unset: Settings | null = null;
/** What the host said last. */
let stored: Settings | null = null;
/** That, with the changes it has not answered yet. */
let shown: Settings | null = null;
/** How many those are. */
let waiting = 0;
/** Whether the host was heard, or could not answer. */
let known = false;
/** How often another device changed something. */
let brought = 0;

const listeners = new Set<() => void>();
/** One question after the other: the answers come in the order they were asked. */
let turn: Promise<unknown> = Promise.resolve();

function inTurn<T>(work: () => Promise<T>): Promise<T> {
  const run = turn.then(work);
  turn = run.catch(() => undefined);
  return run;
}

function tell(): void {
  for (const listener of [...listeners]) listener();
}

/** The settings as they are to be shown; before the host was heard, as if
 *  nothing was set. The same object until one of them is another. */
export function settingsNow(): Settings {
  unset ??= coreRule('unset_settings');
  return shown ?? unset;
}

/** The settings the host reckons with: one that was just changed is in them once
 *  it is stored. */
export function settingsStored(): Settings {
  unset ??= coreRule('unset_settings');
  return stored ?? unset;
}

/** Whether these are the settings, and not only what is shown until they are read. */
export const settingsKnown = (): boolean => known;

/** Until every question asked so far is answered. */
export const settingsSettled = (): Promise<void> => turn.then(() => undefined);

/** Counts the changes that came from another device. */
export const settingsBrought = (): number => brought;

/** Hear when any of the four above answers otherwise. Answers how to stop. */
export function onSettings(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function answered(settings: Settings): void {
  const text = JSON.stringify(settings);
  // The same object while it says the same, so that nothing is drawn again.
  const same = [settingsNow(), settingsStored()].find((one) => JSON.stringify(one) === text);
  stored = same ?? settings;
  if (waiting === 0) shown = stored;
}

/** Read them anew. Where they cannot be read, those shown stay. */
export function readSettings(): Promise<Settings> {
  return inTurn(async () => {
    const was = stored;
    try {
      answered(await hostCall('settings'));
      if (was !== null && was !== stored) brought += 1;
    } finally {
      known = true;
      tell();
    }
    return settingsNow();
  });
}

/** Set one of them. It shows at once; one that could not be stored shows as it
 *  was, and rejects. Answers what is to be said beside the change itself: what
 *  else moved. */
export function changeSetting(change: SettingChange): Promise<Message> {
  shown = coreRule('settings_with', settingsNow(), change);
  waiting += 1;
  tell();
  return inTurn(async () => {
    try {
      const { settings, besides } = await hostCall('set_setting', { change });
      waiting -= 1;
      answered(settings);
      return besides;
    } catch (err) {
      waiting -= 1;
      if (waiting === 0) shown = stored;
      throw err;
    } finally {
      tell();
    }
  });
}

/** Read the settings now, and again whenever another device changed one. Answers
 *  how to stop. */
export function followSettings(): () => void {
  const read = () => {
    void readSettings().catch((err: unknown) =>
      console.error('the settings cannot be read', err),
    );
  };
  read();
  return onHostEvent('settings', read);
}

/** What the settings offer where they offer a choice, what is set among it. */
export const settingChoices = (settings: Settings): SettingChoices =>
  coreRule('setting_choices', settings);

/** What is in effect for the tasks of one list. */
export const settingsOfList = (settings: Settings, listId: string): TaskListEffective =>
  coreRule('settings_of_list', settings, listId);
