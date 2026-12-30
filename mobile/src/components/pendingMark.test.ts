import { join } from 'node:path';
import { expect, it } from 'vitest';

import { namingIn } from '@aperio/shared/testing/pendingMark';

it('says of a change that it has not arrived wherever a task or event is named', () => {
  const { naming, silent } = namingIn(join(__dirname, '..'));
  expect(naming.length).toBeGreaterThanOrEqual(7);
  expect(silent).toEqual([]);
});
