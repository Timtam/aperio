// The desktop's editor of an event on the page, for its tests: what it says and asks the app
// for is written down.

import { StrictMode } from 'react';
import { act, render, screen } from '@testing-library/react';

import type { OpenEditor } from '@aperio/shared';

import { AnnouncerContext } from '../a11y/announcerContext';
import type { ColorLabel } from '../api/types';
import { EventDialog, type EventDialogProps } from '../components/EventDialog';
import type { CalendarStoreState } from '../state/CalendarStore';
import { CalendarStoreContext } from '../state/calendarStoreContext';
import type { DialogStateValue } from '../state/DialogState';
import { DialogStateContext } from '../state/dialogStateContext';

/** Something that is not there yet. */
export const settled = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));

/** Show `editor`, and what came of it. */
export async function showEditor(
  editor: OpenEditor,
  props: Omit<Partial<EventDialogProps>, 'editor'> = {},
  colorLabels: ColorLabel[] = [],
) {
  const told = {
    closed: 0,
    announced: [] as string[],
    /** What was handed on to the dialog that sends an invitation. */
    sends: [] as unknown[],
    /** The events whose invitation was asked for. */
    askedFor: [] as unknown[],
    /** How often the views were to read anew. */
    refreshed: 0,
  };
  const store = { colorLabels } as unknown as CalendarStoreState;
  const dialogs = {
    openSendInvitation: (offers: unknown) => void told.sends.push(offers),
    askForInvitation: (event: unknown) => void told.askedFor.push(event),
    invalidateData: () => void (told.refreshed += 1),
  } as unknown as DialogStateValue;
  const announcer = { announce: (words: string) => void told.announced.push(words) };
  render(
    <StrictMode>
      <AnnouncerContext.Provider value={announcer}>
        <CalendarStoreContext.Provider value={store}>
          <DialogStateContext.Provider value={dialogs}>
            <EventDialog editor={editor} onClose={() => void (told.closed += 1)} {...props} />
          </DialogStateContext.Provider>
        </CalendarStoreContext.Provider>
      </AnnouncerContext.Provider>
    </StrictMode>,
  );
  await settled();
  return told;
}

/** The field called `name`. */
export const field = (name: string) => screen.getByLabelText<HTMLInputElement>(name);
export const button = (name: string | RegExp) => screen.getByRole('button', { name });
