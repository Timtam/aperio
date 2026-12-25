import { describe, expect, it } from 'vitest';
import { familyTimeLossQuestion, hasTimeOfDay, taskTimeLossQuestion } from '@aperio/shared';

import i18n from '../i18n';

const de = i18n.getFixedT('de') as unknown as (key: string, vars?: Record<string, unknown>) => string;
const en = i18n.getFixedT('en') as unknown as (key: string, vars?: Record<string, unknown>) => string;

/**
 * The question before a task with a time reaches a list that keeps whole days
 * only (Toni, 2026-11-30: "Uhrzeit der Aufgabe"): by the editor's save, or by
 * moving or copying it (review round 3). It names the task's own time and the
 * subtasks that go along, and says which way it is asked.
 */
describe('taskTimeLossQuestion', () => {
  const timed = { scheduled_date: '2026-12-14', scheduled_time: '10:00:00' };
  const dayOnly = { scheduled_date: '2026-12-14', scheduled_time: null };

  it('asks nothing where the list keeps times, or nothing has one', () => {
    expect(taskTimeLossQuestion({ storable: true, listName: 'L', task: timed }, de)).toBeNull();
    expect(
      taskTimeLossQuestion({ storable: false, listName: 'L', task: dayOnly, moved: [dayOnly] }, de),
    ).toBeNull();
  });

  it('names the task, the subtasks, or both, by count', () => {
    expect(taskTimeLossQuestion({ storable: false, listName: 'Google', task: timed }, de)).toEqual({
      title: 'Ohne Uhrzeit speichern?',
      message:
        '„Google“ speichert nur ganze Tage: Die Uhrzeit der Aufgabe ginge dort verloren. Ohne Uhrzeit speichern?',
      confirm: 'Ohne Uhrzeit speichern',
    });
    expect(
      taskTimeLossQuestion(
        { storable: false, listName: 'Google', task: dayOnly, moved: [timed, timed, dayOnly] },
        de,
      )?.message,
    ).toBe(
      '„Google“ speichert nur ganze Tage: Die Uhrzeiten von 2 Unteraufgaben gingen dort verloren. Ohne Uhrzeiten speichern?',
    );
    expect(
      taskTimeLossQuestion({ storable: false, listName: 'Google', task: timed, moved: [timed] }, de)
        ?.message,
    ).toBe(
      '„Google“ speichert nur ganze Tage: Die Uhrzeiten der Aufgabe und einer Unteraufgabe gingen dort verloren. Ohne Uhrzeiten speichern?',
    );
  });

  it('asks a move as a move and a copy as a copy', () => {
    const move = taskTimeLossQuestion(
      { storable: false, listName: 'Google', task: timed, action: 'move' },
      de,
    );
    expect(move?.title).toBe('Ohne Uhrzeit verschieben?');
    expect(move?.confirm).toBe('Ohne Uhrzeit verschieben');
    const copy = taskTimeLossQuestion(
      { storable: false, listName: 'Google', task: timed, action: 'copy' },
      en,
    );
    expect(copy?.title).toBe('Copy without a time?');
    expect(copy?.message).toBe(
      '“Google” stores whole days only: the task’s time would be lost there. Copy without a time?',
    );
  });

  it('says "times" where more than one is lost (review round 4)', () => {
    const several = taskTimeLossQuestion(
      { storable: false, listName: 'Exchange', task: timed, moved: [timed, timed], action: 'move' },
      en,
    );
    expect(several?.title).toBe('Move without times?');
    expect(several?.confirm).toBe('Move without times');
    expect(
      taskTimeLossQuestion({ storable: false, listName: 'Exchange', task: timed, action: 'move' }, en)
        ?.title,
    ).toBe('Move without a time?');
  });

  it("counts a task's planned time and its deadline time as two (review round 5)", () => {
    const both = taskTimeLossQuestion(
      {
        storable: false,
        listName: 'Google',
        task: { ...timed, deadline_date: '2026-12-14', deadline_time: '18:00:00' },
      },
      de,
    );
    expect(both?.message).toBe(
      '„Google“ speichert nur ganze Tage: Die Uhrzeiten der Aufgabe gingen dort verloren. Ohne Uhrzeiten speichern?',
    );
    expect(both?.confirm).toBe('Ohne Uhrzeiten speichern');
  });

  it('says "Uhrzeiten" of one subtask with a planned and a deadline time (review round 6)', () => {
    const q = taskTimeLossQuestion(
      {
        storable: false,
        listName: 'Google',
        task: dayOnly,
        moved: [{ ...timed, deadline_date: '2026-12-14', deadline_time: '18:00:00' }],
        action: 'move',
      },
      de,
    );
    expect(q?.message).toBe(
      '„Google“ speichert nur ganze Tage: Die Uhrzeiten einer Unteraufgabe gingen dort verloren. Ohne Uhrzeiten verschieben?',
    );
  });

  it('counts a deadline time, and a time only with its date', () => {
    expect(hasTimeOfDay({ deadline_date: '2026-12-14', deadline_time: '18:00:00' })).toBe(true);
    expect(hasTimeOfDay({ scheduled_date: null, scheduled_time: '10:00:00' })).toBe(false);
  });
});

/** A task that goes with its subtasks: they are read for the question alone. */
describe('familyTimeLossQuestion', () => {
  const timed = { scheduled_date: '2026-12-14', scheduled_time: '10:00:00' };
  const dayOnly = { scheduled_date: '2026-12-14', scheduled_time: null };

  it('asks about the times of the subtasks too', async () => {
    const asked = await familyTimeLossQuestion(
      { storable: false, listName: 'Google', task: dayOnly, action: 'move' },
      () => Promise.resolve([timed]),
      de,
    );
    expect(asked).toEqual(
      taskTimeLossQuestion(
        { storable: false, listName: 'Google', task: dayOnly, moved: [timed], action: 'move' },
        de,
      ),
    );
    expect(asked).not.toBeNull();
  });

  it('reads no subtask where the list keeps times', async () => {
    const family = () => Promise.reject(new Error('read'));
    const input = { storable: true, listName: 'Vikunja', task: timed };
    await expect(familyTimeLossQuestion(input, family, de)).resolves.toBeNull();
  });
});
