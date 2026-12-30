import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';

import type { ColorLabel } from '@aperio/shared';

import { SelectFieldButton } from './SelectFieldButton';

/**
 * Colour-label picker: ONE focus stop (a button carrying the current label's
 * name), opening "No colour" + every named label in a dialog. Serves both
 * audiences — sighted users see a real colour SWATCH on the button and per
 * option, screen-reader users hear the label NAME. `value` is the bound
 * `color_label` id, `''` = none; `onChange('')` clears it. A one-off colour
 * has no name and is offered only where it is the one bound. Formerly an inline radio
 * group; collapsed so the editors it sits in stay walkable (see
 * SelectFieldButton).
 */
export function ColorLabelSelect({
  value,
  labels,
  onChange,
  disabled,
}: {
  value: string;
  labels: ColorLabel[];
  onChange: (id: string) => void;
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  const offered = useMemo(
    () => labels.filter((l) => !l.ad_hoc || l.id === value),
    [labels, value],
  );
  const options = useMemo(
    () => [
      { value: '', label: t('dialogs.task.section.noColor') },
      ...offered.map((l) => ({
        value: l.id,
        label: l.ad_hoc ? t('dialogs.colorPicker.customOption', { hex: l.hex }) : l.name,
      })),
    ],
    [offered, t],
  );
  const hexById = useMemo(
    () => new Map(offered.map((l) => [l.id, l.hex])),
    [offered],
  );

  return (
    <SelectFieldButton
      label={t('dialogs.colorLabels.fields.color')}
      value={value}
      options={options}
      onChange={onChange}
      disabled={disabled}
      swatchFor={(id) => hexById.get(id) ?? null}
    />
  );
}
