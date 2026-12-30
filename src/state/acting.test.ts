import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import {
  acting,
  containerActions,
  installHost,
  type Asker,
  type HostDoor,
  type Outcome,
  type Step,
} from '@aperio/shared';

import i18n from '../i18n';
import { stored } from '@aperio/shared/testing/settingsHost';
import { asks, words } from '@aperio/shared/testing/removals';

/** Whatever you do with the core ends in a sentence and in whether it stands. */

const t = i18n.getFixedT('de') as unknown as (key: string, vars?: object) => string;
const { done, asked } = acting(t, 'de');
const gone: Outcome = { said: words('Gelöscht.'), stands: 'whole' };
const LOCKED = { code: 'internal', message: 'database is locked' };

/** Gives `answer` to whatever is asked. */
const answering = (answer: string | null): Asker => ({
  ask: () => Promise.resolve(answer),
  done: () => {},
});

describe('what is done with the core', () => {
  it('is said as it was answered', async () => {
    const half: Outcome = { said: words('Nur zum Teil.'), stands: 'partly' };
    expect(await done(Promise.resolve(gone))).toEqual({
      said: 'Gelöscht.',
      stands: 'whole',
      answer: gone,
    });
    expect((await done(Promise.resolve(half))).stands).toBe('partly');
  });

  it('is said also where it never arrived', async () => {
    const told = await done(Promise.reject(LOCKED));
    const said =
      'Das hat nicht geklappt: in Aperio ist ein Fehler aufgetreten (database is locked).';
    expect(told).toEqual({ said, stands: 'nothing', answer: null });
    const never = await asked(() => Promise.reject(LOCKED), answering('yes'));
    expect(never).toEqual(told);
  });

  it('is asked about first, and left where the question is', async () => {
    const calls: boolean[] = [];
    const removal = async ({ answers, go }: { answers: Record<string, string>; go: boolean }) => {
      calls.push(go);
      if (go) return { step: 'done', ...gone } as Step<Outcome>;
      const question = asks('sure', 'Wirklich?', { yes: 'Ja' });
      return (answers.sure ? { step: 'ready', in_steps: false } : question) as Step<Outcome>;
    };
    expect(await asked(removal, answering(null))).toBeNull();
    expect(calls).toEqual([false]);
    expect((await asked(removal, answering('yes')))?.said).toBe('Gelöscht.');
    expect(calls.at(-1)).toBe(true);
  });

  it('says why where it is refused', async () => {
    const refused = { step: 'refused', why: words('Nur zum Lesen.') } as Step<Outcome>;
    const told = await asked(() => Promise.resolve(refused), answering('yes'));
    expect(told).toEqual({ said: 'Nur zum Lesen.', stands: 'nothing', answer: null });
  });
});

describe('a signature that is changed', () => {
  let before: HostDoor | null = null;
  beforeEach(() => {
    stored.signatures = [{ id: 's1', name: 'Büro', body: '' }];
  });
  afterEach(() => {
    if (before) installHost(before);
    before = null;
  });

  it('is said with its name as it is now', async () => {
    const { changeSignature } = containerActions(t, 'de');
    const told = await changeSignature({ id: 's1', name: 'Labor', body: 'Raum 4' });
    expect(told).toMatchObject({ said: 'Signatur Labor gespeichert.', stands: 'whole' });
    expect(stored.signatures[0].body).toBe('Raum 4');
  });

  it('stands though the list of them cannot be read again', async () => {
    const answers: Record<string, unknown> = {
      change_signature: { said: words('Gespeichert.'), stands: 'whole' },
    };
    before = installHost((name) =>
      Promise.resolve(JSON.stringify(name in answers ? { ok: answers[name] } : { error: LOCKED })),
    );
    const { changeSignature } = containerActions(t, 'de');
    const told = await changeSignature({ id: 's1', name: 'Labor', body: '' });
    expect(told).toMatchObject({ said: 'Gespeichert.', stands: 'whole' });
  });
});
