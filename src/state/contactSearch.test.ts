import { describe, expect, it } from 'vitest';
import { OpenQuestion, sameContact } from '@aperio/shared';

describe('a question that is asked again while it is open', () => {
  it('takes an answer that comes late, but none that is older than what is shown', () => {
    const question = new OpenQuestion();
    question.about('an');
    const [first, second, third] = [question.ask(), question.ask(), question.ask()];
    expect(first()).toBe(true);
    expect(third()).toBe(true);
    expect(second()).toBe(false);
  });

  it('takes no answer to another question, nor one from before', () => {
    const question = new OpenQuestion();
    question.about('an');
    const old = question.ask();
    question.about('ann');
    expect(old()).toBe(false);
    question.about('an');
    expect(old()).toBe(false);
    const last = question.ask();
    question.about(null);
    expect(last()).toBe(false);
  });
});

describe('the same contact', () => {
  it('is known by its book and by what the core calls its native id', () => {
    const row = (id: string, list_id = 'book') => ({ id, list_id });
    expect(sameContact(row('a|1'), row('a|2'))).toBe(true);
    expect(sameContact(row('a'), row('b'))).toBe(false);
    expect(sameContact(row('a'), row('a', 'other'))).toBe(false);
  });

  it('stays the same when its provider names it', () => {
    const waits = { id: 'aperio-new-1', was: 'aperio-new-1', list_id: 'book' };
    const there = { id: 'c7|1', was: 'aperio-new-1', list_id: 'book' };
    expect(sameContact(waits, there)).toBe(true);
    expect(sameContact(there, { id: 'c7|2', list_id: 'book' })).toBe(true);
    expect(sameContact(waits, { id: 'c7|2', list_id: 'book' })).toBe(false);
  });
});
