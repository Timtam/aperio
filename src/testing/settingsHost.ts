// What the host keeps of calendars, sounds and signatures, of the sections of lists, and
// what this device shows, for every test of who shows it and changes it. Which keys it stands under, and what is
// not stored at all, is tested where it is kept (`host_core::calendar_settings`,
// `aperio_host::calls::visibility`).

import type {
  CalendarSettings,
  HostCalls,
  ListedSections,
  Section,
  Signature,
  SoundConfig,
  SoundOf,
  Visibility,
} from '@aperio/shared';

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
  /** By list. */
  sections: {} as Record<string, Partial<Section>[]>,
  /** Why a list was never read. */
  unread: {} as Record<string, ListedSections['unread']>,
  /** Why the next change cannot be stored. */
  refusal: null as unknown,
};

export function nothingStored(): void {
  Object.assign(stored, {
    calendars: {},
    sounds: {},
    signatures: [],
    own: null,
    usedAddresses: [],
    visibility: nothingChosen(),
    sections: {},
    unread: {},
    refusal: null,
  });
}

function storing(): void {
  const { refusal } = stored;
  stored.refusal = null;
  if (refusal !== null) throw refusal;
}

const settingsOf = (id: string): CalendarSettings => ({ ...NOTHING_SET, ...stored.calendars[id] });

const soundOf = (of: SoundOf): string => JSON.stringify(of);

type Taken<Call extends keyof HostCalls> = HostCalls[Call]['arguments'];

export const settingsHost = {
  calendar_settings: ({ calendar_id }: Taken<'calendar_settings'>) => settingsOf(calendar_id),
  set_calendar_setting: ({ calendar_id, change }: Taken<'set_calendar_setting'>) => {
    storing();
    stored.calendars[calendar_id] = { ...settingsOf(calendar_id), [change.set]: change.to };
    return settingsOf(calendar_id);
  },
  sound_of: ({ sound_of }: Taken<'sound_of'>) => stored.sounds[soundOf(sound_of)] ?? null,
  set_sound: ({ sound_of, sound }: Taken<'set_sound'>) => {
    storing();
    stored.sounds[soundOf(sound_of)] = sound;
    return sound;
  },
  list_signatures: () => stored.signatures,
  add_signature: ({ name, body }: Taken<'add_signature'>) => {
    storing();
    const id = `new-${stored.signatures.length}`;
    stored.signatures = [...stored.signatures, { id, name, body }];
    return stored.signatures;
  },
  change_signature: ({ signature }: Taken<'change_signature'>) => {
    storing();
    const others = stored.signatures.filter((one) => one.id !== signature.id);
    const at = stored.signatures.findIndex((one) => one.id === signature.id);
    others.splice(at < 0 ? others.length : at, 0, signature);
    stored.signatures = others;
    return stored.signatures;
  },
  remove_signature: ({ id }: Taken<'remove_signature'>) => {
    storing();
    stored.signatures = stored.signatures.filter((one) => one.id !== id);
    return stored.signatures;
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
