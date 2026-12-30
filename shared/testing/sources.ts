// The TypeScript of an app, for the tests that read it.

import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';

export interface Source {
  /** Relative to the folder that was asked for, with `/`. */
  file: string;
  text: string;
}

/** The TypeScript sources under `folder`, without what is generated. */
export function sourcesIn(folder: string): Source[] {
  const files = (dir: string): string[] =>
    readdirSync(dir).flatMap((name) => {
      if (name === 'node_modules' || name === 'generated') return [];
      const path = join(dir, name);
      if (statSync(path).isDirectory()) return files(path);
      return /\.tsx?$/.test(name) && !name.endsWith('.d.ts') ? [path] : [];
    });
  return files(folder).map((path) => ({
    file: relative(folder, path).replaceAll('\\', '/'),
    text: readFileSync(path, 'utf8'),
  }));
}

/** The same without the tests. */
export const shippedIn = (folder: string): Source[] =>
  sourcesIn(folder).filter(({ file }) => !/\.test\.tsx?$/.test(file));
