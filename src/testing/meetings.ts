// What the core shows of an event's meeting (`event_meeting`) and answers to a change of it
// (`change_meeting`), for tests of what the desktop makes of it. Which of it comes when is
// tested in `host_core::event_meetings`.

import type { MeetingChanged, MeetingShown, Step } from '@aperio/shared';

import { words } from './removals';

const word = (text: string) => words(text)[0];

/** None yet; one can be made with "Webex". */
export const toMake = (
  more: Partial<Extract<MeetingShown, { is: 'to_make' }>> = {},
): MeetingShown => ({
  is: 'to_make',
  note: null,
  waits: null,
  accounts: [{ id: 'vc', name: 'Webex' }],
  languages: [
    { code: 'de', name: word('Deutsch') },
    { code: 'en', name: word('Englisch') },
  ],
  language: 'de',
  ...more,
});

/** It has one, as `note` says. */
export const there = (
  note = 'Für diesen Termin wurde ein Meeting angelegt.',
  more: Partial<Extract<MeetingShown, { is: 'there' }>> = {},
): MeetingShown => ({
  is: 'there',
  note: word(note),
  invited: null,
  act: { does: 'remove' },
  label: word('Meeting entfernen'),
  ...more,
});

/** It is done, said with `text`. */
export const meetingDone = (
  text: string,
  more: Partial<MeetingChanged> = {},
): Step<MeetingChanged> => ({
  step: 'done',
  said: words(text),
  stands: 'whole',
  event: null,
  was: 'e1',
  of_series: false,
  shown: null,
  ...more,
});
