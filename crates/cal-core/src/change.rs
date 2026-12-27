//! A change of something a provider keeps, as it waits for that provider: what was
//! there when it was made, what you want, and what is still to be sent once
//! somebody else changed the same thing meanwhile. The part of
//! [`crate::operation`] that is the same for a task, a contact and an event; what
//! only one of them knows, its [`Item`] says.

use std::fmt::Debug;

use crate::operation::OperationKind;
use crate::signatures::same_text;

/// What a change can wait for.
pub trait Item: Clone + PartialEq {
    /// What of it changes as one thing.
    type Field: Copy + Debug + PartialEq + 'static;

    /// Every field.
    const FIELDS: &'static [Self::Field];

    /// The one that names it.
    const TITLE: Self::Field;

    /// What a provider may write in a request of its own once a new one stands.
    const OF_THE_PARTS: &'static [Self::Field] = &[];

    /// What a provider fills in by itself, whatever it was told, until it is told so once
    /// more.
    const FILED: &'static [Self::Field] = &[];

    /// The word a stored change names `field` by.
    fn token(field: Self::Field) -> &'static str;

    /// The field a [`token`](Self::token) names; `None` for one this build does not
    /// know.
    fn field_of(token: &str) -> Option<Self::Field> {
        let mut fields = Self::FIELDS.iter().copied();
        fields.find(|field| Self::token(*field) == token)
    }

    /// Whether two copies say the same in `field`.
    fn same(field: Self::Field, a: &Self, b: &Self) -> bool;

    /// Whether the copy `now` says in `field` already what an edit to `target` is to
    /// make of it, and in the same way, too: an edit may change no more than the order
    /// of a list. What `target` says may be there already without `now` being what
    /// `target` has: a series that ends earlier has no need of a later end.
    fn alike(field: Self::Field, now: &Self, target: &Self) -> bool {
        Self::same(field, now, target)
    }

    /// Whether nobody changed `field` since the copy `seen`, given the one the
    /// provider has `now`.
    fn untouched(field: Self::Field, now: &Self, seen: &Self) -> bool {
        Self::same(field, now, seen)
    }

    /// `row` with what `from` says in `fields`; everything else, the id and the
    /// version tag included, stays the row's.
    fn with(row: &Self, from: &Self, fields: &[Self::Field]) -> Self;

    /// What its provider names it by.
    fn id(&self) -> &str;

    /// The version tag of this copy.
    fn version(&self) -> Option<&str>;

    /// What it is called.
    fn title(&self) -> &str;

    /// Whether `row` is called as `created`, which was to be created.
    fn is_called_as(row: &Self, created: &Self) -> bool {
        same_text(Some(row.title()), Some(created.title()))
    }

    /// What `change` does.
    fn kind(change: &Change<Self>) -> OperationKind;

    /// Whether somebody else says something in `field` of the copy the provider has
    /// `now`: neither what an edit is to make of it (`target`), nor what that was made
    /// from (`seen`).
    fn is_theirs(field: Self::Field, now: &Self, target: &Self, seen: &Self) -> bool {
        !Self::same(field, now, target) && !Self::untouched(field, now, seen)
    }

    /// What of the copy `now` speaks against deleting it, for somebody who saw
    /// `seen`.
    fn against_deletion(now: &Self, seen: &Self) -> Vec<Self::Field> {
        changed(now, seen)
    }

    /// As [`Self::against_deletion`], where the copy is the original of one that was moved:
    /// what only it says is on neither then.
    fn against_leaving(now: &Self, seen: &Self) -> Vec<Self::Field> {
        Self::against_deletion(now, seen)
    }

    /// Whether the original `seen` of one that was moved, which stands as `now`, may have
    /// been changed in something neither copy says.
    fn may_hide_a_change(_now: &Self, _seen: &Self) -> bool {
        false
    }

    /// What fits together in `a` and in `b`, but not in what was `merged` of the
    /// two.
    fn torn(_a: &Self, _b: &Self, _merged: &Self) -> Vec<Self::Field> {
        Vec::new()
    }

