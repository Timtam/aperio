/** Signature blocks for event and task descriptions — the shell
 *  around `cal_core::signatures`.
 *
 *  The recurring work around a conference room is not creating it — a DFNconf
 *  room is permanent, and most people hold two or three. It is getting the
 *  room's join details into every appointment. That generalises: a lecturer's
 *  consultation hours, a department's dial-in, a standing "please bring your
 *  own laptop" — all the same shape, and all the same shape mail clients solved
 *  decades ago with signatures bound to accounts.
 *
 *  ## Why plain text, and only plain text
 *
 *  A sent invitation is an iCalendar object, and RFC 5545 §3.8.1.5 gives
 *  DESCRIPTION the TEXT value type: no markup, only the escapes `\\n`, `\\,`,
 *  `\\;`, `\\\\`. HTML put there is text that happens to look like tags, and it
 *  reaches every recipient whose client renders the description literally as
 *  exactly that — which is worse with a screen reader than plain prose, not
 *  better.
 *
 *  The two escape hatches are both dead ends for storage.
 *  `X-ALT-DESC;FMTTYPE=text/html` is a Microsoft extension that Outlook 2013
 *  used, Outlook 2016 dropped, and Google Calendar ignores in favour of
 *  DESCRIPTION. RFC 9073's STYLED-DESCRIPTION is the standards-track answer and
 *  is barely deployed. If a rich form is ever added it will be an ADDITION
 *  emitted beside the text — never the thing we store, because plain text is
 *  the only form guaranteed to arrive.
 *
 *  So: a URL on a line of its own (which practically every client linkifies)
 *  and blank lines for structure. That is the whole formatting vocabulary, and
 *  it survives everywhere.
 *
 *  ## Where the rule lives
 *
 *  Where a block starts, what it says, and how a body is applied is decided in
 *  the core now (`cal_core::signatures`), so two devices write the same bytes
 *  and a frontend that is not JavaScript writes them too. This file is the
 *  shell: the two functions hand the strings through.
 *  Pinned by `crates/cal-core/tests/fixtures/signatures.json`, measured from
 *  the TypeScript this replaced; `signatures.contract.test.ts` replays it
 *  through this module, and the core's own contract test reads the same file.
 */

import { coreRule } from './core';
import type { ApplySignatureInput, SignatureTextInput } from './types';

/** What the description's signature block says, or `null` when it has none. */
export function signatureIn(description: string): string | null {
  const input: SignatureTextInput = { description };
  return coreRule('signature_in', input);
}

/**
 * The description with `body` as its signature block.
 *
 * Replaces an existing block rather than appending a second one, so applying
 * twice — or switching from one signature to another — leaves exactly one. An
 * empty body removes the block entirely.
 *
 * The appointment's own text is never touched: a signature is an addition at
 * the end, not a rewrite.
 */
export function applySignature(description: string, body: string): string {
  // The editors hand over `undefined` for a description that was never set;
  // it reads as an empty text.
  const input: ApplySignatureInput = { description: description ?? '', body };
  return coreRule('apply_signature', input);
}
