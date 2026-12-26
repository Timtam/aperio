import { useEffect, useMemo, useRef } from 'react';

/** What a calendar list does once a write out of it is through. */
export interface AfterWrite {
  /** Read the list again. */
  reload: () => unknown;
  written: (sentence: string) => void;
  failed: (message: string) => void;
}

/** The lists on screen or behind it, each as it was last drawn. */
const mounted = new Set<{ current: AfterWrite }>();

/**
 * What a write out of a calendar list calls once it has landed or failed. By
 * then the list may show another week, and a switch between day, week and
 * month has put another list in its place. So the lists there are now read
 * again, each what it shows now; the sentence goes to the list the write came
 * from, or where that is gone, to the one that came last.
 */
export function useAfterWrite(list: AfterWrite): AfterWrite {
  const own = useRef(list);
  own.current = list;
  useEffect(() => {
    mounted.add(own);
    return () => {
      mounted.delete(own);
    };
  }, []);
  return useMemo(() => {
    const here = () => (mounted.has(own) ? own : ([...mounted].at(-1) ?? own)).current;
    return {
      reload: () => {
        for (const each of [...mounted]) each.current.reload();
      },
      written: (sentence) => here().written(sentence),
      failed: (message) => here().failed(message),
    };
  }, []);
}