    /// Whether only you can tell if `change` is still meant, laid over `row` as
    /// `merged`, though nobody else said anything in its fields.
    fn is_doubtful(_change: &Change<Self>, _row: &Self, _merged: &Self) -> bool {
        false
    }

    /// `target`, saved over `first`, which waits, as one change with it from `base`
    /// ([`Change::joined`]).
    fn joined(
        _first: &Change<Self>,
        _row: &Self,
        base: Self,
        target: Self,
    ) -> Option<Change<Self>> {
        Change::edit(base, target)
    }

    /// `change`, which counts whatever somebody else said ([`Change::insisted`]), as it
    /// is meant for the copy it is made from now.
    fn fitted(change: Change<Self>) -> Change<Self> {
        change
    }

    /// `row` as what `change` is made from, where it is made anew from that.
    fn as_base(_change: &Change<Self>, row: Self) -> Self {
        row
    }

    /// What of the copy `now` is another than the one `change` was made from.
    fn changed_since(change: &Change<Self>, now: &Self) -> Vec<Self::Field> {
        changed(now, &change.base)
    }

    /// Whether it says nothing in `field`: it stands as one of which only the name was
    /// ever told.
    fn is_blank(_field: Self::Field, _item: &Self) -> bool {
        false
    }

    /// Whether `row`, which its provider has since, says nothing that `created` does not:
    /// it may be what became of that. What a provider keeps none of may be missing.
    fn may_be(row: &Self, created: &Self) -> bool {
        changed(row, created).is_empty()
    }

    /// What of the item the provider goes on with by itself once `change` arrived, so that it
    /// says nothing of what was wanted.
    fn goes_on_by_itself(_change: &Change<Self>) -> &'static [Self::Field] {
        &[]
    }

    /// [`Change::once_landed`].
    fn once_landed(change: Change<Self>, landed: &Change<Self>, row: &Self) -> Change<Self> {
        change.starts_from(row, |field| landed.fields.contains(&field))
    }
}

/// The fields in which `now` says something else than `before`, in the order of
/// [`Item::FIELDS`].
pub fn changed<T: Item>(now: &T, before: &T) -> Vec<T::Field> {
    let fields = T::FIELDS.iter().copied();
    fields
        .filter(|field| !T::same(*field, now, before))
        .collect()
}

/// The deletion of `row`, unless there is something `against` it.
fn goes_unless<T: Item>(against: Vec<T::Field>, row: &T) -> Remaining<T> {
    match against.is_empty() {
        true => Remaining::Send(Box::new(row.clone())),
        false => Remaining::Ask(against),
    }
}

/// A change as it waits: what the provider held when it was made, and what it
/// should hold.
#[derive(Debug, Clone, PartialEq)]
pub struct Change<T: Item> {
    /// The provider's copy the change was made from. Its values in the changed
    /// fields tell somebody else's change from one that has not arrived yet.
    pub base: T,
    /// The copy as you saved it, or one to create; `None` for a deletion.
    pub target: Option<T>,
    /// What you changed. Empty for a deletion, and for something to create: an edit
    /// changes something.
    pub fields: Vec<T::Field>,
}

/// What the id of an item begins with that no provider has yet.
const OWN_NAME: &str = "aperio-new-";

/// The id Aperio gives an item until its provider gives it one. `unique` tells it from
/// every other.
pub fn own_name(unique: &str) -> String {
    format!("{OWN_NAME}{unique}")
}

/// Whether Aperio gave the item this id itself ([`own_name`]).
pub fn is_own_name(id: &str) -> bool {
    unique_part(id).is_some()
}

/// What tells the item `id` from every other, where Aperio gave it that id itself
/// ([`own_name`]).
pub fn unique_part(id: &str) -> Option<&str> {
    id.strip_prefix(OWN_NAME)
}

/// Whether something that was to be created stands, though its answer got lost.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Found<'a, T> {
    /// This is it.
    Is(&'a T),
    /// Something of that name says something else. Only you can tell.
    Maybe,
    No,
}

