import { describe, expect, it } from 'vitest';

/**
 * The rule of the phone's said lines (`mobile/src/a11y/saidLine.ts`, used by
 * `SaidText`). `accessibilityLiveRegion` is Android only; on iOS VoiceOver
 * hears such a line only through this rule. The phone has no test runner of
 * its own, so its module runs here.
 */

/** Through a path the type checker does not follow (see
 *  `useDuplicateEvent.phone.test.tsx`). */
const PHONE_RULE = '../../mobile/src/a11y/saidLine';

type Live = 'assertive' | 'polite';
interface Rule {
  lineSpeech(
    last: string | null,
    text: string,
    live: Live,
    quiet: boolean,
  ): { say: string | null; queued: boolean; last: string | null };
}

const load = () => import(/* @vite-ignore */ PHONE_RULE) as Promise<Rule>;

/** What the line says, step by step, for the texts it shows in turn. */
async function said(steps: { text: string; quiet?: boolean }[], live: Live = 'polite', first: string | null = null) {
  const { lineSpeech } = await load();
  let last = first;
  const out: (string | null)[] = [];
  for (const step of steps) {
    const speech = lineSpeech(last, step.text, live, step.quiet ?? false);
    last = speech.last;
    out.push(speech.say);
  }
  return out;
}

describe('a said line on iOS', () => {
  it('says a change, and not the same words again', async () => {
    expect(await said([{ text: '3 Treffer' }, { text: '3 Treffer' }, { text: '4 Treffer' }])).toEqual([
      '3 Treffer',
      null,
      '4 Treffer',
    ]);
  });

  it('keeps quiet about the words it stood on from the start', async () => {
    // `sayFirst` off: the screen opened on them.
    expect(await said([{ text: 'Keine Erinnerungen' }, { text: '2 Erinnerungen' }], 'polite', 'Keine Erinnerungen')).toEqual([
      null,
      '2 Erinnerungen',
    ]);
  });

  it('shows a passing state without saying it, and then says the result, the same as before too', async () => {
    expect(
      await said([
        { text: 'Suche läuft …', quiet: true },
        { text: '3 Treffer' },
        { text: 'Suche läuft …', quiet: true },
        { text: '3 Treffer' },
      ]),
    ).toEqual([null, '3 Treffer', null, '3 Treffer']);
  });

  it('says nothing for empty words', async () => {
    expect(await said([{ text: '' }])).toEqual([null]);
  });

  it('waits behind VoiceOver when polite, and interrupts when assertive', async () => {
    const { lineSpeech } = await load();
    expect(lineSpeech(null, 'Warnung', 'polite', false).queued).toBe(true);
    expect(lineSpeech(null, 'Warnung', 'assertive', false).queued).toBe(false);
  });
});
