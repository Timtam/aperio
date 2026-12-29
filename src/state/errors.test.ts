import { describe, expect, it } from 'vitest';

import {
  errorMessage,
  eventWriteFailureReason,
  failureOfWrites,
  meetingFailureSentence,
  readErrorMessage,
  readFailureReason,
  readFailureSentence,
  writeErrorMessage,
  writeFailureSentence,
  type WriteError,
} from '@aperio/shared';

import i18n from '../i18n';
import { Facts, coreError, phoneError } from '../testing/coreErrors';

/**
 * What a person hears when a read or a write failed, whatever carried the
 * error: the desktop's `{code, message}` object, the `Error` with a code a call
 * of the phone's rejects with, or the `Error` of another native module, behind
 * Expo's words (decision 273).
 */

const t = (key: string, values?: Record<string, unknown>): string =>
  i18n.getFixedT('de')(key, values as never) as unknown as string;

/** The carriers of one message: a host's, and a native module's own on Android
 *  and on iOS, where Expo drops the code. */
function carriers(code: string, message: string): unknown[] {
  const android = Object.assign(
    new Error(`Call to function 'CalFfi.liveActivityClear' has been rejected.\n→ Caused by: ${message}`),
    { code },
  );
  const ios = new Error(`Calling the 'liveActivityEnd' function has failed\n→ Caused by: ${message}`);
  return [{ code, message }, android, ios];
}

/** The carriers of one core error: its object in each host's message. */
function coreCarriers(facts: WriteError): unknown[] {
  return [coreError(facts), phoneError(facts)];
}

describe('errorMessage', () => {
  it('says a desktop rejection as code and message, never "[object Object]"', () => {
    expect(errorMessage({ code: 'network', message: 'timed out' })).toBe('network: timed out');
    expect(writeErrorMessage({ code: 'network', message: 'timed out' }, t)).toBe('network: timed out');
  });

  it('says a change somebody else got in first with in words', () => {
    for (const err of coreCarriers(Facts.plain('conflict', 'HTTP 412'))) {
      expect(writeErrorMessage(err, t)).toBe(t('common.changedOnServer'));
    }
  });

  it("says an Error as its message, without Expo's English in front", () => {
    expect(errorMessage(new Error('x'))).toBe('x');
    for (const err of carriers('network', 'timed out').slice(1)) {
      expect(errorMessage(err)).toBe('timed out');
    }
  });

  it('says anything else as itself', () => {
    expect(errorMessage('plain')).toBe('plain');
    expect(errorMessage(42)).toBe('42');
  });

  it('never says nothing: an error without text reads as its code', () => {
    // A core error without a detail, whose object names its kind.
    for (const err of coreCarriers(Facts.plain('protocol'))) {
      expect(errorMessage(err)).toBe('protocol');
      expect(writeErrorMessage(err, t)).toBe('protocol');
    }
    // A host's own error without words: its code where it came with one.
    const [desktop, android, ios] = carriers('protocol', '');
    expect(errorMessage(desktop)).toBe('protocol');
    expect(writeErrorMessage(desktop, t)).toBe('protocol');
    expect(errorMessage(android)).toBe('protocol');
    expect(writeErrorMessage(android, t)).toBe('protocol');
    // iOS may lose a host's own code: the error's name, still not nothing.
    expect(errorMessage(ios)).toBe('Error');
    expect(writeErrorMessage(ios, t)).toBe('Error');
    expect(errorMessage(new Error(''))).toBe('Error');
  });
});

describe('a read that failed', () => {
  it('says a busy provider without claiming a change was undone', () => {
    for (const err of coreCarriers(Facts.busy())) {
      const said = readErrorMessage(err, t);
      expect(said).toBe('Der Anbieter ist gerade ausgelastet. Versuche es später noch einmal.');
      expect(said).not.toMatch(/geändert/);
      expect(readFailureReason(err, t)).toBe('der Anbieter ist gerade ausgelastet');
    }
  });

  it('says a device without access as a read', () => {
    const said = readErrorMessage(coreError(Facts.refused('access-not-granted', 'reminders')), t);
    expect(said).toMatch(/keinen Zugriff/);
    expect(said).not.toMatch(/geändert/);
  });

  it('says any other failure as what the host said', () => {
    expect(readErrorMessage({ code: 'network', message: 'timed out' }, t)).toBe('network: timed out');
    expect(readFailureReason(new Error('kaputt'), t)).toBe('kaputt');
  });

  it('frames a busy reason and adds that trying later may work, without a duration', () => {
    const busy = coreError(Facts.busy({ detail: 'rate-limit' }));
    expect(readFailureSentence('dialogs.event.availability.failed', busy, t)).toBe(
      'Die Verfügbarkeit ließ sich nicht prüfen: der Anbieter ist gerade ausgelastet. ' +
        'Versuche es später noch einmal.',
    );
    expect(
      readFailureSentence('dialogs.event.availability.failed', new Error('kaputt'), t),
    ).toBe('Die Verfügbarkeit ließ sich nicht prüfen: kaputt.');
  });
});

