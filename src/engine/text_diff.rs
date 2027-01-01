//! What changed between two sequences: lines, words, anything that can be hashed.
//!
//! Anchors (items that occur once on each side) cut long texts into small parts, and Myers'
//! algorithm finds the shortest edit inside them, in memory that grows only with the length.
//! Adapted from `pdfcraft-compare` (PdfCraft, MIT), see `THIRD_PARTY_NOTICES.md`.

use std::hash::{Hash, Hasher};

use rustc_hash::{FxHashMap, FxHasher};

/// One step from the old sequence to the new one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Equal,
    Delete,
    Insert,
}

/// Longer parts are first split at anchors.
const DIRECT: usize = 3000;
/// The most edits searched from each end before a very different part is cut where the search got
/// furthest. It keeps unrelated texts fast; below twice this the result is the shortest one.
const MAX_COST: usize = 1024;

/// The edit script that turns `old` into `new`. Where both differ, the deletions come first.
pub fn diff<T: Hash + Eq>(old: &[T], new: &[T]) -> Vec<Op> {
    // Interactive edits usually leave most of a long document untouched. Keep exact common
    // ends before interning anything, so a keystroke does not hash every line or word.
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let a = &old[prefix..old.len() - suffix];
    let b = &new[prefix..new.len() - suffix];
    let longest = old.len().max(new.len());
    let mut ops = Vec::with_capacity(longest);
    // Widely distributed edits already benefit from shared-item filtering and anchors.
    // Keep that proven path when the exact common ends would save little hashing.
    if prefix + suffix < longest / 2 && !a.is_empty() && !b.is_empty() {
        diff_middle(old, new, &mut ops);
        return ops;
    }
    ops.extend(std::iter::repeat_n(Op::Equal, prefix));
    if a.is_empty() || b.is_empty() {
        ops.extend(std::iter::repeat_n(Op::Delete, a.len()));
        ops.extend(std::iter::repeat_n(Op::Insert, b.len()));
    } else {
        diff_middle(a, b, &mut ops);
    }
    ops.extend(std::iter::repeat_n(Op::Equal, suffix));
    ops
}

fn diff_middle<T: Hash + Eq>(old: &[T], new: &[T], ops: &mut Vec<Op>) {
    // Number the items, so the rest compares small integers.
    let mut ids: FxHashMap<&T, u32> = FxHashMap::default();
    let a: Vec<u32> = old
        .iter()
        .map(|item| {
            let next = ids.len() as u32;
            *ids.entry(item).or_insert(next)
        })
        .collect();
    let old_ids = ids.len() as u32;
    let b: Vec<u32> = new
        .iter()
        .map(|item| {
            let next = ids.len() as u32;
            *ids.entry(item).or_insert(next)
        })
        .collect();
    // An item that the other side does not have can never be kept: leave it out of the search.
    let mut in_new = vec![false; ids.len()];
    for &id in &b {
        in_new[id as usize] = true;
    }
    let at_a: Vec<usize> = (0..a.len()).filter(|&i| in_new[a[i] as usize]).collect();
    let at_b: Vec<usize> = (0..b.len()).filter(|&j| b[j] < old_ids).collect();
    let shared_a: Vec<u32> = at_a.iter().map(|&i| a[i]).collect();
    let shared_b: Vec<u32> = at_b.iter().map(|&j| b[j]).collect();
    let mut kept = Vec::new();
    solve(&shared_a, &shared_b, (0, 0), 0, &mut kept);

    let (mut i, mut j) = (0, 0);
    for (x, y) in kept {
        let (x, y) = (at_a[x], at_b[y]);
        ops.extend(std::iter::repeat_n(Op::Delete, x - i));
        ops.extend(std::iter::repeat_n(Op::Insert, y - j));
        ops.push(Op::Equal);
        (i, j) = (x + 1, y + 1);
    }
    ops.extend(std::iter::repeat_n(Op::Delete, a.len() - i));
    ops.extend(std::iter::repeat_n(Op::Insert, b.len() - j));
}

