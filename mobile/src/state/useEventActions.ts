import type { NativeStackNavigationProp } from '@react-navigation/native-stack';
import { useCallback, useMemo } from 'react';
import { useTranslation } from 'react-i18next';

import {
  colourEvent,
  type ColorLabel,
  type EventOffer,
  type EventOffers,
} from '@aperio/shared';

import type { Calendar, CalendarEvent } from '../api/calendar';
import { scheduleBackgroundPush } from '../api/syncTriggers';
import type { ActionsMenuContent, MenuAction } from '../components/ActionsMenu';
import { openConference } from '../intl/conferencing';
import type { RootStackParamList } from '../navigation/types';
import type { AfterWrite } from './afterWrite';
import { notifyCalendarChanged } from './calendarMutations';
import { editEventWithScope } from './eventEditScope';
import { askAndDeleteEvent } from './eventRemoval';
import { useDuplicateEvent } from './useDuplicateEvent';

/** What the row of an event does: `actions` for the screen reader's custom actions, and as
 *  the menu a long press opens. */
export interface RowActions {
  actions: MenuAction[];
  run: (name: string) => void;
}

const WORDS: Record<Exclude<EventOffer, 'edit' | 'view'>, string> = {
  move: 'mobile.moveCopy',
  copy: 'chipMenu.copyTo',
  duplicate: 'mobile.duplicate',
  group: 'chipMenu.groupWith',
  manage_group: 'chipMenu.manageGroup',
  send_invitation: 'dialogs.sendInvitation.menu',
  colour: 'chipMenu.color',
  delete: 'dialogs.event.delete',
  cancel_notify: 'chipMenu.cancelNotify',
  cancel_silent: 'chipMenu.cancelSilent',
};
const DESTRUCTIVE: ReadonlySet<EventOffer> = new Set(['delete', 'cancel_notify', 'cancel_silent']);

/**
 * What the calendar's lists do with their events. What a row offers comes from the core
 * (`cal_core::row_offers`); `after` is what the list does with a write (`useAfterWrite`),
 * `openMenu` opens a menu over it.
 */
export function useEventActions({
  navigation,
  calendars,
  colorLabels,
  after,
  openMenu,
}: {
  navigation: Pick<NativeStackNavigationProp<RootStackParamList>, 'navigate'>;
  calendars: readonly Calendar[];
  colorLabels: readonly ColorLabel[];
  after: AfterWrite;
  openMenu: (menu: ActionsMenuContent) => void;
}): {
  /** Open it to edit, or to read where it takes no change. */
  open: (event: CalendarEvent) => void;
  ofRow: (event: CalendarEvent, offers: EventOffers) => RowActions;
} {
  const { t, i18n } = useTranslation();
  const duplicate = useDuplicateEvent(calendars, after);

  const open = useCallback(
    (event: CalendarEvent) =>
      // Asks first how much of a series is meant, and opens the editor for that.
      editEventWithScope(event, t, (params) => navigation.navigate('EventEditor', params), {
        // Somebody else's meeting opens to be read, with nothing to choose.
        calendar: calendars.find((calendar) => calendar.id === event.calendar_id),
      }),
    [navigation, t, calendars],
  );

  const remove = useCallback(
    async (event: CalendarEvent, tellsGuests?: boolean) => {
      const removal = await askAndDeleteEvent(event, t, i18n.language, { tellsGuests });
      if (removal === null) return;
      (removal.removed ? after.written : after.failed)(removal.said);
      // One that failed may have landed in part, as a series cut short (277).
      after.reload();
    },
    [after, t, i18n],
  );

  const chooseColour = useCallback(
    (event: CalendarEvent) => {
      // A colour of its own, without a label, is given in the editor.
      const labels = colorLabels.filter((label) => !label.ad_hoc);
      const given = async (label: string | null) => {
        const { said, stands } = await colourEvent(event, label, t, i18n.language);
        (stands === 'nothing' ? after.failed : after.written)(said);
        after.reload();
        scheduleBackgroundPush();
        notifyCalendarChanged();
      };
      openMenu({
        title: `${t('chipMenu.color')}: ${event.title}`,
        actions: [{ id: '', name: t('chipMenu.colorNone') }, ...labels].map(({ id, name }) => ({
          name: id,
          label: name,
          isChosen: (event.color_label ?? '') === id,
        })),
        onAction: (id) => void given(id || null),
      });
    },
    [after, colorLabels, openMenu, t, i18n],
  );

  const ofRow = useCallback(
    (event: CalendarEvent, { join, can }: EventOffers): RowActions => {
      const actions: MenuAction[] = [];
      if (join) {
        const provider = t(`conferencing.provider.${join.provider}`);
        actions.push({ name: 'join', label: t('conferencing.joinNamed', { provider }) });
      }
      for (const offer of can) {
        // One screen moves and copies.
        if (offer === 'copy' && can.includes('move')) continue;
        // A double tap does it, too.
        if (offer === 'edit' || offer === 'view') {
          const words = offer === 'edit' ? 'dialogs.event.editTitle' : 'chipMenu.view';
          actions.push({ name: 'activate', label: t(words) });
          continue;
        }
        const destructive = DESTRUCTIVE.has(offer);
        actions.push({ name: offer, label: t(WORDS[offer]), destructive });
      }
      const run = (name: string) => {
        switch (name as EventOffer | 'join' | 'activate') {
          case 'join':
            if (join) void openConference(join.url, t);
            return;
          case 'move':
          case 'copy':
            // The row as it is shown: the screen asks how much of a series is meant.
            return navigation.navigate('MoveCopy', { kind: 'event', event });
          case 'duplicate':
            return duplicate(event);
          case 'group':
          case 'manage_group':
            return navigation.navigate('EventGroup', { event });
          case 'send_invitation':
            return navigation.navigate('SendInvitation', { event, offer: 'menu' });
          case 'colour':
            return chooseColour(event);
          case 'delete':
            return void remove(event);
          case 'cancel_notify':
            return void remove(event, true);
          case 'cancel_silent':
            return void remove(event, false);
          default:
            return open(event);
        }
      };
      return { actions, run };
    },
    [t, navigation, duplicate, chooseColour, remove, open],
  );

  return useMemo(() => ({ open, ofRow }), [open, ofRow]);
}