describe('writeFailureSentence', () => {
  it('says a busy provider in the caller\'s frame, and to try again later', () => {
    for (const err of coreCarriers(Facts.busy())) {
      expect(writeFailureSentence('toast.undoFailed', err, t)).toBe(
        'Das ließ sich nicht rückgängig machen: der Anbieter ist gerade ausgelastet. Versuche es später noch einmal.',
      );
    }
  });

  it('says what stands in full when part of it landed', () => {
    for (const err of coreCarriers(Facts.partlySaved('undo', Facts.busy()))) {
      expect(writeFailureSentence('toast.undoFailed', err, t)).toBe(
        'Die Änderung ist nur zum Teil gespeichert, weil der Anbieter gerade ausgelastet ist. Prüfe sie und versuche den Rest später noch einmal.',
      );
    }
  });

  it('names a refused undo and that another may have landed (TODO B14)', () => {
    const failure = failureOfWrites(
      'undo',
      [{ code: 'forbidden', message: 'no access' }, { code: 'network', message: 'connection reset' }],
      false,
    );
    expect(writeFailureSentence('toast.undoFailed', failure, t)).toBe(
      'Das ließ sich nicht rückgängig machen: der Anbieter erlaubt es nicht (no access); ob ein ' +
        'anderer Teil angekommen ist, ist unklar, denn die Verbindung zum Anbieter ist gescheitert ' +
        '(connection reset)',
    );
  });
});

describe('meetingFailureSentence', () => {
  it('says a busy provider in the meeting frame, and to try again later', () => {
    for (const err of coreCarriers(Facts.busy())) {
      expect(meetingFailureSentence(err, t)).toBe(
        'Das Meeting konnte nicht bearbeitet werden: der Anbieter ist gerade ausgelastet. Versuche es später noch einmal.',
      );
    }
  });

  it('says what stands in full when part of it landed', () => {
    for (const err of coreCarriers(Facts.partlySaved('event', Facts.busy()))) {
      expect(meetingFailureSentence(err, t)).toBe(
        'Die Änderung ist nur zum Teil gespeichert, weil der Anbieter gerade ausgelastet ist. Prüfe sie und versuche den Rest später noch einmal.',
      );
    }
  });

  it('says a meeting whose create answer was lost, why, and where to look', () => {
    const lost = { class: 'network', detail: 'connection reset' } as WriteError;
    for (const err of coreCarriers(Facts.meetingMayStand(lost))) {
      expect(meetingFailureSentence(err, t)).toBe(
        'Bitte sieh beim Anbieter nach, bevor du noch ein Meeting erzeugst: Ob dieses ' +
          'angelegt wurde, ist unklar, denn die Verbindung zum Anbieter ist gescheitert ' +
          '(connection reset).',
      );
      expect(eventWriteFailureReason(err, t)).toBe(
        'ob das Meeting beim Anbieter angelegt wurde, ist unklar',
      );
    }
    const { cause: _, ...bare } = Facts.meetingMayStand(lost);
    expect(meetingFailureSentence(coreError(bare as WriteError), t)).toBe(
      'Ob das Meeting beim Anbieter angelegt wurde, ist unklar. Bitte sieh dort nach, bevor ' +
        'du noch eines erzeugst.',
    );
  });

  it("keeps the provider's explanation of what it cannot do", () => {
    // Webex without a personal room: the instruction is the useful part, and
    // the meeting is no calendar (review round 1 of the read-only package).
    const err = {
      code: 'unsupported',
      message: 'This Webex account has no Personal Meeting Room link.',
    };
    expect(meetingFailureSentence(err, t)).toBe(
      'Das Meeting konnte nicht bearbeitet werden: der Anbieter unterstützt es nicht ' +
        '(This Webex account has no Personal Meeting Room link.)',
    );
  });

  it('says anything else in words, with what the host said', () => {
    expect(meetingFailureSentence({ code: 'network', message: 'offline' }, t)).toBe(
      'Das Meeting konnte nicht bearbeitet werden: die Verbindung zum Anbieter ist gescheitert (offline)',
    );
  });
});

describe('the new sentences', () => {
  const de = (key: string) => i18n.getFixedT('de')(key);
  const en = (key: string) => i18n.getFixedT('en')(key);
  it('exist in both languages and differ', () => {
    for (const key of [
      'common.providerBusy',
      'common.tryAgainLater',
      'common.changedOnServer',
      'common.accessNotGranted',
      'dialogs.event.availability.failed',
    ]) {
      expect(i18n.exists(key, { lng: 'de' }), key).toBe(true);
      expect(i18n.exists(key, { lng: 'en' }), key).toBe(true);
      expect(de(key), key).not.toBe(en(key));
    }
  });
});
