import { describe, expect, it } from 'vitest';
import { colourOf, colourSent } from '@aperio/shared';

// The host never guesses whether a colour was taken away, so a save says it
// (DESIGN.md §8.5).
describe('colourSent', () => {
  const blue = { color_label: 'blue', color_hex: '#0000ff' };
  const foreign = { color_label: null, color_hex: '#123456' };

  it('keeps the colour read while the choice is the one the row had', () => {
    expect(colourSent(blue, 'blue')).toEqual(blue);
    expect(colourSent(foreign, null)).toEqual(foreign);
  });

  it('sends none beside another choice, and beside none at all', () => {
    expect(colourSent(blue, 'red')).toEqual({ color_label: 'red', color_hex: null });
    expect(colourSent(blue, null)).toEqual({ color_label: null, color_hex: null });
    expect(colourSent(foreign, 'red')).toEqual({ color_label: 'red', color_hex: null });
  });

  it('knows of no colour where nothing was read', () => {
    expect(colourSent(null, 'red')).toEqual({ color_label: 'red', color_hex: null });
    expect(colourSent(undefined, null)).toEqual({ color_label: null, color_hex: null });
    // Fields an older row leaves out.
    expect(colourSent({}, null)).toEqual({ color_label: null, color_hex: null });
  });
});

describe('colourOf', () => {
  it('takes both parts of the source, and nothing else of it', () => {
    const source = { color_label: null, color_hex: '#123456', title: 'Planung' };
    expect(colourOf(source)).toEqual({ color_label: null, color_hex: '#123456' });
  });
});
