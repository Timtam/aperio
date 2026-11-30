/** What a said line speaks on iOS for the text it shows now. */
export interface LineSpeech {
  /** The words to say now, or `null` for nothing. */
  say: string | null;
  /** Whether they wait for what VoiceOver is saying (`polite`). */
  queued: boolean;
  /** The words last said, kept for the next change. */
  last: string | null;
}

/**
 * The rule of `SaidText`: a line is said when its words change. A passing
 * state (`quiet`, "Searching …") is shown and not said, and what comes after
 * it is said even where it reads as before (the same count again). Empty
 * words are not said.
 */
export function lineSpeech(
  last: string | null,
  text: string,
  live: 'assertive' | 'polite',
  quiet: boolean,
): LineSpeech {
  if (quiet) return { say: null, queued: false, last: null };
  if (text.length === 0 || text === last) return { say: null, queued: false, last };
  return { say: text, queued: live === 'polite', last: text };
}
