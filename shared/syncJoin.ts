import { shortDeviceId } from './deviceRegistry';
import { joinNames } from './listWords';

type Translate = (key: string, values?: Record<string, unknown>) => string;

/** The parts of a sync target's preview the question reads (desktop
 *  `SyncPreview`, phone the same shape). */
export type JoinPreview =
  | { kind: 'empty' }
  | {
      kind: 'existing';
      snapshot_timestamp: string | null;
      devices: readonly { id: string; name: string | null; is_this_device: boolean }[];
      compatibility?: { kind: string };
    };

/**
 * The question before this device connects to a target that already holds
 * an Aperio dataset, or `null` where nothing needs asking (Toni, 2026-11-30:
 * "Sync-Datensatz beitreten", "Sync-Konto wechseln fragt"):
 *
 * - `join`: the first-launch wizard's connect joins it, and this device takes
 *   over what it holds (`accept_remote_dataset_values`);
 * - `merge`: choosing another sync account in Settings keeps the device's
 *   data, which the next round merges with the dataset there — the other
 *   devices get it too (Toni: "Zusammenführen erfragen").
 *
 * Nothing is asked for an empty target (a new dataset is started), for a
 * dataset this device is already on, or for one that needs a newer Aperio
 * (`app_too_old`: the connect refuses that before writing). A dataset whose
 * schema is ahead (`schema_ahead`) is joined all the same, so it is asked
 * like any other (review round 2). The question names when the
 * dataset was last compacted and which devices are on it: a dataset the user
 * does not recognise is the one thing that should stop them. `when` formats
 * the snapshot's instant.
 */
export function joinDatasetQuestion(
  preview: JoinPreview,
  options: {
    mode: 'join' | 'merge';
    account?: string | null;
    when: (iso: string) => string;
    t: Translate;
  },
): { title: string; message: string; confirm: string } | null {
  if (preview.kind !== 'existing') return null;
  if (preview.compatibility?.kind === 'app_too_old') return null;
  if (preview.devices.some((device) => device.is_this_device)) return null;
  const { mode, account, when, t } = options;
  const parts: string[] = [
    preview.snapshot_timestamp != null
      ? t('dialogs.settings.sync.joinAsk.snapshot', { time: when(preview.snapshot_timestamp) })
      : t('dialogs.settings.sync.joinAsk.neverCompacted'),
  ];
  if (preview.devices.length > 0) {
    parts.push(
      t('dialogs.settings.sync.joinAsk.devices', {
        count: preview.devices.length,
        names: joinNames(
          preview.devices.map((device) => device.name?.trim() || shortDeviceId(device.id)),
          t,
        ),
      }),
    );
  }
  const details = parts.join('; ');
  return mode === 'join'
    ? {
        title: t('dialogs.settings.sync.joinAsk.title'),
        message: t('dialogs.settings.sync.joinAsk.message', { details }),
        confirm: t('dialogs.settings.sync.joinAsk.yes'),
      }
    : {
        title: t('dialogs.settings.sync.joinAsk.mergeTitle'),
        message: t('dialogs.settings.sync.joinAsk.mergeMessage', {
          details,
          account: account?.trim() || '',
        }),
        confirm: t('dialogs.settings.sync.joinAsk.mergeYes'),
      };
}
