//! Structures of molecules: atoms and bonds that keep the right angles, what they weigh, and how
//! they are drawn. Kept as an MDL molfile, which every chemistry program reads.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::f32::consts::{FRAC_PI_6, PI, TAU};
use std::fmt::Write as _;

pub type P = [f32; 2];

/// Atoms nearer than this are the same one. A bond is 1 long.
const NEAR: f32 = 0.3;

#[derive(Clone, Debug, PartialEq)]
pub struct Atom {
    pub symbol: String,
    /// Down is positive, as on a screen.
    pub at: P,
    pub charge: i8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Single,
    Double,
    Triple,
    /// Towards the reader, from the first atom.
    Up,
    /// Away from the reader.
    Down,
}

impl Kind {
    pub const fn order(self) -> i32 {
        match self {
            Self::Double => 2,
            Self::Triple => 3,
            _ => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bond {
    pub a: usize,
    pub b: usize,
    pub kind: Kind,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Molecule {
    pub atoms: Vec<Atom>,
    pub bonds: Vec<Bond>,
    /// Write every carbon atom, not only corners.
    pub carbons: bool,
    /// Draw free pairs of electrons as lines.
    pub pairs: bool,
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1]]
}

fn mul(a: P, k: f32) -> P {
    [a[0] * k, a[1] * k]
}

fn dot(a: P, b: P) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn dist(a: P, b: P) -> f32 {
    let d = sub(a, b);
    d[0].hypot(d[1])
}

fn angle(from: P, to: P) -> f32 {
    let d = sub(to, from);
    d[1].atan2(d[0])
}

fn dir(angle: f32) -> P {
    [angle.cos(), angle.sin()]
}

/// The smallest angle between two directions.
fn apart(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(TAU);
    d.min(TAU - d)
}

/// How many bonds an atom has, and its outer electrons.
fn element(symbol: &str) -> Option<(&'static [i32], i32)> {
    Some(match symbol {
        "H" => (&[1], 1),
        "B" => (&[3], 3),
        "C" => (&[4], 4),
        "N" => (&[3, 5], 5),
        "O" => (&[2], 6),
        "F" => (&[1], 7),
        "Si" => (&[4], 4),
        "P" => (&[3, 5], 5),
        "S" | "Se" => (&[2, 4, 6], 6),
        "Cl" | "Br" | "I" => (&[1, 3, 5, 7], 7),
        _ => return None,
    })
}

impl Molecule {
    pub fn is_empty(&self) -> bool {
        self.atoms.is_empty()
    }

    pub fn near(&self, at: P, within: f32) -> Option<usize> {
        let far = |i: &usize| dist(self.atoms[*i].at, at);
        (0..self.atoms.len())
            .filter(|i| far(i) <= within)
            .min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// The bond under this place, if no atom is nearer.
    pub fn bond_near(&self, at: P, within: f32) -> Option<usize> {
        let far = |b: &Bond| {
            let (p, q) = (self.atoms[b.a].at, self.atoms[b.b].at);
            let d = sub(q, p);
            let t = (dot(sub(at, p), d) / dot(d, d).max(1e-6)).clamp(0.0, 1.0);
            dist(at, add(p, mul(d, t)))
        };
        (0..self.bonds.len())
            .map(|i| (i, far(&self.bonds[i])))
            .filter(|(_, d)| *d <= within)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    pub fn bond_of(&self, a: usize, b: usize) -> Option<usize> {
        let is = |x: &Bond| (x.a, x.b) == (a, b) || (x.a, x.b) == (b, a);
        self.bonds.iter().position(is)
    }

    fn others(&self, i: usize) -> impl Iterator<Item = (usize, Kind)> + '_ {
        self.bonds.iter().filter_map(move |b| match i {
            _ if b.a == i => Some((b.b, b.kind)),
            _ if b.b == i => Some((b.a, b.kind)),
            _ => None,
        })
    }

    fn angles(&self, i: usize) -> Vec<f32> {
        let from = self.atoms[i].at;
        let mut out: Vec<f32> = self
            .others(i)
            .map(|(o, _)| angle(from, self.atoms[o].at).rem_euclid(TAU))
            .collect();
        out.sort_by(f32::total_cmp);
        out
    }

    pub fn add_atom(&mut self, symbol: &str, at: P) -> usize {
        self.atoms.push(Atom {
            symbol: symbol.to_owned(),
            at,
            charge: 0,
        });
        self.atoms.len() - 1
    }

    /// Two atoms have at most one bond: a second one replaces it.
    pub fn connect(&mut self, a: usize, b: usize, kind: Kind) {
        if a == b {
            return;
        }
        let new = Bond { a, b, kind };
        match self.bond_of(a, b) {
            Some(i) => self.bonds[i] = new,
            None => self.bonds.push(new),
        }
    }

    pub fn remove_atom(&mut self, i: usize) {
        self.atoms.remove(i);
        self.bonds.retain(|b| b.a != i && b.b != i);
        for b in &mut self.bonds {
            b.a -= usize::from(b.a > i);
            b.b -= usize::from(b.b > i);
        }
    }

    pub fn remove_bond(&mut self, i: usize) {
        let b = self.bonds.remove(i);
        // Carbon at the end of nothing is what was drawn with the bond.
        for i in [b.a.max(b.b), b.a.min(b.b)] {
            if self.others(i).next().is_none() && self.atoms[i].symbol == "C" {
                self.remove_atom(i);
            }
        }
    }

    // ------------------------------------------------------------------------------------ Angles

    /// Where the next bond of an atom goes by itself.
    pub fn sprout(&self, i: usize) -> f32 {
        let here = self.atoms[i].at;
        let angles = self.angles(i);
        let room = |a: f32| {
            let end = add(here, dir(a));
            let near = self.atoms.iter().enumerate().filter(|(o, _)| *o != i);
            near.map(|(_, o)| dist(o.at, end).powi(-4)).sum::<f32>()
        };
        match angles[..] {
            [] => -FRAC_PI_6,
            [one] => {
                let orders: i32 = self.others(i).map(|(_, k)| k.order()).sum();
                if orders == 3 {
                    return one + PI;
                }
                let turns = [one + TAU / 3.0, one - TAU / 3.0];
                match room(turns[0]) <= room(turns[1]) {
                    true => turns[0],
                    false => turns[1],
                }
            }
            _ => {
                let gap = |k: usize| {
                    let next = angles[(k + 1) % angles.len()];
                    let g = (next - angles[k]).rem_euclid(TAU);
                    if g == 0.0 { TAU } else { g }
                };
                // Of gaps of the same size, the one with the most room.
                let score = |k: &usize| gap(*k) - 0.05 * room(angles[*k] + gap(*k) / 2.0).min(10.0);
                let k = (0..angles.len()).max_by(|a, b| score(a).total_cmp(&score(b)));
                k.map_or(0.0, |k| angles[k] + gap(k) / 2.0)
            }
        }
    }

    /// The end of a bond drawn from `from` to about `to`: on an atom that is there, or one bond away
    /// in steps of 30 degrees, counted from the bonds that are there and from the horizontal.
    pub fn snap(&self, from: P, atom: Option<usize>, to: P) -> (P, Option<usize>) {
        if let Some(i) = self.near(to, NEAR + 0.08).filter(|i| Some(*i) != atom) {
            return (self.atoms[i].at, Some(i));
        }
        let want = angle(from, to);
        let bases = atom.map(|i| self.angles(i)).unwrap_or_default();
        let step = |base: f32| base + ((want - base) / FRAC_PI_6).round() * FRAC_PI_6;
        let best = bases.into_iter().chain([0.0]).map(step);
        let best = best.min_by(|a, b| apart(*a, want).total_cmp(&apart(*b, want)));
        let end = add(from, dir(best.unwrap_or(want)));
        match self.near(end, NEAR).filter(|i| Some(*i) != atom) {
            Some(i) => (self.atoms[i].at, Some(i)),
            None => (end, None),
        }
    }

    /// A bond to a new atom, or to the one that is there already.
    pub fn grow(&mut self, i: usize, symbol: &str, kind: Kind) -> usize {
        let from = self.atoms[i].at;
        let end = add(from, dir(self.sprout(i)));
        let to = self.near(end, NEAR).filter(|o| *o != i);
        let to = to.unwrap_or_else(|| self.add_atom(symbol, end));
        self.connect(i, to, kind);
        to
    }

    /// The corners of a ring that has the side `a`–`b` and lies towards `side`.
    fn corners(a: P, b: P, n: usize, side: P) -> Vec<P> {
        let d = sub(b, a);
        let left = dot([-d[1], d[0]], sub(side, a)) >= 0.0;
        let turn = if left { TAU } else { -TAU } / n as f32;
        let (mut at, mut heading) = (b, d[1].atan2(d[0]));
        let long = dist(a, b);
        let mut out = vec![a, b];
        for _ in 2..n {
            heading += turn;
            at = add(at, mul(dir(heading), long));
            out.push(at);
        }
        out
    }

    /// Adds a ring: on a bond, at an atom, or in free space around `at`.
    pub fn add_ring(&mut self, n: usize, aromatic: bool, at: P) {
        let radius = 0.5 / (PI / n as f32).sin();
        let around = |c: P, first: f32| -> Vec<P> {
            let corner = |i| add(c, mul(dir(first + TAU * i as f32 / n as f32), radius));
            (0..n).map(corner).collect()
        };
        let spots = if let Some(i) = self.near(at, NEAR) {
            let out = self.sprout(i);
            around(add(self.atoms[i].at, mul(dir(out), radius)), out + PI)
        } else if let Some(b) = self.bond_near(at, NEAR) {
            let (p, q) = (
                self.atoms[self.bonds[b].a].at,
                self.atoms[self.bonds[b].b].at,
            );
            // The side with more room, or the one that was pointed at.
            let d = sub(q, p);
            let middle = mul(add(p, q), 0.5);
            let across = mul([-d[1], d[0]], 0.9);
            let full = |c: P| -> f32 {
                let far = self.atoms.iter().map(|a| dist(a.at, c).max(0.1));
                far.map(|d| d.powi(-3)).sum()
            };
            let (one, two) = (add(middle, across), sub(middle, across));
            let side = match full(one) - full(two) {
                d if d < -0.05 => one,
                d if d > 0.05 => two,
                _ => at,
            };
            Self::corners(p, q, n, side)
        } else {
            // Flat at the bottom, except for a six-ring, which stands on a corner.
            let first = if n == 6 {
                PI / 6.0
            } else {
                PI / 2.0 + PI / n as f32
            };
            around(at, first)
        };
        let ids: Vec<usize> = spots
            .into_iter()
            .map(|p| self.near(p, NEAR).unwrap_or_else(|| self.add_atom("C", p)))
            .collect();
        for k in 0..n {
            let (a, b) = (ids[k], ids[(k + 1) % n]);
            if self.bond_of(a, b).is_none() {
                self.connect(a, b, Kind::Single);
            }
        }
        if aromatic {
            let doubled = |m: &Self, i: usize| m.others(i).any(|(_, k)| k == Kind::Double);
            let all = (0..2).map(|start| {
                let mut m = self.clone();
                let mut count = 0;
                for k in 0..n {
                    let (a, b) = (ids[(k + start) % n], ids[(k + start + 1) % n]);
                    if !doubled(&m, a) && !doubled(&m, b) {
                        m.connect(a, b, Kind::Double);
                        count += 1;
                    }
                }
                (count, m)
            });
            if let Some((_, m)) = all.max_by_key(|(n, _)| *n) {
                *self = m;
            }
        }
    }

    // ------------------------------------------------------------------------------------- Counts

    fn orders(&self, i: usize) -> i32 {
        self.others(i).map(|(_, k)| k.order()).sum()
    }

    /// The numbers of bonds that an atom may have, with its charge.
    fn may_have(atom: &Atom) -> Option<Vec<i32>> {
        let (valences, _) = element(&atom.symbol)?;
        let charge = i32::from(atom.charge);
        let by = match atom.symbol.as_str() {
            "H" | "C" | "Si" => -charge.abs(),
            "B" => -charge,
            _ => charge,
        };
        Some(valences.iter().map(|v| (v + by).max(0)).collect())
    }

    /// Hydrogen atoms that are there without being drawn.
    pub fn hydrogens(&self, i: usize) -> u32 {
        let atom = &self.atoms[i];
        let has = self.orders(i);
        let Some(may) = Self::may_have(atom) else {
            return 0;
        };
        // A single H is one half of nothing: hydrogen as a gas is drawn with its bond.
        if atom.symbol == "H" {
            return 0;
        }
        let free = may.into_iter().find(|v| *v >= has).map_or(0, |v| v - has);
        free.max(0) as u32
    }

    /// Atoms with more bonds than they can have.
    pub fn too_many(&self) -> Vec<usize> {
        let over = |i: &usize| {
            let most = Self::may_have(&self.atoms[*i]).and_then(|v| v.into_iter().max());
            most.is_some_and(|m| self.orders(*i) > m)
        };
        (0..self.atoms.len()).filter(over).collect()
    }

    /// Free pairs of electrons of an atom, and whether one electron is left alone.
    pub fn free_pairs(&self, i: usize) -> (u32, bool) {
        let atom = &self.atoms[i];
        let Some((_, outer)) = element(&atom.symbol) else {
            return (0, false);
        };
        let used = i32::from(atom.charge) + self.orders(i) + self.hydrogens(i) as i32;
        let free = (outer - used).max(0) as u32;
        (free / 2, free % 2 == 1)
    }

    pub fn counts(&self) -> BTreeMap<String, u32> {
        let mut out = BTreeMap::new();
        for (i, a) in self.atoms.iter().enumerate() {
            *out.entry(a.symbol.clone()).or_insert(0) += 1;
            let h = self.hydrogens(i);
            if h > 0 {
                *out.entry("H".to_owned()).or_insert(0) += h;
            }
        }
        out
    }

    pub fn charge(&self) -> i32 {
        self.atoms.iter().map(|a| i32::from(a.charge)).sum()
    }

    /// Carbon, hydrogen, then the rest by the alphabet, such as C₂H₆O.
    pub fn formula(&self) -> String {
        let counts = self.counts();
        let carbon = counts.contains_key("C");
        let mut all: Vec<_> = counts.iter().collect();
        all.sort_by_key(|(s, _)| match s.as_str() {
            "C" if carbon => (0, ""),
            "H" if carbon => (1, ""),
            s => (2, s),
        });
        let mut out = String::new();
        let small = |n: u32, zero: u32| -> String {
            let digit = |c: char| char::from_u32(zero + c as u32 - 48).unwrap_or(c);
            n.to_string().chars().map(digit).collect()
        };
        for (symbol, n) in all {
            out.push_str(symbol);
            if *n > 1 {
                out.push_str(&small(*n, 0x2080));
            }
        }
        let charge = self.charge();
        if charge != 0 {
            for c in charge
                .unsigned_abs()
                .to_string()
                .chars()
                .filter(|_| charge.abs() > 1)
            {
                out.push(match c {
                    '1' => '\u{b9}',
                    '2' => '\u{b2}',
                    '3' => '\u{b3}',
                    c => char::from_u32(0x2070 + c as u32 - 48).unwrap_or(c),
                });
            }
            out.push(if charge > 0 { '\u{207a}' } else { '\u{207b}' });
        }
        out
    }

    /// In grams per mole.
    pub fn mass(&self) -> f64 {
        let of = |s: &str| super::elements::by_symbol(s).map_or(0.0, |e| e.mass);
        self.counts()
            .iter()
            .map(|(s, n)| of(s) * f64::from(*n))
            .sum()
    }

    /// Draws the hydrogen atoms that were only thought before, for a Lewis structure.
    pub fn show_hydrogens(&mut self) {
        for i in 0..self.atoms.len() {
            let n = self.hydrogens(i) as usize;
            let angles = self.angles(i);
            for k in 1..=n {
                let a = match angles[..] {
                    [] => -PI / 2.0 + TAU * k as f32 / n.max(1) as f32,
                    [one] => one + TAU * k as f32 / (n + 1) as f32,
                    _ => self.sprout(i),
                };
                let end = add(self.atoms[i].at, mul(dir(a), 0.85));
                let h = self.add_atom("H", end);
                self.connect(i, h, Kind::Single);
            }
        }
    }

    pub fn hide_hydrogens(&mut self) {
        for i in (0..self.atoms.len()).rev() {
            let a = &self.atoms[i];
            let others: Vec<_> = self.others(i).collect();
            let plain = matches!(others[..], [(o, Kind::Single)] if self.atoms[o].symbol != "H");
            if a.symbol == "H" && a.charge == 0 && plain {
                self.remove_atom(i);
            }
        }
    }

    // -------------------------------------------------------------------------------------- Rings

    /// The smallest ring with this bond.
    fn ring_of(&self, bond: usize) -> Option<Vec<usize>> {
        let Bond { a, b, .. } = self.bonds[bond];
        let mut from = vec![usize::MAX; self.atoms.len()];
        let mut next = VecDeque::from([a]);
        from[a] = a;
        while let Some(i) = next.pop_front() {
            for (o, _) in self.others(i) {
                if (i, o) == (a, b) || from[o] != usize::MAX {
                    continue;
                }
                from[o] = i;
                if o == b {
                    let mut ring = vec![b];
                    while ring.last() != Some(&a) {
                        ring.push(from[ring[ring.len() - 1]]);
                    }
                    return Some(ring);
                }
                next.push_back(o);
            }
        }
        None
    }

    fn rings(&self) -> Vec<Vec<usize>> {
        let mut seen = BTreeSet::new();
        let mut out: Vec<_> = (0..self.bonds.len())
            .filter_map(|b| self.ring_of(b))
            .collect();
        out.retain(|r| seen.insert(r.iter().copied().collect::<BTreeSet<_>>()));
        out.sort_by_key(Vec::len);
        out
    }

    // ------------------------------------------------------------------------------------ Drawing

    fn is_named(&self, i: usize) -> bool {
        let a = &self.atoms[i];
        a.symbol != "C" || a.charge != 0 || self.carbons || self.others(i).next().is_none()
    }

    /// The hydrogens of a name stand before it if the bonds come from the right.
    fn is_turned(&self, i: usize) -> bool {
        let sides: Vec<f32> = self.angles(i).into_iter().map(f32::cos).collect();
        let (left, right) = (
            sides.iter().any(|x| *x < -0.3),
            sides.iter().any(|x| *x > 0.3),
        );
        right && !left
    }

    /// Left, top, right and bottom of what is drawn.
    pub fn bounds(&self) -> [f32; 4] {
        let start = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let all = self.atoms.iter().enumerate().fold(start, |b, (i, a)| {
            let named = self.is_named(i);
            let up = if named { 0.42 } else { 0.12 };
            let side = if named && self.hydrogens(i) > 0 {
                0.95
            } else {
                up
            };
            let (l, r) = if self.is_turned(i) {
                (side, up)
            } else {
                (up, side)
            };
            [
                b[0].min(a.at[0] - l),
                b[1].min(a.at[1] - up),
                b[2].max(a.at[0] + r),
                b[3].max(a.at[1] + up),
            ]
        });
        if self.is_empty() { [0.0; 4] } else { all }
    }

    /// The structure as a picture, `scale` units for a bond.
    pub fn svg(&self, color: &str, scale: f32) -> (String, f32, f32) {
        let [l, t, r, b] = self.bounds();
        let (w, h) = ((r - l) * scale, (b - t) * scale);
        let place = |p: P| [(p[0] - l) * scale, (p[1] - t) * scale];
        let line = scale * 0.052;
        let mut out = String::new();
        let _ = write!(
            out,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w:.2}" height="{h:.2}" viewBox="0 0 {w:.2} {h:.2}"><g stroke="{color}" fill="{color}" stroke-width="{line:.2}" stroke-linecap="round" stroke-linejoin="round">"#
        );
        let mut stroke = |a: P, b: P| {
            let (a, b) = (place(a), place(b));
            let _ = write!(
                out,
                r#"<path fill="none" d="M{:.2} {:.2}L{:.2} {:.2}"/>"#,
                a[0], a[1], b[0], b[1]
            );
        };
        let mut wedges = Vec::new();
        for (n, bond) in self.bonds.iter().enumerate() {
            let (pa, pb) = (self.atoms[bond.a].at, self.atoms[bond.b].at);
            let d = sub(pb, pa);
            let long = d[0].hypot(d[1]).max(1e-3);
            let d = mul(d, 1.0 / long);
            // A name needs room, and more of it next to its hydrogens.
            let cut = |i: usize, d: P| match self.is_named(i) {
                false => 0.0,
                true => {
                    let side = if self.is_turned(i) { -d[0] } else { d[0] };
                    let wide = self.hydrogens(i) > 0 && side > 0.75;
                    let long = self.atoms[i].symbol.len() > 1 && d[0].abs() > 0.5;
                    0.27 + 0.4 * f32::from(u8::from(wide)) + 0.08 * f32::from(u8::from(long))
                }
            };
            let a = add(pa, mul(d, cut(bond.a, d)));
            let b = sub(pb, mul(d, cut(bond.b, mul(d, -1.0))));
            let up = [-d[1], d[0]];
            match bond.kind {
                Kind::Single => stroke(a, b),
                Kind::Triple => {
                    stroke(a, b);
                    for s in [0.15, -0.15] {
                        stroke(add(a, mul(up, s)), add(b, mul(up, s)));
                    }
                }
                Kind::Double => {
                    let side = self.second_line(n, up);
                    if side == 0.0 {
                        for s in [0.08, -0.08] {
                            stroke(add(a, mul(up, s)), add(b, mul(up, s)));
                        }
                    } else {
                        stroke(a, b);
                        let off = mul(up, 0.16 * side);
                        let short = |named: bool| if named { 0.0 } else { 0.12 };
                        let from = add(a, mul(d, short(self.is_named(bond.a))));
                        let to = sub(b, mul(d, short(self.is_named(bond.b))));
                        stroke(add(from, off), add(to, off));
                    }
                }
                Kind::Up => wedges.push([a, add(b, mul(up, 0.11)), sub(b, mul(up, 0.11))]),
                Kind::Down => {
                    let steps = 6;
                    for k in 0..=steps {
                        let t = k as f32 / steps as f32;
                        let at = add(a, mul(sub(b, a), t));
                        let half = mul(up, 0.015 + 0.1 * t);
                        stroke(add(at, half), sub(at, half));
                    }
                }
            }
        }
        for w in wedges {
            let [a, b, c] = w.map(place);
            let _ = write!(
                out,
                r#"<path stroke="none" d="M{:.2} {:.2}L{:.2} {:.2}L{:.2} {:.2}Z"/>"#,
                a[0], a[1], b[0], b[1], c[0], c[1]
            );
        }
        for i in 0..self.atoms.len() {
            if self.is_named(i) {
                self.name(&mut out, i, place(self.atoms[i].at), scale);
            }
            if self.pairs {
                self.electrons(&mut out, i, place(self.atoms[i].at), scale);
            }
        }
        out.push_str("</g></svg>");
        (out, w, h)
    }

    /// On which side the second line of a double bond is. 0 for one on either side.
    fn second_line(&self, bond: usize, up: P) -> f32 {
        let Bond { a, b, .. } = self.bonds[bond];
        let at = self.atoms[a].at;
        let side = |p: P| dot(sub(p, at), up);
        if let Some(ring) = self.ring_of(bond) {
            let middle: f32 = ring.iter().map(|i| side(self.atoms[*i].at)).sum();
            return middle.signum();
        }
        let more = |i: usize, not: usize| self.others(i).filter(move |(o, _)| *o != not);
        if more(a, b).next().is_none() || more(b, a).next().is_none() {
            return 0.0;
        }
        let all: f32 = more(a, b)
            .chain(more(b, a))
            .map(|(o, _)| side(self.atoms[o].at).signum())
            .sum();
        if all < 0.0 { -1.0 } else { 1.0 }
    }

    /// The symbol in the middle of its place, with hydrogens and the charge.
    fn name(&self, out: &mut String, i: usize, at: P, scale: f32) {
        let atom = &self.atoms[i];
        let em = scale * 0.52;
        let small = em * 0.68;
        let base = at[1] + em * 0.36;
        let mut put = |text: &str, x: f32, y: f32, size: f32| {
            let mut x = x;
            for c in text.chars() {
                let (path, wide) = super::latex_svg::letter(c, size, x, y);
                let _ = write!(out, r#"<path stroke="none" d="{path}"/>"#);
                x += wide;
            }
            x
        };
        let wide = |text: &str, size: f32| -> f32 {
            text.chars()
                .map(|c| super::latex_svg::letter(c, size, 0.0, 0.0).1)
                .sum()
        };
        let own = wide(&atom.symbol, em);
        let left = at[0] - own / 2.0;
        let mut right = put(&atom.symbol, left, base, em);
        let n = self.hydrogens(i);
        let many = if n > 1 { n.to_string() } else { String::new() };
        let low = base + em * 0.18;
        if n > 0 {
            if self.is_turned(i) {
                let start = left - wide("H", em) - wide(&many, small);
                let x = put("H", start, base, em);
                put(&many, x, low, small);
            } else {
                let x = put("H", right, base, em);
                right = put(&many, x, low, small);
            }
        }
        if atom.charge != 0 {
            let n = atom.charge.unsigned_abs();
            let sign = if atom.charge > 0 { "+" } else { "\u{2212}" };
            let text = if n > 1 {
                format!("{n}{sign}")
            } else {
                sign.to_owned()
            };
            put(&text, right + em * 0.03, base - em * 0.5, small);
        }
    }

    /// Free pairs as short lines where there is room, a single electron as a dot.
    fn electrons(&self, out: &mut String, i: usize, at: P, scale: f32) {
        let (pairs, single) = self.free_pairs(i);
        let mut taken = self.angles(i);
        if self.hydrogens(i) > 0 {
            taken.push(if self.is_turned(i) { PI } else { 0.0 });
        }
        if self.atoms[i].charge != 0 {
            taken.push(-PI / 4.0);
        }
        for n in 0..pairs + u32::from(single) {
            let slots = (0..8).map(|k| k as f32 * PI / 4.0);
            let room = |a: f32| taken.iter().map(|t| apart(*t, a)).fold(PI, f32::min);
            // Straight up, down and to the sides before the corners.
            let score = |a: f32| {
                room(a)
                    + if (a / (PI / 2.0)).fract() < 0.01 {
                        0.2
                    } else {
                        0.0
                    }
            };
            let Some(a) = slots.max_by(|a, b| score(*a).total_cmp(&score(*b))) else {
                return;
            };
            taken.push(a);
            let c = add(at, mul(dir(a), scale * 0.34));
            if n == pairs {
                let _ = write!(
                    out,
                    r#"<circle stroke="none" cx="{:.2}" cy="{:.2}" r="{:.2}"/>"#,
                    c[0],
                    c[1],
                    scale * 0.045
                );
                continue;
            }
            let half = mul(dir(a + PI / 2.0), scale * 0.15);
            let (p, q) = (add(c, half), sub(c, half));
            let _ = write!(
                out,
                r#"<path fill="none" d="M{:.2} {:.2}L{:.2} {:.2}"/>"#,
                p[0], p[1], q[0], q[1]
            );
        }
    }

    // -------------------------------------------------------------------------------------- Files

    pub fn to_molfile(&self, name: &str) -> String {
        let name = name.lines().next().unwrap_or("");
        let mut out = format!("{name}\n  NoteTypeSys       2D\n");
        // The comment line carries how it is shown here.
        out.push_str(match (self.carbons, self.pairs) {
            (true, true) => "carbons pairs\n",
            (true, false) => "carbons\n",
            (false, true) => "pairs\n",
            _ => "\n",
        });
        let (n, m) = (self.atoms.len(), self.bonds.len());
        let _ = writeln!(out, "{n:>3}{m:>3}  0  0  0  0  0  0  0  0999 V2000");
        for a in &self.atoms {
            let (x, y) = (a.at[0] * 1.5, -a.at[1] * 1.5);
            let _ = writeln!(
                out,
                "{x:>10.4}{y:>10.4}{:>10.4} {:<3} 0  0  0  0  0  0  0  0  0  0  0  0",
                0.0, a.symbol
            );
        }
        for b in &self.bonds {
            let stereo = match b.kind {
                Kind::Up => 1,
                Kind::Down => 6,
                _ => 0,
            };
            let _ = writeln!(
                out,
                "{:>3}{:>3}{:>3}{stereo:>3}  0  0  0",
                b.a + 1,
                b.b + 1,
                b.kind.order()
            );
        }
        let charged: Vec<_> = self
            .atoms
            .iter()
            .enumerate()
            .filter(|a| a.1.charge != 0)
            .collect();
        for some in charged.chunks(8) {
            let _ = write!(out, "M  CHG{:>3}", some.len());
            for (i, a) in some {
                let _ = write!(out, "{:>4}{:>4}", i + 1, a.charge);
            }
            out.push('\n');
        }
        out.push_str("M  END\n");
        out
    }

    pub fn from_molfile(text: &str) -> Option<Self> {
        let lines: Vec<&str> = text.lines().collect();
        let head = lines.get(3)?;
        let number = |s: Option<&str>| s.and_then(|s| s.trim().parse::<usize>().ok());
        let (n, m) = (number(head.get(0..3))?, number(head.get(3..6))?);
        let mut out = Self {
            carbons: lines[2].contains("carbons"),
            pairs: lines[2].contains("pairs"),
            ..Self::default()
        };
        for line in lines.get(4..4 + n)? {
            let place = |r| line.get(r).and_then(|s: &str| s.trim().parse::<f32>().ok());
            let (x, y) = (place(0..10)?, place(10..20)?);
            let symbol = line.get(31..34).or(line.get(31..))?.trim();
            if !x.is_finite() || !y.is_finite() || symbol.is_empty() {
                return None;
            }
            out.add_atom(symbol, [x, -y]);
        }
        for line in lines.get(4 + n..4 + n + m)? {
            let (a, b) = (number(line.get(0..3))?, number(line.get(3..6))?);
            if a == 0 || b == 0 || a > n || b > n || a == b {
                return None;
            }
            let kind = match (number(line.get(6..9))?, number(line.get(9..12))) {
                (2, _) => Kind::Double,
                (3, _) => Kind::Triple,
                (_, Some(1)) => Kind::Up,
                (_, Some(6)) => Kind::Down,
                _ => Kind::Single,
            };
            out.connect(a - 1, b - 1, kind);
        }
        for line in lines.iter().filter(|l| l.starts_with("M  CHG")) {
            let all: Vec<i32> = line[6..]
                .split_whitespace()
                .filter_map(|s| s.parse().ok())
                .collect();
            for pair in all.get(1..).unwrap_or(&[]).as_chunks::<2>().0 {
                let atom = usize::try_from(pair[0] - 1)
                    .ok()
                    .and_then(|i| out.atoms.get_mut(i));
                if let Some(a) = atom {
                    a.charge = pair[1].clamp(-9, 9) as i8;
                }
            }
        }
        // One bond is one long here, whatever the other program used.
        let mut long: Vec<f32> = out
            .bonds
            .iter()
            .map(|b| dist(out.atoms[b.a].at, out.atoms[b.b].at))
            .collect();
        long.sort_by(f32::total_cmp);
        let long = long
            .get(long.len() / 2)
            .copied()
            .filter(|l| *l > 1e-3)
            .unwrap_or(1.5);
        out.atoms
            .iter_mut()
            .for_each(|a| a.at = mul(a.at, 1.0 / long));
        Some(out)
    }

    // ------------------------------------------------------------------------------------- SMILES

    /// Reads a structure written as SMILES, such as `CC(=O)O`, and lays it out.
    pub fn from_smiles(text: &str) -> Option<Self> {
        let mut m = Self::default();
        let mut soft = Vec::new();
        let chars: Vec<char> = text.trim().chars().collect();
        let (mut last, mut open) = (None, Vec::new());
        let mut rings: BTreeMap<u32, (usize, Option<Kind>)> = BTreeMap::new();
        let mut kind = None;
        let mut i = 0;
        if chars.is_empty() || chars.len() > 400 {
            return None;
        }
        while i < chars.len() {
            let c = chars[i];
            i += 1;
            let mut found = None;
            match c {
                '-' | '/' | '\\' => kind = Some(Kind::Single),
                '=' => kind = Some(Kind::Double),
                '#' => kind = Some(Kind::Triple),
                ':' => {}
                '.' => last = None,
                '(' => open.push(last),
                ')' => last = open.pop()?,
                '%' | '0'..='9' => {
                    let n = if c == '%' {
                        let two: String = chars.get(i..i + 2)?.iter().collect();
                        i += 2;
                        two.parse().ok()?
                    } else {
                        c.to_digit(10)?
                    };
                    let here = last?;
                    match rings.remove(&n) {
                        Some((other, k)) => {
                            m.connect(other, here, kind.take().or(k).unwrap_or(Kind::Single));
                        }
                        None => {
                            rings.insert(n, (here, kind.take()));
                        }
                    }
                }
                '[' => {
                    let end = i + chars[i..].iter().position(|c| *c == ']')?;
                    let inside: String = chars[i..end].iter().collect();
                    i = end + 1;
                    let rest = inside.trim_start_matches(|c: char| c.is_ascii_digit());
                    let two = rest
                        .get(..2)
                        .filter(|s| super::elements::by_symbol(s).is_some());
                    let one = two.or(rest.get(..1))?;
                    let is_soft = one.starts_with(|c: char| c.is_ascii_lowercase());
                    let mut charge = 0i32;
                    let tail: Vec<char> = rest[one.len()..].chars().collect();
                    for (k, c) in tail.iter().enumerate() {
                        let sign = match c {
                            '+' => 1,
                            '-' => -1,
                            _ => continue,
                        };
                        let n = tail.get(k + 1).and_then(|d| d.to_digit(10));
                        charge += sign * n.unwrap_or(1) as i32;
                    }
                    let mut symbol = one.to_owned();
                    symbol[..1].make_ascii_uppercase();
                    super::elements::by_symbol(&symbol)?;
                    found = Some((symbol, is_soft, charge));
                }
                'C' if chars.get(i) == Some(&'l') => {
                    i += 1;
                    found = Some(("Cl".into(), false, 0));
                }
                'B' if chars.get(i) == Some(&'r') => {
                    i += 1;
                    found = Some(("Br".into(), false, 0));
                }
                'B' | 'C' | 'N' | 'O' | 'P' | 'S' | 'F' | 'I' => {
                    found = Some((c.to_string(), false, 0));
                }
                'b' | 'c' | 'n' | 'o' | 'p' | 's' => {
                    found = Some((c.to_ascii_uppercase().to_string(), true, 0));
                }
                _ => return None,
            }
            if let Some((symbol, is_soft, charge)) = found {
                let new = m.add_atom(&symbol, [0.0; 2]);
                m.atoms[new].charge = charge.clamp(-9, 9) as i8;
                soft.push(is_soft);
                if let Some(l) = last {
                    m.connect(l, new, kind.take().unwrap_or(Kind::Single));
                }
                last = Some(new);
            }
        }
        if !rings.is_empty() || !open.is_empty() {
            return None;
        }
        m.set_double_bonds(&soft)?;
        m.lay_out();
        Some(m)
    }

    /// Gives every aromatic atom that needs one its double bond.
    fn set_double_bonds(&mut self, soft: &[bool]) -> Option<()> {
        fn pair(m: &mut Molecule, need: &mut [bool], from: usize, tries: &mut u32) -> bool {
            let Some(i) = (from..need.len()).find(|i| need[*i]) else {
                return true;
            };
            *tries += 1;
            let near: Vec<usize> = m.others(i).map(|(o, _)| o).filter(|o| need[*o]).collect();
            for o in near {
                if *tries > 20_000 {
                    return false;
                }
                let bond = m.bond_of(i, o).unwrap_or(0);
                (need[i], need[o]) = (false, false);
                m.bonds[bond].kind = Kind::Double;
                if pair(m, need, i, tries) {
                    return true;
                }
                (need[i], need[o]) = (true, true);
                m.bonds[bond].kind = Kind::Single;
            }
            false
        }
        let needs = |i: usize| {
            // Oxygen, sulfur, and nitrogen with three bonds give a pair of electrons instead.
            soft[i] && self.others(i).all(|(_, k)| k.order() == 1) && self.hydrogens(i) > 0
        };
        let mut need: Vec<bool> = (0..self.atoms.len()).map(needs).collect();
        if pair(self, &mut need, 0, &mut 0) {
            return Some(());
        }
        // One nitrogen that keeps its hydrogen, such as in pyrrole, written without it.
        for i in 0..need.len() {
            if need[i] && self.atoms[i].symbol == "N" {
                need[i] = false;
                if pair(self, &mut need, 0, &mut 0) {
                    return Some(());
                }
                need[i] = true;
            }
        }
        None
    }

    /// Places every atom anew with the usual angles.
    pub fn lay_out(&mut self) {
        let n = self.atoms.len();
        let rings = self.rings();
        let bonds = std::mem::take(&mut self.bonds);
        let old = std::mem::take(&mut self.atoms);
        // Atoms are placed one after the other: this is where each of them went.
        let mut new = vec![usize::MAX; n];
        let mut right = 0.0;
        let mut todo = VecDeque::new();
        for start in 0..n {
            if new[start] != usize::MAX {
                continue;
            }
            let first = self.atoms.len();
            new[start] = self.add_atom("C", [0.0; 2]);
            todo.push_back(start);
            while let Some(i) = todo.pop_front() {
                self.lay_rings(&rings, &bonds, &mut new, &mut todo, i);
                for b in &bonds {
                    let o = match (b.a == i, b.b == i) {
                        (true, _) => b.b,
                        (_, true) => b.a,
                        _ => continue,
                    };
                    if new[o] == usize::MAX {
                        let end = add(self.atoms[new[i]].at, dir(self.sprout(new[i])));
                        new[o] = self.add_atom("C", end);
                        todo.push_back(o);
                    }
                    self.connect(new[i], new[o], b.kind);
                }
            }
            // A six-ring stands on a corner.
            if let Some(r) = rings
                .iter()
                .find(|r| r.len() == 6 && (first..usize::MAX).contains(&new[r[0]]))
            {
                let (a, b) = (self.atoms[new[r[0]]].at, self.atoms[new[r[1]]].at);
                let third = PI / 3.0;
                let off = (angle(a, b) - PI / 2.0).rem_euclid(third);
                let by = if off > third / 2.0 { third - off } else { -off };
                let turn = dir(by);
                for x in &mut self.atoms[first..] {
                    let d = sub(x.at, a);
                    let d = [
                        d[0] * turn[0] - d[1] * turn[1],
                        d[0] * turn[1] + d[1] * turn[0],
                    ];
                    x.at = add(a, d);
                }
            }
            // The next part stands to the right of this one.
            let (mut l, mut r) = (f32::MAX, f32::MIN);
            for a in &self.atoms[first..] {
                (l, r) = (l.min(a.at[0]), r.max(a.at[0]));
            }
            for a in &mut self.atoms[first..] {
                a.at[0] += right - l;
            }
            right += r - l + 1.8;
        }
        let mut atoms = old.clone();
        for (i, a) in old.into_iter().enumerate() {
            let at = self.atoms[new[i]].at;
            atoms[i] = Atom { at, ..a };
        }
        self.atoms = atoms;
        self.bonds = bonds;
    }

    fn lay_rings(
        &mut self,
        rings: &[Vec<usize>],
        bonds: &[Bond],
        new: &mut [usize],
        todo: &mut VecDeque<usize>,
        i: usize,
    ) {
        while let Some((ring, edge)) = rings
            .iter()
            .filter(|r| r.iter().any(|a| new[*a] == usize::MAX))
            .find_map(|r| {
                let n = r.len();
                let set = |k: usize| new[r[k % n]] != usize::MAX;
                let edge = (0..n).find(|k| set(*k) && set(k + 1));
                let at = edge.or_else(|| r.iter().position(|a| *a == i))?;
                Some((r, (at, edge.is_some())))
            })
        {
            let n = ring.len();
            let (at, fused) = edge;
            let first = self.atoms[new[ring[at]]].at;
            let radius = 0.5 / (PI / n as f32).sin();
            let spots = if fused {
                let next = self.atoms[new[ring[(at + 1) % n]]].at;
                let d = sub(next, first);
                let middle = mul(add(first, next), 0.5);
                let out = |s: f32| add(middle, mul([-d[1], d[0]], s * radius));
                let full = |c: P| {
                    self.atoms
                        .iter()
                        .map(|a| dist(a.at, c).max(0.1).powi(-3))
                        .sum::<f32>()
                };
                let side = if full(out(1.0)) <= full(out(-1.0)) {
                    1.0
                } else {
                    -1.0
                };
                Self::corners(first, next, n, out(side))
            } else {
                let to = match self.others(new[ring[at]]).next() {
                    Some(_) => self.sprout(new[ring[at]]),
                    None => PI / 2.0,
                };
                let c = add(first, mul(dir(to), radius));
                let turn = |k| add(c, mul(dir(to + PI + TAU * k as f32 / n as f32), radius));
                (0..n).map(turn).collect()
            };
            for (k, spot) in spots.into_iter().enumerate() {
                let a = ring[(at + k) % n];
                if new[a] == usize::MAX {
                    new[a] = self.add_atom("C", spot);
                    todo.push_back(a);
                }
            }
            for b in bonds {
                if ring.contains(&b.a) && ring.contains(&b.b) {
                    self.connect(new[b.a], new[b.b], b.kind);
                }
            }
        }
    }
}

/// Molecules that are often needed: name and SMILES.
pub const KNOWN: [(&str, &str); 44] = [
    ("Water", "O"),
    ("Ammonia", "N"),
    ("Carbon dioxide", "O=C=O"),
    ("Nitric acid", "O[N+](=O)[O-]"),
    ("Sulfuric acid", "OS(=O)(=O)O"),
    ("Phosphoric acid", "OP(=O)(O)O"),
    ("Methane", "C"),
    ("Ethane", "CC"),
    ("Propane", "CCC"),
    ("Butane", "CCCC"),
    ("Isobutane", "CC(C)C"),
    ("Octane", "CCCCCCCC"),
    ("Ethene", "C=C"),
    ("Ethyne", "C#C"),
    ("Methanol", "CO"),
    ("Ethanol", "CCO"),
    ("Glycerol", "OCC(O)CO"),
    ("Formaldehyde", "C=O"),
    ("Acetaldehyde", "CC=O"),
    ("Acetone", "CC(=O)C"),
    ("Formic acid", "OC=O"),
    ("Acetic acid", "CC(=O)O"),
    ("Lactic acid", "CC(O)C(=O)O"),
    ("Citric acid", "OC(=O)CC(O)(C(=O)O)CC(=O)O"),
    ("Ethyl acetate", "CCOC(=O)C"),
    ("Diethyl ether", "CCOCC"),
    ("Chloroform", "ClC(Cl)Cl"),
    ("Urea", "NC(=O)N"),
    ("Benzene", "c1ccccc1"),
    ("Toluene", "Cc1ccccc1"),
    ("Phenol", "Oc1ccccc1"),
    ("Aniline", "Nc1ccccc1"),
    ("Naphthalene", "c1ccc2ccccc2c1"),
    ("Cyclohexane", "C1CCCCC1"),
    ("Pyridine", "c1ccncc1"),
    ("Glycine", "NCC(=O)O"),
    ("Alanine", "CC(N)C(=O)O"),
    ("Glucose", "OCC1OC(O)C(O)C(O)C1O"),
    ("Aspirin", "CC(=O)Oc1ccccc1C(=O)O"),
    ("Paracetamol", "CC(=O)Nc1ccc(O)cc1"),
    ("Ibuprofen", "CC(C)Cc1ccc(cc1)C(C)C(=O)O"),
    ("Caffeine", "Cn1cnc2c1c(=O)n(C)c(=O)n2C"),
    ("Dopamine", "NCCc1ccc(O)c(O)c1"),
    ("Adrenaline", "CNCC(O)c1ccc(O)c(O)c1"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn read(s: &str) -> Molecule {
        Molecule::from_smiles(s).unwrap_or_else(|| panic!("{s}"))
    }

    #[test]
    fn known_molecules_have_the_right_formula_and_mass() {
        let is = |name: &str, formula: &str, mass: f64| {
            let (_, smiles) = KNOWN.iter().find(|k| k.0 == name).unwrap();
            let m = read(smiles);
            assert_eq!(m.formula(), formula, "{name}");
            assert!((m.mass() - mass).abs() < 0.05, "{name} {}", m.mass());
        };
        is("Water", "H\u{2082}O", 18.015);
        is("Ethanol", "C\u{2082}H\u{2086}O", 46.069);
        is("Sulfuric acid", "H\u{2082}O\u{2084}S", 98.07);
        is("Nitric acid", "HNO\u{2083}", 63.012);
        is("Glucose", "C\u{2086}H\u{2081}\u{2082}O\u{2086}", 180.156);
        is("Naphthalene", "C\u{2081}\u{2080}H\u{2088}", 128.17);
        is(
            "Caffeine",
            "C\u{2088}H\u{2081}\u{2080}N\u{2084}O\u{2082}",
            194.19,
        );
        is("Aspirin", "C\u{2089}H\u{2088}O\u{2084}", 180.16);
        is("Pyridine", "C\u{2085}H\u{2085}N", 79.10);
    }

    #[test]
    fn everything_laid_out_has_bonds_of_one_length_and_no_atoms_on_top_of_each_other() {
        for (name, smiles) in KNOWN {
            let m = read(smiles);
            assert!(m.too_many().is_empty(), "{name}");
            for b in &m.bonds {
                let d = dist(m.atoms[b.a].at, m.atoms[b.b].at);
                assert!((d - 1.0).abs() < 0.02, "{name}: {d}");
            }
            for i in 0..m.atoms.len() {
                for o in 0..i {
                    let d = dist(m.atoms[i].at, m.atoms[o].at);
                    assert!(d > 0.6, "{name}: {i} and {o} are {d} apart");
                }
            }
            let (svg, w, h) = m.svg("#000000", 40.0);
            assert!(w > 10.0 && h > 10.0 && svg.ends_with("</svg>"));
        }
    }

    #[test]
    fn bonds_snap_to_angles_and_to_atoms() {
        let mut m = Molecule::default();
        let a = m.add_atom("C", [0.0, 0.0]);
        let (end, on) = m.snap([0.0, 0.0], Some(a), [1.7, -0.9]);
        assert_eq!(on, None);
        assert!(dist(end, dir(-FRAC_PI_6)) < 1e-4);
        let b = m.add_atom("C", end);
        m.connect(a, b, Kind::Single);
        // A chain goes on in a zigzag, and a triple bond straight on.
        let c = m.grow(b, "C", Kind::Single);
        let turn = apart(angle(end, [0.0, 0.0]), angle(end, m.atoms[c].at));
        assert!((turn - TAU / 3.0).abs() < 1e-3);
        let d = m.grow(c, "C", Kind::Single);
        assert!(m.atoms[d].at[0] > m.atoms[c].at[0] + 0.5);
        assert_eq!(m.snap(m.atoms[c].at, Some(c), [0.1, 0.1]).1, Some(a));
        assert_eq!(m.formula(), "C\u{2084}H\u{2081}\u{2080}");
    }

    #[test]
    fn rings_share_sides() {
        let mut m = Molecule::default();
        m.add_ring(6, true, [0.0, 0.0]);
        assert_eq!(
            (m.atoms.len(), m.formula().as_str()),
            (6, "C\u{2086}H\u{2086}")
        );
        let b = &m.bonds[0];
        let side = mul(add(m.atoms[b.a].at, m.atoms[b.b].at), 0.5);
        m.add_ring(6, true, side);
        assert_eq!(m.formula(), "C\u{2081}\u{2080}H\u{2088}");
        let mut m = Molecule::default();
        for n in 3..=8 {
            m = Molecule::default();
            m.add_ring(n, false, [2.0, 1.0]);
            assert_eq!((m.atoms.len(), m.bonds.len(), m.rings().len()), (n, n, 1));
        }
        m.add_ring(5, false, m.atoms[0].at);
        assert_eq!(m.atoms.len(), 12);
    }

    #[test]
    fn a_molfile_brings_everything_back() {
        let mut m = read("C[N+](C)(C)CC([O-])=O");
        (m.bonds[0].kind, m.carbons, m.pairs) = (Kind::Up, true, true);
        let back = Molecule::from_molfile(&m.to_molfile("Betaine")).unwrap();
        assert_eq!(
            (back.formula(), back.bonds.clone()),
            (m.formula(), m.bonds.clone())
        );
        assert!(back.carbons && back.pairs && back.charge() == 0);
        for (a, b) in m.atoms.iter().zip(&back.atoms) {
            assert!(dist(a.at, b.at) < 0.01 && a.charge == b.charge);
        }
        for bad in [
            "",
            "a\nb\nc\n999999 V2000\n",
            "\n\n\n  1  1\n",
            "x\n\n\n  2  1  0\n",
        ] {
            assert!(Molecule::from_molfile(bad).is_none());
        }
    }

    #[test]
    fn hydrogens_pairs_and_mistakes() {
        let mut m = read("O");
        assert_eq!((m.hydrogens(0), m.free_pairs(0)), (2, (2, false)));
        m.show_hydrogens();
        assert_eq!(
            (m.atoms.len(), m.hydrogens(0), m.formula().as_str()),
            (3, 0, "H\u{2082}O")
        );
        m.hide_hydrogens();
        assert_eq!(m.atoms.len(), 1);
        let mut m = read("C(C)(C)(C)C");
        let new = m.add_atom("F", [0.3, 0.1]);
        m.connect(0, new, Kind::Single);
        assert_eq!(m.too_many(), [0]);
        assert_eq!(read("[NH4+]").formula(), "H\u{2084}N\u{207a}");
        assert_eq!(read("[Na+].[Cl-]").formula(), "ClNa");
        assert_eq!(read("[OH-]").free_pairs(0), (3, false));
        for bad in ["C(", "C1CC", "Xy", "c1cccc1", "C)", "[", "%"] {
            assert!(Molecule::from_smiles(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn removing_keeps_the_rest_together() {
        let mut m = read("CCO");
        m.remove_bond(0);
        assert_eq!((m.formula().as_str(), m.bonds.len()), ("CH\u{2084}O", 1));
        m.remove_atom(0);
        assert_eq!((m.atoms.len(), m.bonds.len()), (1, 0));
    }
}
