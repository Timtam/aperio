import { useState } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

import { DayField } from './DayField';

function field(start: string | null, saved = vi.fn<[string | null], void>()) {
  function Form() {
    const [day, setDay] = useState(start);
    return (
      <form
        onSubmit={(e) => {
          e.preventDefault();
          saved(day);
        }}
      >
        <DayField aria-label="Tag" value={day} onChange={setDay} />
        <output>{day}</output>
      </form>
    );
  }
  render(<Form />);
  const input = screen.getByLabelText<HTMLInputElement>('Tag');
  return {
    input,
    saved,
    type: (text: string) => fireEvent.change(input, { target: { value: text } }),
    day: () => screen.getByRole('status').textContent,
  };
}

describe('DayField', () => {
  it('counts a day once its year is whole', () => {
    const tag = field('2026-12-01');
    for (const text of ['0002-12-14', '0020-12-14', '0202-12-14']) {
      tag.type(text);
      expect([tag.input.value, tag.day()]).toEqual([text, '2026-12-01']);
    }
    tag.type('2027-12-14');
    expect([tag.input.value, tag.day()]).toEqual(['2027-12-14', '2027-12-14']);
    tag.type('');
    expect(tag.day()).toBe('');
  });

  it('reads a year of two digits once you leave, or send the form', () => {
    const left = field(null);
    left.type('0026-12-14');
    expect(left.day()).toBe('');
    fireEvent.blur(left.input);
    expect([left.input.value, left.day()]).toEqual(['2026-12-14', '2026-12-14']);

    left.type('0027-02-03');
    fireEvent.keyDown(left.input, { key: 'Enter' });
    fireEvent.submit(left.input);
    expect(left.saved).toHaveBeenCalledWith('2027-02-03');
  });

  it('gives back the day before where only half a year was typed', () => {
    const tag = field('2026-12-01');
    for (const text of ['0202-12-14', '0002-12-14']) {
      tag.type(text);
      fireEvent.blur(tag.input);
      expect([tag.input.value, tag.day()]).toEqual(['2026-12-01', '2026-12-01']);
    }
  });
});