/// What is left to do for a change, given the provider's copy as it is now.
#[derive(Debug, Clone, PartialEq)]
pub enum Remaining<T: Item> {
    /// Nothing: the provider holds what the change wants.
    Nothing,
    /// Send this row, or delete it: the provider's copy, with its id and its
    /// version tag, and the change laid over it.
    Send(Box<T>),
    /// You decide: somebody else changed these fields too, or, for a deletion,
    /// fields that speak against it.
    Ask(Vec<T::Field>),
    /// What was to be changed is gone.
    Gone,
}

/// What you want of an item, before anything is decided about it.
#[derive(Debug, Clone, PartialEq)]
pub enum Next<T: Item> {
    /// It is to be as you saved it now.
    Edit(Box<T>),
    /// This is done to it, which is no save of it: you answer an invitation. Made from
    /// the item as it is shown.
    Own(Box<Change<T>>),
    Delete,
}

impl<T: Item> Change<T> {
    /// `target` saved over `base`; `None` where that changes nothing.
    pub fn edit(base: T, target: T) -> Option<Self> {
        let fields = T::FIELDS.iter().copied();
        let fields: Vec<_> = fields
            .filter(|field| !T::alike(*field, &base, &target))
            .collect();
        (!fields.is_empty()).then_some(Self {
            base,
            target: Some(target),
            fields,
        })
    }

    /// `item` to be created, under the name Aperio gave it ([`own_name`]). Both its
    /// copies say the same: what is changed before it goes out is part of it.
    pub fn new_item(item: T) -> Self {
        Self {
            base: item.clone(),
            target: Some(item),
            fields: Vec::new(),
        }
    }

    /// Whether `row` is called as what is to be created.
    pub fn is_called_as(&self, row: &T) -> bool {
        let created = self.target.as_ref();
        created.is_some_and(|created| T::is_called_as(row, created))
    }

