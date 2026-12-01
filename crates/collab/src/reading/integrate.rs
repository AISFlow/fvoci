//! Taking one change into the reading as the library integrates it
//! (`TransactionMut::integrate_item`): its neighbours found and cut, its list found,
//! and the walk past the changes it conflicts with counted.

use super::{
    Holds, NONE, Named, OriginPolicy, Piece, Refusal, Replay, StepsMode, Taken, index, small,
};

impl Replay<'_> {
    /// Takes a change, by its first piece, as the library takes one that names
    /// nothing the document does not have (`TransactionMut::integrate_item`).
    pub(super) fn take(&mut self, first: u32, steps: StepsMode) -> Result<(), Refusal> {
        let mut after = first + 1;
        while self
            .pieces
            .get(index(after))
            .is_some_and(|piece| piece.continues)
        {
            after += 1;
        }
        let last = after - 1;
        let change = self.pieces[index(first)].clone();
        self.runs[index(change.client)].clock = self.pieces[index(last)].end;
        let origin_item = self.item_at(change.origin);
        let right = self.item_at(change.right_origin);
        if self.origins == OriginPolicy::Strict {
            self.check_piece_origins(&change, origin_item, right)?;
        }
        let left = match steps {
            StepsMode::Count(_) => self.left_of(origin_item, right),
            StepsMode::Skip => origin_item,
        };
        let place = if change.holds == Holds::Collected {
            None
        } else {
            self.place_of(&change, left, right)?
        };
        let Some((parent, sub)) = place else {
            for piece in &mut self.pieces[index(first)..index(after)] {
                piece.taken = Taken::Gone;
            }
            return Ok(());
        };
        if steps == StepsMode::Skip {
            for piece in &mut self.pieces[index(first)..index(after)] {
                piece.taken = Taken::Item;
                piece.parent = parent;
                piece.sub = sub;
            }
            return Ok(());
        }
        let conflict = match (left, right) {
            (None, None) => true,
            (None, Some(right)) => self.pieces[index(right)].left != NONE,
            (Some(left), _) => self.pieces[index(left)].right != right.unwrap_or(NONE),
        };
        let left_then = if conflict {
            self.resolve(&change, left, right, (parent, sub))
        } else {
            left
        };
        let next = match left_then {
            Some(left) => std::mem::replace(&mut self.pieces[index(left)].right, first),
            None if sub != NONE => self.first_value(parent, sub),
            None => std::mem::replace(self.start_of(parent), first),
        };
        for number in first..after {
            let piece = &mut self.pieces[index(number)];
            piece.taken = Taken::Item;
            piece.parent = parent;
            piece.sub = sub;
            piece.left = if number == first {
                left_then.unwrap_or(NONE)
            } else {
                number - 1
            };
            piece.right = if number == last { next } else { number + 1 };
        }
        self.pieces[index(first)].origin_item = origin_item.unwrap_or(NONE);
        if next != NONE {
            self.pieces[index(next)].left = last;
        } else if sub != NONE {
            self.members.insert((parent, sub), last);
        }
        Ok(())
    }

    /// The item the library takes for the left neighbour of a change, of the item its
    /// left neighbour lies in and the item its right neighbour begins: the first, but
    /// where the right neighbour lies in the same change at or before the left one and
    /// the library has not cut the change anywhere from there to the left one. It
    /// cuts after the left neighbour first and holds what is before the cut, then cuts
    /// that before the right neighbour, and what it holds is what is before that cut.
    /// The cuts it makes for the two are noted.
    fn left_of(&mut self, origin_item: Option<u32>, right: Option<u32>) -> Option<u32> {
        let uncut = |piece: &Piece| piece.continues && !piece.cut;
        let left = match (origin_item, right) {
            (Some(left), Some(right))
                if right <= left && self.pieces[index(right)..=index(left)].iter().all(uncut) =>
            {
                Some(right - 1)
            }
            _ => origin_item,
        };
        if let Some(after) = origin_item.and_then(|item| self.pieces.get_mut(index(item) + 1)) {
            after.cut = true;
        }
        if let Some(right) = right {
            self.pieces[index(right)].cut = true;
        }
        left
    }

    /// The list a change goes into: the branch, and the member it is a value of.
    /// `None` where the library finds it no parent and keeps it as no item.
    fn place_of(
        &self,
        change: &Piece,
        left: Option<u32>,
        right: Option<u32>,
    ) -> Result<Option<(u32, u32)>, Refusal> {
        let sub_of = |piece: Option<u32>| piece.map_or(NONE, |piece| self.pieces[index(piece)].sub);
        Ok(match change.named {
            Named::Root(root) => Some((small(self.pieces.len()) + root, change.member)),
            Named::Item(id) => match self.item_at(id) {
                None => None,
                Some(parent) => match self.pieces[index(parent)].holds {
                    Holds::Type => Some((parent, change.member)),
                    Holds::Deleted | Holds::Collected => None,
                    // The library refuses the update.
                    Holds::Letters | Holds::Values | Holds::One => return Err(Refusal::Unknown),
                },
            },
            Named::Neighbours => match (left, right) {
                (Some(left), _) => {
                    let sub = match sub_of(Some(left)) {
                        NONE => sub_of(right),
                        sub => sub,
                    };
                    Some((self.pieces[index(left)].parent, sub))
                }
                (None, Some(right)) => {
                    Some((self.pieces[index(right)].parent, sub_of(Some(right))))
                }
                (None, None) => None,
            },
        })
    }

    /// The neighbour a change that is not where its neighbours left room for it goes
    /// after (`Item::resolve_conflict`): the walk, a step for every piece it goes past.
    fn resolve(
        &mut self,
        change: &Piece,
        left: Option<u32>,
        right: Option<u32>,
        (parent, sub): (u32, u32),
    ) -> Option<u32> {
        let mut at = match left {
            Some(left) => self.pieces[index(left)].right,
            None if sub != NONE => self.first_value(parent, sub),
            None => *self.start_of(parent),
        };
        let client = self.clients[index(change.client)];
        let right = right.unwrap_or(NONE);
        let mut left = left;
        let walk = self.mark();
        let mut conflicting = self.mark();
        let (mut held, mut most) = (0_u64, 0_u64);
        let mut held_break = false;
        while at != NONE && at != right {
            self.walked = self.walked.saturating_add(1);
            held += 1;
            most = most.max(held);
            let piece = &mut self.pieces[index(at)];
            piece.before = walk;
            piece.conflicting = conflicting;
            let piece = &self.pieces[index(at)];
            let next = piece.right;
            // A piece that is no first one names the piece before it.
            let (origin, origin_item) = if piece.continues {
                (
                    (u64::from(piece.client) << 32) | u64::from(piece.begin - 1),
                    at - 1,
                )
            } else {
                (piece.origin, piece.origin_item)
            };
            let moves = if origin == change.origin {
                if self.clients[index(piece.client)] < client {
                    true
                } else if piece.right_origin == change.right_origin {
                    held_break = true;
                    break;
                } else {
                    false
                }
            } else {
                let Some(named) = self.pieces.get(index(origin_item)) else {
                    if right != NONE {
                        self.needs_settle = true;
                    }
                    break;
                };
                if named.before != walk {
                    if right != NONE {
                        self.needs_settle = true;
                    }
                    break;
                }
                named.conflicting != conflicting
            };
            if moves {
                left = Some(at);
                self.emptied = self.emptied.saturating_add(most);
                conflicting = self.mark();
                held = 0;
            }
            at = next;
        }
        if right != NONE && at == NONE && !held_break {
            self.needs_settle = true;
        }
        left
    }
}
