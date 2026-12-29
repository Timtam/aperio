import type { SoundOf } from '@aperio/shared';

import { useSound } from '../state/useCalendarSettings';
import { SoundPicker } from './SoundPicker';

/**
 * The sound set for something, in a {@link SoundPicker} (DESIGN.md §14.4):
 * for everything (`allowInherit={false}`), for a calendar or a task list, or
 * for one item.
 */
export interface SoundPrefFieldProps {
  /** What the sound is for. */
  of: SoundOf;
  /** Offer the "use default / inherit" option. Defaults to true; the
   *  global picker passes false. */
  allowInherit?: boolean;
  legend?: string;
  compact?: boolean;
}

export function SoundPrefField({
  of,
  allowInherit,
  legend,
  compact,
}: SoundPrefFieldProps) {
  const { value, save } = useSound(of);
  return (
    <SoundPicker
      value={value}
      onChange={save}
      allowInherit={allowInherit}
      legend={legend}
      compact={compact}
    />
  );
}
