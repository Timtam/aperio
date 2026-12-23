import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import { describe, expect, it } from 'vitest';

/**
 * A task is saved and deleted through `updateTask` and `deleteTask` of the api
 * client alone, on both devices: they say what the edit was made from and
 * whether it may wait (`TaskSave`). A direct call to the host leaves both out,
 * and its caller would not say that a change waits.
 */

const ROOT = join(__dirname, '..', '..');
const DOORS = new Set(['src/api/client.ts', 'mobile/src/api/client.ts']);
const CALLS =
  /invoke(?:<[^(]*>)?\(\s*['"`](?:update_task|delete_task)['"`]|\b(?:updateTaskJson|deleteTaskJson)\(/;

function sources(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return sources(path);
    return /\.tsx?$/.test(name) && !/\.test\.tsx?$/.test(name) ? [path] : [];
  });
}

describe('the one way a task is written', () => {
  it('is the api client on both devices', () => {
    const calling = ['src', 'mobile/src']
      .flatMap((dir) => sources(join(ROOT, dir)))
      .filter((path) => CALLS.test(readFileSync(path, 'utf8')))
      .map((path) => relative(ROOT, path).replaceAll('\\', '/'));
    expect(new Set(calling)).toEqual(DOORS);
  });
});
