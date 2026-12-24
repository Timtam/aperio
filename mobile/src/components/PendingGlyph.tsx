import type { ReactElement } from 'react';
import { StyleSheet, Text } from 'react-native';
import { pendingGlyph, type Task } from '@aperio/shared';

/**
 * The visible mark of a task whose change has not arrived, inside the `Text` of
 * its title and before it, where a long title does not cut it off; nothing for
 * any other task. A screen reader hears it in the row's name (`pendingSuffix`).
 */
export function PendingGlyph({ task }: { task: Pick<Task, 'pending'> }): ReactElement | null {
  const glyph = pendingGlyph(task);
  if (glyph == null) return null;
  return (
    <Text style={styles.glyph} importantForAccessibility="no">
      {`${glyph} `}
    </Text>
  );
}

const styles = StyleSheet.create({
  glyph: { fontWeight: '700' },
});
