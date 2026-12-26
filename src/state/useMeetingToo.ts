import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import { meetingTooChoice, type MeetingQuestion, type MeetingReach } from '@aperio/shared';

import type { CalendarEvent } from '../api/types';
import type { Choice } from '../components/ChoiceField';
import { meetingToo } from './meetingToo';

/**
 * Whether the meeting of `event` goes too as `reach` of it is deleted. `asked` once that is known:
 * a delete question opens only then, so that nothing appears in it later. `choice` is
 * its checkbox, where there is a meeting; `also` is what it says.
 */
export function useMeetingToo(
  event: CalendarEvent | null,
  reach: MeetingReach = 'series',
): { asked: boolean; also: boolean; choice?: Choice } {
  const { t } = useTranslation();
  const [state, setState] = useState<{
    key: string;
    meeting: MeetingQuestion | null;
    also: boolean;
  } | null>(null);
  const key = event && JSON.stringify([event.calendar_id, event.id]);
  const eventRef = useRef(event);
  eventRef.current = event;

  useEffect(() => {
    const event = eventRef.current;
    if (key == null || event == null) return;
    let open = true;
    void meetingToo(event, reach).then((meeting) => {
      if (open) setState({ key, meeting, also: meeting?.preselected ?? false });
    });
    return () => {
      open = false;
      setState(null);
    };
  }, [key, reach]);

  const read = key != null && state?.key === key ? state : null;
  if (!read?.meeting) return { asked: read != null, also: false };
  return {
    asked: true,
    also: read.also,
    choice: {
      ...meetingTooChoice(read.meeting, t),
      checked: read.also,
      onChange: (also) => setState({ ...read, also }),
    },
  };
}
