//! Where things go: books on planks, and cards on the page of widgets.

use alloc::vec::Vec;

/// Between one title and the next on a plank.
pub const GAP: i32 = 12;

/// What a title takes up on a plank: a cover facing out, and spines beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Want {
    /// The cover's width; 0 for a book that shows only its spine.
    pub face: i32,
    pub spines: usize,
    pub spine: i32,
}

/// A title on a plank.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub at: usize,
    pub row: usize,
    pub x: i32,
    pub want: Want,
}

impl Want {
    pub fn width(&self) -> i32 {
        self.face + self.spines as i32 * self.spine
    }
}

/// Puts titles on `rows` planks in their order, from `from` on, until these are full. A
/// series gives up spines rather than leave a hole. Also returns which title is next.
pub fn fill(from: usize, count: usize, width: i32, rows: usize, want: impl Fn(usize) -> Want) -> (Vec<Run>, usize) {
    let mut out = Vec::new();
    let (mut at, mut row, mut x) = (from, 0, 0);
    while at < count && row < rows {
        let mut this = want(at);
        let least = if this.face > 0 { 1 } else { this.spines };
        while x > 0 && x + this.width() > width && this.spines > least {
            this.spines -= 1;
        }
        if x > 0 && x + this.width() > width {
            (row, x) = (row + 1, 0);
            continue;
        }
        out.push(Run { at, row, x, want: this });
        x += this.width() + GAP;
        at += 1;
    }
    (out, at)
}

/// How many spines so many chapters are bound in: a few, never hundreds.
pub fn volumes(files: usize) -> usize {
    match files {
        0..=20 => 1,
        21..=60 => 2,
        _ => 3,
    }
}

/// The files in the `k`th of so many spines, from and up to.
pub fn share(files: usize, spines: usize, k: usize) -> (usize, usize) {
    (files * k / spines.max(1), files * (k + 1) / spines.max(1))
}

/// A card's place: its page, and the column and row there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub card: usize,
    pub page: usize,
    pub col: i32,
    pub row: i32,
}

/// Each card in its order goes to the first place it fits. `sizes`: columns and rows.
pub fn cards(sizes: &[(usize, (i32, i32))], cols: i32, rows: i32) -> Vec<Place> {
    let mut out: Vec<Place> = Vec::new();
    let mut taken: Vec<bool> = Vec::new();
    let all = (cols * rows) as usize;
    for &(card, (w, h)) in sizes {
        let (w, h) = (w.min(cols), h.min(rows));
        let mut spot = 0;
        loop {
            let (page, cell) = (spot / all, (spot % all) as i32);
            let (col, row) = (cell % cols, cell / cols);
            let cells = |f: &mut dyn FnMut(usize)| (0..h).for_each(|dy| (0..w).for_each(|dx| f(page * all + ((row + dy) * cols + col + dx) as usize)));
            let mut free = col + w <= cols && row + h <= rows;
            if free {
                cells(&mut |i| free &= !taken.get(i).copied().unwrap_or(false));
            }
            if free {
                taken.resize(taken.len().max((page + 1) * all), false);
                cells(&mut |i| taken[i] = true);
                out.push(Place { card, page, col, row });
                break;
            }
            spot += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn books_on_planks() {
        let book = Want { face: 0, spines: 1, spine: 40 };
        let series = Want { face: 120, spines: 3, spine: 40 };
        let (runs, next) = fill(0, 9, 456, 2, |at| if at < 2 { series } else { book });
        // Two series side by side, the second with fewer spines, then books below.
        assert_eq!(runs.iter().map(|r| (r.row, r.x, r.want.spines)).take(3).collect::<Vec<_>>(), [(0, 0, 3), (0, 252, 2), (1, 0, 1)]);
        assert_eq!((runs.len(), next), (9, 9));
        // Every title comes once, whatever the widths; also one wider than the plank.
        for width in [30, 100, 456, 776] {
            let (mut from, mut seen) = (0, Vec::new());
            while from < 50 {
                let (runs, next) = fill(from, 50, width, 2, |at| if at % 3 == 0 { series } else { book });
                assert!(next > from && runs.iter().all(|r| r.x == 0 || r.x + r.want.width() <= width));
                seen.extend(runs.iter().map(|r| r.at));
                from = next;
            }
            assert_eq!(seen, (0..50).collect::<Vec<_>>());
        }
    }

    #[test]
    fn chapters_in_spines() {
        for files in [1, 2, 20, 21, 61, 284] {
            let n = volumes(files);
            assert_eq!((share(files, n, 0).0, share(files, n, n - 1).1), (0, files));
            assert!((1..n).all(|k| share(files, n, k).0 == share(files, n, k - 1).1));
        }
        assert_eq!(share(48, 2, 1), (24, 48));
    }

    #[test]
    fn cards_fill_holes() {
        // Wide, half, wide, half: the last goes beside the first half.
        let places = cards(&[(4, (2, 1)), (1, (1, 1)), (5, (2, 1)), (2, (1, 1)), (3, (1, 2))], 2, 3);
        let at: Vec<_> = places.iter().map(|p| (p.card, p.page, p.col, p.row)).collect();
        assert_eq!(at, [(4, 0, 0, 0), (1, 0, 0, 1), (5, 0, 0, 2), (2, 0, 1, 1), (3, 1, 0, 0)]);
        assert_eq!(cards(&[(0, (2, 2))], 1, 1).len(), 1);
    }
}
