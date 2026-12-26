import { describe, expect, it } from 'vitest';
import { removeMeetingQuestion } from '@aperio/shared';

// Removing the meeting of ours asks first, naming the provider where the
// account says which; taking one over or creating one asks nothing (Toni,
// 2026-11-30: "Meeting entfernen").
describe('removeMeetingQuestion', () => {
  it('names the provider where it is known', () => {
    expect(removeMeetingQuestion({ owned: true, service: ' Webex ' })).toEqual({
      key: 'conferencing.removeMeetingQuestionNamed',
      values: { service: 'Webex' },
    });
  });

  it('asks without a name where none is known', () => {
    expect(removeMeetingQuestion({ owned: true, service: '  ' })).toEqual({
      key: 'conferencing.removeMeetingQuestion',
      values: {},
    });
    expect(removeMeetingQuestion({ owned: true })?.key).toBe('conferencing.removeMeetingQuestion');
  });

  it('names the whole series where the meeting is that of one', () => {
    expect(removeMeetingQuestion({ owned: true, service: 'Webex', ofSeries: true })).toEqual({
      key: 'conferencing.removeSeriesMeetingQuestionNamed',
      values: { service: 'Webex' },
    });
    expect(removeMeetingQuestion({ owned: true, ofSeries: true })?.key).toBe(
      'conferencing.removeSeriesMeetingQuestion',
    );
  });

  it('asks nothing for a meeting that is not ours', () => {
    expect(removeMeetingQuestion({ owned: false, service: 'Webex' })).toBeNull();
  });
});
