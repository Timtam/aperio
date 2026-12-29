import type { CalendarEvent, Earlier, Message, Task } from '@aperio/shared';

type Place = { id: string; name: string; read_only: boolean };

/** `items` as the host offers them, in this order. `places` are the calendars or lists it
 *  knows them to be in. */
export function offered<T extends CalendarEvent | Task>(
  items: readonly T[],
  places: readonly Place[] = [],
): Earlier<T>[] {
  return items.map((item) => {
    const id = 'calendar_id' in item ? item.calendar_id : item.list_id;
    const place = places.find((place) => place.id === id);
    let hint: Message | null = null;
    if (place?.read_only) {
      hint = [{ key: 'suggestions.hintReadOnly', slots: { name: place.name } }];
    } else if (place) {
      hint = [{ words: place.name }];
    }
    return { key: `${id}\n${item.id}`, item, hint };
  });
}