    /// Whether it stands among `rows`, what the provider has of that name
    /// ([`Self::is_called_as`]) and had not when it was sent. The name alone never says so:
    /// one that says less has to share something else, and be the only one. Where the
    /// provider filed it says nothing, but which of two that are the same otherwise it is.
    pub fn found<'a>(&self, rows: impl IntoIterator<Item = &'a T>) -> Found<'a, T> {
        let Some(created) = &self.target else {
            return Found::No;
        };
        let rows: Vec<&T> = rows.into_iter().collect();
        let may_be = rows.iter().copied().filter(|row| T::may_be(row, created));
        let may_be: Vec<&T> = may_be.collect();
        let says = |item: &T, field: T::Field| {
            field != T::TITLE && !T::FILED.contains(&field) && !T::is_blank(field, item)
        };
        let said = T::FIELDS
            .iter()
            .copied()
            .filter(|field| says(created, *field));
        let said: Vec<T::Field> = said.collect();
        let whole = |row: &&T| said.iter().all(|field| says(row, *field));
        let filed = |row: &&T| T::FILED.iter().all(|field| T::same(*field, row, created));
        let mut whole = may_be.iter().copied().filter(whole);
        let is_it = whole.clone().find(filed).or_else(|| whole.next());
        match (is_it, &may_be[..]) {
            (Some(row), _) => Found::Is(row),
            (None, [row]) if said.iter().any(|field| says(row, *field)) => Found::Is(row),
            _ if rows.is_empty() => Found::No,
            _ => Found::Maybe,
        }
    }

    /// What is left of a creation once `row` stands: what its provider still has to be
    /// told of it. `named`: that gave `row` as its answer. What it keeps none of is missing
    /// there for good then, but for what it writes in a request of its own.
    pub fn left_of_new(&self, row: &T, named: bool) -> Option<Self> {
        let created = self.target.as_ref()?;
        let missing = |field: &T::Field| {
            *field != T::TITLE
                && !T::same(*field, row, created)
                && !T::is_blank(*field, created)
                && (!named || T::OF_THE_PARTS.contains(field))
        };
        let missing: Vec<_> = T::FIELDS.iter().copied().filter(missing).collect();
        Self::edit(row.clone(), T::with(row, created, &missing))
    }

    /// The deletion of `base`.
    pub fn deletion(base: T) -> Self {
        Self {
            base,
            target: None,
            fields: Vec::new(),
        }
    }

    pub fn kind(&self) -> OperationKind {
        T::kind(self)
    }

    /// The copy as it is shown while the change waits: what you saved, laid over
    /// the provider's. A deletion changes nothing about it.
    pub fn over(&self, row: &T) -> T {
        match &self.target {
            Some(target) => T::with(row, target, &self.fields),
            None => row.clone(),
        }
    }

    /// Whether `next`, a later change of the same item, can be one with this one: what
    /// is no save of the item stays apart from those that are.
    pub fn takes_in(&self, next: &Next<T>) -> bool {
        match next {
            Next::Edit(_) => !self.kind().stands_alone(),
            Next::Own(own) => self.target.is_none() || own.kind() == self.kind(),
            Next::Delete => true,
        }
    }

    /// This change with `next`, a later one of the same item that it
    /// [takes in](Self::takes_in), where nothing of this one was sent: one change from
    /// what the provider held to what you want now. `None` where nothing is left of the
    /// two. `row` is the provider's copy as it is known now; what the two changes touch
    /// is still compared with the copy the first was made from. An edit comes laid over
    /// this change. Of something no provider has yet nothing is left once it is deleted.
    pub fn joined(&self, row: &T, next: Next<T>) -> Option<Self> {
        if self.kind().is_new() {
            return match next {
                Next::Edit(target) => Some(Self::new_item(*target)),
                Next::Own(own) => Some(Self::new_item(own.over(row))),
                Next::Delete => None,
            };
        }
        let base = T::with(row, &self.base, &self.fields);
        match next {
            Next::Edit(target) => T::joined(self, row, base, *target),
            Next::Own(own) => Some(own.made_from(base)).filter(Self::changes_something),
            Next::Delete => Some(Self::deletion(base)),
        }
    }

    /// Whether it wants anything else than what it was made from.
    pub fn changes_something(&self) -> bool {
        self.target.as_ref().is_none_or(|target| {
            let mut fields = self.fields.iter();
            self.kind().creates() || fields.any(|field| !T::alike(*field, &self.base, target))
        })
    }

    /// This change made from `row` instead, the provider's copy it is about to be
    /// sent over: what is changed later is compared with that one.
    #[must_use]
    pub fn made_from(self, row: T) -> Self {
        let base = T::as_base(&self, row);
        Self { base, ..self }
    }

    /// This change once `landed`, another one of the same item, arrived and left
    /// `row` at the provider: in what that one changed it starts from `row`.
    /// Everything else is still compared with what the provider held before, so
    /// that somebody else's change in between is seen. Of what was only just created all
    /// is as `row` says.
    #[must_use]
    pub fn once_landed(self, landed: &Self, row: &T) -> Self {
        if landed.kind().is_new() {
            // It is no more what Aperio named itself.
            let target = self.target.as_ref();
            let target = target.map(|target| T::with(row, target, T::FIELDS));
            return Self { target, ..self }.starts_from(row, |_| true);
        }
        T::once_landed(self, landed, row)
    }

    /// This change made from `row` in the fields that `came` with another change,
    /// and from what it was made from in all others.
    #[must_use]
    pub(crate) fn starts_from(self, row: &T, came: impl Fn(T::Field) -> bool) -> Self {
        let before = T::FIELDS.iter().copied().filter(|field| !came(*field));
        let before: Vec<_> = before.collect();
        let base = T::with(row, &self.base, &before);
        self.made_from(base)
    }

    /// Whether this change, a later one of the same item, says something about
    /// all that `earlier` wanted. After a deletion nothing is left to want.
    pub fn covers(&self, earlier: &Self) -> bool {
        self.target.is_none()
            || (earlier.target.is_some()
                && earlier
                    .fields
                    .iter()
                    .all(|field| self.fields.contains(field)))
    }

    /// Whether this change and `other`, another one of the same item, want the same.
    pub fn wants_the_same(&self, other: &Self) -> bool {
        let targets = self.target.as_ref().zip(other.target.as_ref());
        let same = |field: &T::Field| targets.is_none_or(|(one, two)| T::same(*field, one, two));
        self.kind() == other.kind() && self.fields == other.fields && self.fields.iter().all(same)
    }

    /// What is left of this change once a later one decided about `fields`;
    /// `None` where that is nothing.
    #[must_use]
    pub fn less(mut self, fields: &[T::Field]) -> Option<Self> {
        if self.target.is_none() {
            return Some(self);
        }
        self.fields.retain(|field| !fields.contains(field));
        (!self.fields.is_empty()).then_some(self)
    }

    /// What of this change `item` wants as well.
    #[must_use]
    pub fn wanted_by(mut self, item: &T) -> Self {
        let target = self.target.as_ref();
        let wanted = |field: &T::Field| target.is_some_and(|target| T::same(*field, target, item));
        let fields = self.fields.iter().copied().filter(wanted).collect();
        self.fields = fields;
        self
    }

    /// This change once the one before it was given up without arriving: what
    /// that wanted and this one was made over is compared with what the provider
    /// held before either. One turned away and tried anew stands before changes
    /// that were never made over it.
    #[must_use]
    pub fn without(self, given_up: &Self) -> Self {
        let wanted = given_up.target.as_ref();
        let over = |field: &T::Field| wanted.is_some_and(|item| T::same(*field, &self.base, item));
        let fields: Vec<_> = given_up.fields.iter().copied().filter(over).collect();
        let base = T::with(&self.base, &given_up.base, &fields);
        Self { base, ..self }
    }

    /// What is left to do, given the provider's copy as it is now (`None`: it has
    /// none). What only the provider's copy changed stays as it is there. Fields
    /// the provider cannot keep read as not arrived, so the change is sent once
    /// more and its answer ends it.
    pub fn remaining(&self, row: Option<&T>) -> Remaining<T> {
        let Some(target) = &self.target else {
            let Some(row) = row else {
                return Remaining::Nothing;
            };
            return goes_unless(T::against_deletion(row, &self.base), row);
        };
        let Some(row) = row else {
            return Remaining::Gone;
        };
        if self
            .fields
            .iter()
            .all(|field| T::alike(*field, row, target))
        {
            return Remaining::Nothing;
        }
        let theirs = |field: &T::Field| T::is_theirs(*field, row, target, &self.base);
        let theirs: Vec<_> = self.fields.iter().copied().filter(theirs).collect();
        if !theirs.is_empty() {
            return Remaining::Ask(theirs);
        }
        let merged = self.over(row);
        // Each side changed half of what only fits together.
        if T::is_doubtful(self, row, &merged) || !T::torn(target, row, &merged).is_empty() {
            return Remaining::Ask(self.fields.clone());
        }
        Remaining::Send(Box::new(merged))
    }

    /// As [`Self::remaining`], where the item was moved: it stands elsewhere, and this
    /// deletes its original.
    pub fn remaining_of_moved(&self, row: Option<&T>) -> Remaining<T> {
        match row.filter(|_| self.target.is_none()) {
            Some(row) => match T::against_leaving(row, &self.base) {
                none if none.is_empty() && T::may_hide_a_change(row, &self.base) => {
                    Remaining::Ask(none)
                }
                against => goes_unless(against, row),
            },
            None => self.remaining(row),
        }
    }

    /// This change sent after all over `row`, the provider's copy you were asked
    /// about (`None`: it has none any more, and then there is nothing to change or
    /// delete): yours counts, whatever somebody else said in the same fields. Where
    /// the two do not fit together, the other half is yours as well.
    #[must_use]
    pub fn insisted(&self, row: Option<T>) -> Option<Self> {
        if self.kind().creates() {
            return Some(self.clone());
        }
        let mut change = self.clone().made_from(row?);
        let Some(target) = &change.target else {
            return Some(change);
        };
        let merged = change.over(&change.base);
        let torn = T::torn(target, &change.base, &merged);
        if !torn.is_empty() {
            let yours = |field: &T::Field| change.fields.contains(field) || torn.contains(field);
            change.fields = T::FIELDS.iter().copied().filter(yours).collect();
        }
        Some(T::fitted(change))
    }
}
