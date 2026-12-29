// Which events mean the same appointment (DESIGN-event-groups.md).
//
// The same commitment routinely exists several times over: once in the work
// calendar so colleagues see it, once copied into a private calendar because
// that is the one a voice assistant reads out, and again in each colleague's
// calendar Aperio also reads. To every provider those are unrelated events. A
// group is Aperio's statement that they are not.
//
// Shared, because both frontends have to index the same answer the same way —
// a group read differently on the phone than on the desktop is worse than no
// group at all.

// The two shapes are DECLARED IN RUST (`cal_core::event_group`) and generated
// from there. They were written out here as well, in step with by hand and by a
// comment saying so — the same arrangement that let the container rows drift
// apart and offer a repeat shape Vikunja could not store.
export type { EventGroup } from './generated/EventGroup';
export type { EventGroupMember } from './generated/EventGroupMember';
