// The online meeting of an event, for both editors. Whose it is, what can be done with it and
// what is said of that is the core's (`host_core::event_meetings`).

import { acting } from './acting';
import { coreRule } from './core';
import type { EditScope } from './generated/EditScope';
import type { EventFormOn } from './generated/EventFormOn';
import type { MeetingAct } from './generated/MeetingAct';
import type { MeetingAsked } from './generated/MeetingAsked';
import type { MeetingShown } from './generated/MeetingShown';
import { hostCall } from './hostCall';
import { noteSavedEvent } from './savedEventIds';
import { askedBetween, type Asker, asksIfNeeded } from './steps';
import type { CalendarEvent } from './types';

type Translate = (key: string, values?: Record<string, unknown>) => string;

export type { MeetingAct } from './generated/MeetingAct';
export type { MeetingChanged } from './generated/MeetingChanged';
export type { MeetingShown } from './generated/MeetingShown';
export type { MeetingToMake } from './generated/MeetingToMake';

/** The meeting these texts of an event name, whoever made it. */
export const conferenceShown = (location: string, description: string) =>
  coreRule('conference_shown', location, description);

/** What an editor shows of the meeting. */
export interface MeetingNow {
  /** None until it is read, and where no account makes meetings. */
  shown: MeetingShown | null;
  /** Something is being done with it. */
  isWorking: boolean;
  /** Why the last thing did not work. */
  error: string | null;
}

/** The editor a meeting is changed from. */
export interface MeetingEditor {
  t: Translate;
  language: string;
  begin(): Asker | null;
  /** Its event was saved, with the link or without it. */
  linked(saved: CalendarEvent, ofSeries: boolean): void;
  /** Say what became of it. A provider takes its time: the editor may be closed by then, or
   *  show another event (`isOpen`). */
  tell(said: string, failed: boolean, isOpen: boolean): void;
}

export interface HeldMeeting {
  read(): MeetingNow;
  onChange(listener: () => void): () => void;
  /** It is shown until what this gives back is called. */
  attend(): () => void;
  /** An editor is open `on` this, and as much of the series is meant. */
  look(on: EventFormOn, scope: EditScope, language: string): void;
  act(act: MeetingAct, by: MeetingEditor): Promise<void>;
}

const isSameEvent = (one: MeetingAsked | null, other: MeetingAsked) =>
  one?.event_id === other.event_id &&
  one.calendar_id === other.calendar_id &&
  one.slot === other.slot;

/** Holds the meeting of the event an editor shows. What comes back late is said, and never
 *  shown for an event or a part of a series that it does not belong to. */
export function holdMeeting(): HeldMeeting {
  let now: MeetingNow = { shown: null, isWorking: false, error: null };
  let asked: MeetingAsked | null = null;
  /** What `now.shown` belongs to. Until the next one is known that is not `asked`. */
  let shownFor: MeetingAsked | null = null;
  /** `asked` and the language, once there was something to ask. */
  let question = '';
  let isOpen = false;
  let isActing = false;
  /** Only what was asked for last is shown. */
  let latest = {};
  const listeners = new Set<() => void>();
  const set = (next: Partial<MeetingNow>) => {
    now = { ...now, ...next };
    listeners.forEach((listener) => listener());
  };

  const find = async (on: MeetingAsked | null, language: string) => {
    const mine = (latest = {});
    const show = (shown: MeetingShown | null) => {
      if (latest !== mine) return;
      shownFor = on;
      set({ shown });
    };
    try {
      const { shown, looks } = await hostCall('event_meeting', { on, language });
      show(shown);
      if (on && looks) show(await hostCall('look_for_meeting', { on, language }));
    } catch (err) {
      console.warn('looking for the meeting of an event failed', err);
      show(null);
    }
  };

  return {
    read: () => now,
    onChange(listener) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    attend() {
      isOpen = true;
      return () => {
        isOpen = false;
      };
    },
    look(on, scope, language) {
      const next =
        on.opens === 'stored'
          ? { event_id: on.shown.id, calendar_id: on.shown.calendar_id, slot: on.slot, scope }
          : null;
      const nextQuestion = JSON.stringify([next, language]);
      if (nextQuestion === question) return;
      question = nextQuestion;
      asked = next;
      if (now.error !== null) set({ error: null });
      void find(asked, language);
    },
    async act(act, by) {
      const on = asked;
      // What the buttons were offered for may not be what is open by now.
      if (isActing || on === null || shownFor !== on) return;
      // The button can be pressed all the same: one that is disabled would lose the focus.
      if (act.does === 'make' && now.shown?.is === 'to_make' && now.shown.waits) return;
      isActing = true;
      set({ error: null, isWorking: act.does !== 'remove' });
      const { t, language } = by;
      const asker = askedBetween(asksIfNeeded(by.begin), (isWorking) => set({ isWorking }));
      const told = await acting(t, language).asked(
        (said) => hostCall('change_meeting', { on, act, said, language }),
        asker,
      );
      isActing = false;
      set({ isWorking: false });
      if (told === null) return;

      const { said, stands, answer } = told;
      const isShown = isOpen && isSameEvent(asked, on);
      const failed = stands !== 'whole';
      if (answer?.event) {
        noteSavedEvent({ id: answer.was, calendar_id: on.calendar_id }, answer.event);
        by.linked(answer.event, answer.of_series);
      }
      if (isShown && failed) set({ error: said });
      if (isShown && asked?.scope !== on.scope) {
        void find(asked, language);
      } else if (isShown && answer?.shown) {
        // A look that is still on may have begun before this.
        latest = {};
        shownFor = asked;
        set({ shown: answer.shown });
      }
      by.tell(said, failed, isShown);
    },
  };
}
