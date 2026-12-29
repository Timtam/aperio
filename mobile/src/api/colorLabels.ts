// Colour-label api-client — the app-wide palette (§8), the mobile twin of the
// desktop color_labels commands. Labels live only in local SQLite (no external
// provider has the concept) and every mutation syncs across devices. Named
// labels are managed in the ColorLabels panel; ad-hoc labels are hidden one-off
// colours composed via the custom-colour picker (deduped by hex). The hex is
// `#rrggbb`.

import { hostCall, type ColorLabel } from '@aperio/shared';

export type { ColorLabel };

/** All colour labels (named + ad-hoc). The palette UI filters out `ad_hoc`. */
export const listColorLabels = async (): Promise<ColorLabel[]> =>
  hostCall('list_color_labels');
