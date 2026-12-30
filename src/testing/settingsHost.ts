// What the host keeps of calendars, sounds and signatures, of the sections of lists, and
// what this device shows, for every test of who shows it and changes it. Which keys it
// stands under, and what is not stored at all, is tested where it is kept
// (`host_core::calendar_settings`, `aperio_host::calls::visibility`).

import type {
  CalendarSettings,
  HostCalls,
  LastUsed,
  ListedSections,
  Outcome,
  Question,
  Section,
  Signature,
  SoundConfig,
  SoundOf,
  Step,
  Visibility,
} from '@aperio/shared';

import { words } from './removals';

const NOTHING_SET: CalendarSettings = {
  default_reminders: [],
  signature: null,
  reply_to: null,
  invitation_way: null,
};

const nothingChosen = (): Visibility => ({ calendars: {}, tasks: {}, contacts: {} });

/** What is stored now. A test sets it, and reads what became of it. */
export const stored = {
  calendars: {} as Record<string, Partial<CalendarSettings>>,
  sounds: {} as Record<string, SoundConfig | null>,
  signatures: [] as Signature[],
  /** Your address at every account. */
  own: null as string | null,
  usedAddresses: [] as string[],
  visibility: nothingChosen(),
  lastUsed: {} as LastUsed,
  /** By list. */
  sections: {} as Record<string, Partial<Section>[]>,
  /** Why a list was never read. */
  unread: {} as Record<string, ListedSections['unread']>,
  /** Why the next change cannot be stored. */
  refusal: null as unknown,
  /** What is asked before a calendar reminds you of something else. */
  asksBeforeDefaults: null as Question | null,
};

export function nothingStored(): void {
  Object.assign(stored, {
    calendars: {},
    sounds: {},
    signatures: [],
    own: null,
    usedAddresses: [],
    visibility: nothingChosen(),
    lastUsed: {},
    sections: {},
    unread: {},
    refusal: null,
    asksBeforeDefaults: null,
  });
}

function storing(): void {
  const { refusal } = stored;
  stored.refusal = null;
  if (refusal !== null) throw refusal;
}

const settingsOf = (id: string): CalendarSettings => ({ ...NOTHING_SET, ...stored.calendars[id] });

const soundOf = (of: SoundOf): string => JSON.stringify(of);

const signed = ({ name }: Signature, done: string): Outcome => ({
  said: [{ key: `dialogs.settings.signatures.${done}`, slots: { name } }],
  stands: 'whole',
});

/** Before a signature is deleted. */
const SURE: Question = {
  id: 'sure',
  title: words('Signatur löschen'),
  text: words('Wirklich löschen?'),
  choices: [{ id: 'delete', label: words('Bestätigen'), destructive: true }],
};

type Taken<Call extends keyof HostCalls> = HostCalls[Call]['arguments'];

export const settingsHost = {
  calendar_settings: ({ calendar_id }: Taken<'calendar_settings'>) => settingsOf(calendar_id),
  set_calendar_setting: ({ calendar_id, change }: Taken<'set_calendar_setting'>) => {
    storing();
    stored.calendars[calendar_id] = { ...settingsOf(calendar_id), [change.set]: change.to };
    return settingsOf(calendar_id);
  },
  set_default_reminders: ({
    calendar_id,
    to,
    said,
  }: Taken<'set_default_reminders'>): Step<CalendarSettings> => {
    const question = stored.asksBeforeDefaults;
    if (question !== null && said.answers[question.id] === undefined) {
      return { step: 'ask', ...question };
    }
    storing();
    stored.calendars[calendar_id] = { ...settingsOf(calendar_id), default_reminders: to };
    return { step: 'done', ...settingsOf(calendar_id) };
  },
  sound_of: ({ sound_of }: Taken<'sound_of'>) => stored.sounds[soundOf(sound_of)] ?? null,
  set_sound: ({ sound_of, sound }: Taken<'set_sound'>) => {
    storing();
    return (stored.sounds[soundOf(sound_of)] = sound ?? null);
  },
  list_signatures: () => stored.signatures,
  add_signature: ({ name, body }: Taken<'add_signature'>) => {
    storing();
    const signature = { id: `new-${stored.signatures.length}`, name, body };
    stored.signatures = [...stored.signatures, signature];
    return signed(signature, 'added');
  },
  change_signature: ({ signature }: Taken<'change_signature'>) => {
    storing();
    const others = stored.signatures.filter((one) => one.id !== signature.id);
    const at = stored.signatures.findIndex((one) => one.id === signature.id);
    others.splice(at < 0 ? others.length : at, 0, signature);
    stored.signatures = others;
    return signed(signature, 'updated');
  },
  remove_signature: ({ signature, said }: Taken<'remove_signature'>): Step<Outcome> => {
    if (!said.go) {
      return said.answers.sure === undefined ? { step: 'ask', ...SURE } : { step: 'ready', in_steps: false };
    }
    storing();
    stored.signatures = stored.signatures.filter((one) => one.id !== signature.id);
    return { step: 'done', ...signed(signature, 'deleted') };
  },
  visibility: () => stored.visibility,
  list_sections: ({ list_id }: Taken<'list_sections'>) => ({
    sections: stored.sections[list_id] ?? [],
    unread: stored.unread[list_id] ?? null,
  }),
  show: ({ kind, ids, shown }: Taken<'show'>) => {
    storing();
    for (const id of ids) stored.visibility[kind][id] = shown;
    return stored.visibility;
  },
  last_used: () => stored.lastUsed,
  used: ({ kind, id }: Taken<'used'>) => {
    storing();
    return (stored.lastUsed = { ...stored.lastUsed, [kind]: id });
  },
  reply_address: ({ calendar_id }: Taken<'reply_address'>) => {
    const { reply_to } = settingsOf(calendar_id);
    return { first: reply_to ?? stored.own ?? '', own: stored.own };
  },
  known_reply_addresses: () => [
    ...new Set([...(stored.own ? [stored.own] : []), ...stored.usedAddresses]),
  ],
  used_reply_address: ({ address }: Taken<'used_reply_address'>) => {
    stored.usedAddresses = [...new Set([address, ...stored.usedAddresses])];
    return null;
  },
};