/// Adds the positions of the items that stay, in order. `at` is where `a` and `b` start.
fn solve(a: &[u32], b: &[u32], at: (usize, usize), depth: usize, kept: &mut Vec<(usize, usize)>) {
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    kept.extend((0..prefix).map(|i| (at.0 + i, at.1 + i)));
    let (ma, mb) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let from = (at.0 + prefix, at.1 + prefix);
    if !ma.is_empty() && !mb.is_empty() {
        let anchors = if ma.len() + mb.len() > DIRECT && depth < 8 {
            anchors(ma, mb)
        } else {
            Vec::new()
        };
        if !anchors.is_empty() {
            let (mut i, mut j) = (0, 0);
            for (x, y) in anchors {
                solve(
                    &ma[i..x],
                    &mb[j..y],
                    (from.0 + i, from.1 + j),
                    depth + 1,
                    kept,
                );
                kept.push((from.0 + x, from.1 + y));
                (i, j) = (x + 1, y + 1);
            }
            solve(
                &ma[i..],
                &mb[j..],
                (from.0 + i, from.1 + j),
                depth + 1,
                kept,
            );
        } else if let Some((x, y)) = middle(ma, mb) {
            solve(&ma[..x], &mb[..y], from, depth, kept);
            solve(&ma[x..], &mb[y..], (from.0 + x, from.1 + y), depth, kept);
        }
    }
    let (end_a, end_b) = (at.0 + a.len() - suffix, at.1 + b.len() - suffix);
    kept.extend((0..suffix).map(|i| (end_a + i, end_b + i)));
}

/// Patience anchors: items that occur once in each side, in an order both sides agree on (the
/// longest increasing subsequence of their positions).
fn anchors(a: &[u32], b: &[u32]) -> Vec<(usize, usize)> {
    // Times seen in `a` and `b`, and where.
    let mut seen: FxHashMap<u32, (u32, u32, usize, usize)> = FxHashMap::default();
    for (i, id) in a.iter().enumerate() {
        let e = seen.entry(*id).or_default();
        e.0 += 1;
        e.2 = i;
    }
    for (j, id) in b.iter().enumerate() {
        if let Some(e) = seen.get_mut(id) {
            e.1 += 1;
            e.3 = j;
        }
    }
    let mut pairs: Vec<(usize, usize)> = seen
        .values()
        .filter(|e| e.0 == 1 && e.1 == 1)
        .map(|e| (e.2, e.3))
        .collect();
    pairs.sort_unstable();
    // Patience sorting on the positions in `b`, with links back.
    let mut tails: Vec<usize> = Vec::new();
    let mut prev = vec![usize::MAX; pairs.len()];
    for (k, &(_, y)) in pairs.iter().enumerate() {
        let pos = tails.partition_point(|&t| pairs[t].1 < y);
        if pos > 0 {
            prev[k] = tails[pos - 1];
        }
        if pos == tails.len() {
            tails.push(k);
        } else {
            tails[pos] = k;
        }
    }
    let mut out = Vec::new();
    let mut k = tails.last().copied().unwrap_or(usize::MAX);
    while k != usize::MAX {
        out.push(pairs[k]);
        k = prev[k];
    }
    out.reverse();
    out
}

/// Myers' "middle snake": searches from both ends at once for a point on a shortest edit path, so
/// that only two frontiers are kept. `None` when nothing is worth keeping. `a` and `b` are not
/// empty and differ at both ends.
fn middle(a: &[u32], b: &[u32]) -> Option<(usize, usize)> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = ((n + m + 1) / 2).min(MAX_COST as isize);
    let delta = n - m;
    let odd = delta & 1 != 0;
    let off = max + 1;
    let mut forward = vec![0isize; 2 * off as usize + 1];
    let mut back = forward.clone();
    // The furthest point the forward search reached, for when it gives up.
    let mut best = (0, 0);
    let inside = |x: isize, y: isize| x <= n && y >= 0 && y <= m;
    let cut = |x: isize, y: isize| {
        ((x, y) != (0, 0) && (x, y) != (n, m)).then_some((x as usize, y as usize))
    };
    for d in 0..=max {
        for k in (-d..=d).step_by(2) {
            let i = (k + off) as usize;
            let mut x = if k == -d || (k != d && forward[i - 1] < forward[i + 1]) {
                forward[i + 1]
            } else {
                forward[i - 1] + 1
            };
            let mut y = x - k;
            while x < n && y >= 0 && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            forward[i] = x;
            if inside(x, y) && x + y > best.0 + best.1 {
                best = (x, y);
            }
            let other = delta - k;
            if odd && other.abs() < d && inside(x, y) && x + back[(other + off) as usize] >= n {
                return cut(x, y);
            }
        }
        for k in (-d..=d).step_by(2) {
            let i = (k + off) as usize;
            let mut x = if k == -d || (k != d && back[i - 1] < back[i + 1]) {
                back[i + 1]
            } else {
                back[i - 1] + 1
            };
            let mut y = x - k;
            while x < n && y >= 0 && y < m && a[(n - 1 - x) as usize] == b[(m - 1 - y) as usize] {
                x += 1;
                y += 1;
            }
            back[i] = x;
            let other = delta - k;
            if !odd && other.abs() <= d && inside(x, y) && x + forward[(other + off) as usize] >= n
            {
                return cut(n - x, m - y);
            }
        }
    }
    cut(best.0, best.1)
}

