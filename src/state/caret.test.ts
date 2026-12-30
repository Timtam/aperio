import { describe, expect, it } from 'vitest';

import { caretAfter } from '@aperio/shared';

const LINK = 'https://example.webex.com/meet/m-1';
const BLOCK = `Beitreten: ${LINK}\nPasswort: abc`;

describe('caretAfter', () => {
  it('stays at its letter when lines come below it', () => {
    expect(caretAfter('Agenda mit ', `Agenda mit \n\n${BLOCK}`, 11)).toBe(11);
    expect(caretAfter('', LINK, 0)).toBe(0);
  });

  it('stays at its letter when lines above it go', () => {
    const before = `Agenda\n\n${BLOCK}\n\nPS heute`;
    const caret = caretAfter(before, 'Agenda\n\nPS heute', before.length - 6);
    expect('Agenda\n\nPS heute'.slice(caret)).toBe(' heute');
  });

  it('goes to the end of the text when it stood in lines that went', () => {
    expect(caretAfter(`Agenda\n\n${BLOCK}`, 'Agenda', 20)).toBe(6);
  });
});
