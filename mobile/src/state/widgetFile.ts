import type { Upcoming } from '@aperio/shared';

import i18n from '../../i18n';

// The file the widgets on the home screen read: `mobile/targets/widget/Snapshot.swift`
// and `WidgetStore.kt` are its readers.

/** Counts up when the shape changes. A widget refuses a version it does not know
 *  rather than rendering guesses — an app and its extension are updated together,
 *  but only the app's process restarts promptly. */
const VERSION = 2;

/**
 * What comes next, and the words a widget has to say around it.
 *
 * The words travel along because the language is the one picked in the app, which an
 * extension cannot read. Times and dates it writes itself, so they follow the phone's
 * regional settings.
 */
export function widgetFile(upcoming: Upcoming) {
  return {
    version: VERSION,
    /** The language, for the dates and countdowns the widget writes. */
    locale: i18n.language,
    strings: {
      /** Nothing is planned. */
      empty: i18n.t('widgets.upcoming.empty'),
      /** Nothing with a time of day, where only that is shown: an all-day event may
       *  well be on. */
      noTimed: i18n.t('widgets.upcoming.noTimed'),
      /** The file does not reach this far. */
      stale: i18n.t('widgets.upcoming.stale'),
      allDay: i18n.t('widgets.upcoming.allDay'),
      today: i18n.t('widgets.upcoming.today'),
      /** With a `{time}` the widget fills: which item is running depends on when it
       *  draws. */
      runningUntil: i18n.t('widgets.upcoming.runningUntil'),
      kindEvent: i18n.t('widgets.upcoming.kindEvent'),
      kindTask: i18n.t('widgets.upcoming.kindTask'),
      // The canonical status wording, shared with the editor and the chip menu — a
      // widget inventing its own would be a third spelling.
      statusOpen: i18n.t('dialogs.task.status.open'),
      statusInProgress: i18n.t('dialogs.task.status.inProgress'),
    },
    ...upcoming,
  };
}
