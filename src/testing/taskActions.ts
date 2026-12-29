// What the core answers to something done with a task, for tests of the surfaces that ask
// for it. What it asks, when it goes ahead and what it says are tested where they are
// decided: in `host_core::task_actions`.

import type {
  Answers,
  FamilyMove,
  Question,
  Section,
  Stands,
  StatusChange,
  Step,
  SubtaskToCreate,
  TaskChange,
  TaskDone,
  TaskEdit,
  TaskToCopy,
  TaskToCreate,
  TaskToDelete,
} from '@aperio/shared';
import { words } from './removals';

/** What a call to the host carried. */
interface Asked {
  change: StatusChange & TaskChange;
  subtask: SubtaskToCreate;
  deletion: TaskToDelete;
  family: FamilyMove;
  copy: TaskToCopy;
  edit: TaskEdit;
  new: TaskToCreate;
  said: { answers: Answers; go: boolean };
}
export const askedFor = (payload: unknown) => payload as Asked;

/** It is done, said with `text`. */
export const done = (text: string, more: Partial<TaskDone> = {}): TaskDone => ({
  said: words(text),
  stands: 'whole',
  task: null,
  to_create: [],
  person_found: false,
  ...more,
});

/** The same as an answer that could have been a question. */
export const isDone = (text: string, more: Partial<TaskDone> = {}): Step<TaskDone> => ({
  step: 'done',
  ...done(text, more),
});

/** What a call carried that was answered with a question, or that nothing is left to ask. */
const wroteNothing = new WeakSet<object>();

/** Asks `question` until it has its answer, and then does it: `end`. */
export function asksFirst<T>(question: Question, end: Step<T>): (payload: unknown) => Step<T> {
  return (payload) => {
    const { answers, go } = askedFor(payload).said;
    if (go) return end;
    wroteNothing.add(payload as object);
    return answers[question.id] === undefined
      ? { step: 'ask', ...question }
      : { step: 'ready', in_steps: false };
  };
}

/** One you answer with „Bestätigen“, which is `yes`. */
export const question = (id: string, title: string, yes: string, text: string): Question => ({
  id,
  title: words(title),
  text: words(text),
  choices: [{ id: yes, label: words('Bestätigen'), destructive: true }],
});

/** Before a task is deleted. */
export const SURE = question('sure', 'Aufgabe löschen', 'yes', 'Wirklich löschen?');

/** Before a task loses its time in the list it goes to. */
export const WITHOUT_TIME = question('times', 'Ohne Uhrzeit?', 'without', 'Die Uhrzeit ginge verloren.');

/** What the host did by `command`: not the calls it answered with a question. */
export const wentOut = (calls: readonly unknown[][], command: string): Asked[] =>
  calls
    .filter(([name, payload]) => name === command && !wroteNothing.has(payload as object))
    .map(([, payload]) => askedFor(payload));


/** A section is saved, said with `text`. */
export const sectionSaved = (section: Section | null, text: string, stands: Stands = 'whole') => ({
  said: words(text),
  stands,
  section,
});
