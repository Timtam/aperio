import type { ContextMenuItemRequest } from '../api/client';
import type { ColorLabel } from '../api/types';

const COLOUR = 'color:';
/** The entry that composes a colour the palette does not have. */
export const OTHER_COLOUR = 'other-color';

/** The submenu that gives a calendar, a list or a section the colour of a label: `bound` is
 *  the one it has. */
export const colourMenu = (
  t: (key: string) => string,
  palette: readonly ColorLabel[],
  bound: string | null | undefined,
): ContextMenuItemRequest => ({
  kind: 'submenu',
  label: t('sidebar.menu.color'),
  items: [
    {
      kind: 'check',
      id: COLOUR,
      label: t('sidebar.menu.colorNone'),
      checked: !bound,
    },
    // A colour used once is no entry of the palette.
    ...palette
      .filter((label) => !label.ad_hoc)
      .map(({ id, name }) => ({
        kind: 'check' as const,
        id: `${COLOUR}${id}`,
        label: name,
        checked: bound === id,
      })),
    { id: OTHER_COLOUR, label: t('sidebar.menu.colorOther') },
  ],
});

/** The label that was taken, `null` for none; `undefined` where it was another entry. */
export const colourTaken = (taken: string | null): string | null | undefined =>
  taken?.startsWith(COLOUR) ? taken.slice(COLOUR.length) || null : undefined;
