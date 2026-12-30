import { join } from 'node:path';
import { expect, it } from 'vitest';

import { writingTasks } from '@aperio/shared/testing/taskWriteDoor';

it('writes a task through the client alone (`shared/testing/taskWriteDoor.ts`)', () => {
  expect(writingTasks(join(__dirname, '..'))).toEqual(['api/client.ts']);
});