/// Above this many possible pairs, the lines of a changed block are paired from the top.
const PAIRING: usize = 40_000;

/// The lines of two texts side by side: a kept or changed line with both numbers, a removed or
/// added one with one. In a changed block, the lines that share the most words go together.
pub fn pair_lines(old: &[&str], new: &[&str]) -> Vec<(Option<usize>, Option<usize>)> {
    let mut out = Vec::with_capacity(old.len().max(new.len()));
    let (mut i, mut j) = (0, 0);
    let (mut from_i, mut from_j) = (0, 0);
    for op in diff(old, new).into_iter().map(Some).chain([None]) {
        match op {
            Some(Op::Delete) => i += 1,
            Some(Op::Insert) => j += 1,
            kept_or_end => {
                pair_block(old, new, from_i..i, from_j..j, &mut out);
                if kept_or_end.is_some() {
                    out.push((Some(i), Some(j)));
                    (i, j) = (i + 1, j + 1);
                    (from_i, from_j) = (i, j);
                }
            }
        }
    }
    out
}

fn pair_block(
    old: &[&str],
    new: &[&str],
    a: std::ops::Range<usize>,
    b: std::ops::Range<usize>,
    out: &mut Vec<(Option<usize>, Option<usize>)>,
) {
    let (n, m) = (a.len(), b.len());
    if n == 0 || m == 0 || n * m > PAIRING || (n == 1 && m == 1) {
        for k in 0..n.max(m) {
            out.push((
                (k < n).then_some(a.start + k),
                (k < m).then_some(b.start + k),
            ));
        }
        return;
    }
    let words = |line: &str| {
        let mut w: Vec<u64> = line
            .split_whitespace()
            .map(|w| {
                let mut h = FxHasher::default();
                w.hash(&mut h);
                h.finish()
            })
            .collect();
        w.sort_unstable();
        w
    };
    let wa: Vec<Vec<u64>> = old[a.clone()].iter().map(|l| words(l)).collect();
    let wb: Vec<Vec<u64>> = new[b.clone()].iter().map(|l| words(l)).collect();
    // Every pair is worth much more than likeness, so as many lines as possible are paired.
    let worth = |x: &[u64], y: &[u64]| {
        let (mut p, mut q, mut same) = (0, 0, 0);
        while p < x.len() && q < y.len() {
            match x[p].cmp(&y[q]) {
                std::cmp::Ordering::Less => p += 1,
                std::cmp::Ordering::Greater => q += 1,
                std::cmp::Ordering::Equal => (p, q, same) = (p + 1, q + 1, same + 1),
            }
        }
        1_000_000 + (200 * same / (x.len() + y.len()).max(1)) as i64
    };
    // best[i][j]: the most that the lines from i and from j on can be worth.
    let w = m + 1;
    let mut best = vec![0i64; (n + 1) * w];
    let mut score = vec![0i64; n * m];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            score[i * m + j] = worth(&wa[i], &wb[j]);
            best[i * w + j] = (best[(i + 1) * w + j + 1] + score[i * m + j])
                .max(best[(i + 1) * w + j])
                .max(best[i * w + j + 1]);
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && best[i * w + j] == best[(i + 1) * w + j + 1] + score[i * m + j] {
            out.push((Some(a.start + i), Some(b.start + j)));
            (i, j) = (i + 1, j + 1);
        } else if i < n && (j == m || best[i * w + j] == best[(i + 1) * w + j]) {
            out.push((Some(a.start + i), None));
            i += 1;
        } else {
            out.push((None, Some(b.start + j)));
            j += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two sides rebuilt from the script are the two inputs; returns how many steps change.
    fn check<T: Hash + Eq + std::fmt::Debug>(a: &[T], b: &[T]) -> usize {
        let ops = diff(a, b);
        let (mut i, mut j, mut changed) = (0, 0, 0);
        for op in ops {
            match op {
                Op::Equal => {
                    assert_eq!(a[i], b[j]);
                    (i, j) = (i + 1, j + 1);
                }
                Op::Delete => (i, changed) = (i + 1, changed + 1),
                Op::Insert => (j, changed) = (j + 1, changed + 1),
            }
        }
        assert_eq!((i, j), (a.len(), b.len()));
        changed
    }

    fn random(seed: &mut u64, below: u64) -> u64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed % below
    }

    #[test]
    fn the_shortest_script_is_found() {
        let mut seed = 7;
        for _ in 0..3000 {
            let kinds = 1 + random(&mut seed, 6);
            let mut make = || -> Vec<u64> {
                (0..random(&mut seed, 24))
                    .map(|_| random(&mut seed, kinds))
                    .collect()
            };
            let (a, b) = (make(), make());
            // The longest common subsequence, the slow and certain way.
            let mut row = vec![0; b.len() + 1];
            for x in &a {
                let mut corner = 0;
                for (j, y) in b.iter().enumerate() {
                    let up = row[j + 1];
                    row[j + 1] = if x == y { corner + 1 } else { up.max(row[j]) };
                    corner = up;
                }
            }
            assert_eq!(
                check(&a, &b),
                a.len() + b.len() - 2 * row[b.len()],
                "{a:?} {b:?}"
            );
        }
    }

    #[test]
    fn common_ends_and_single_change_keep_the_exact_script() {
        let old = vec![1; 20_000];
        assert_eq!(diff(&old, &old), vec![Op::Equal; old.len()]);
        let mut new = old.clone();
        new[10_000] = 2;
        let ops = diff(&old, &new);
        assert_eq!(&ops[10_000..10_002], &[Op::Delete, Op::Insert]);
        assert_eq!(check(&old, &new), 2);
        let mut shifted = old.clone();
        shifted.insert(0, 2);
        let ops = diff(&old, &shifted);
        assert_eq!(ops[0], Op::Insert);
        assert_eq!(check(&old, &shifted), 1);
        assert_eq!(diff(&[] as &[u8], &[]), vec![]);
        assert_eq!(diff(&[1], &[]), vec![Op::Delete]);
        assert_eq!(diff(&[], &[1]), vec![Op::Insert]);
    }

    #[test]
    fn scattered_edits_in_long_texts() {
        // With words that occur once (anchors), and with a small vocabulary (none).
        for kinds in [u64::MAX, 500] {
            let mut seed = 11;
            let old: Vec<u64> = (0..20_000)
                .map(|i| random(&mut seed, kinds).min(kinds - 1) ^ (i % 3))
                .collect();
            let mut new = old.clone();
            for k in [100, 5000, 12_000, 19_000] {
                new[k] = u64::MAX - k as u64;
            }
            new.remove(8000);
            let t = std::time::Instant::now();
            let changed = check(&old, &new);
            println!("20,000 words, 5 edits: {:?}", t.elapsed());
            assert_eq!(changed, 9, "vocabulary {kinds}");
        }
    }

    #[test]
    fn unrelated_texts_finish_quickly() {
        let mut seed = 5;
        let mut make = |from: u64, kinds: u64| -> Vec<u64> {
            (0..30_000)
                .map(|_| from + random(&mut seed, kinds))
                .collect()
        };
        let pairs = [
            (make(0, u64::MAX / 4), make(u64::MAX / 2, u64::MAX / 4)),
            (make(0, 800), make(0, 800)),
            (make(0, 4), make(0, 4)),
        ];
        for (a, b) in pairs {
            let t = std::time::Instant::now();
            check(&a, &b);
            println!("30,000 words each, unrelated: {:?}", t.elapsed());
            assert!(t.elapsed().as_secs() < 20);
        }
    }

    #[test]
    fn edited_lines_find_their_partners() {
        let old = ["alpha beta gamma", "one two three"];
        let new = ["a new first line", "alpha beta delta", "one two three four"];
        assert_eq!(
            pair_lines(&old, &new),
            [(None, Some(0)), (Some(0), Some(1)), (Some(1), Some(2))]
        );
    }
}
