//! The generated puzzle mix ("statistical mix"), identical to the JS generator for the same seed.

use crate::chem::*;
use crate::geom::*;

const CARDINALS: [u8; 4] = [AIR, EARTH, FIRE, WATER];

struct Shape { cells: Vec<(i32, i32)>, bonds: Vec<(usize, usize)> }
fn random_shape(rng: &mut Rng, n: usize, extra_p: f64) -> Shape {
    let mut cells = vec![(0, 0)];
    let mut bonds = vec![];
    let mut guard = 0;
    while cells.len() < n && guard < 200 {
        guard += 1;
        let pi = rng.int(cells.len()); let d = rng.int(6);
        let (u, v) = (cells[pi].0 + DIRS[d].0, cells[pi].1 + DIRS[d].1);
        if cells.contains(&(u, v)) { continue; }
        cells.push((u, v)); bonds.push((pi, cells.len() - 1));
    }
    for i in 0..cells.len() { for j in (i + 1)..cells.len() {
        if hex_dist(cells[i].0 - cells[j].0, cells[i].1 - cells[j].1) != 1 { continue; }
        if bonds.iter().any(|&(a, b)| (a == i && b == j) || (a == j && b == i)) { continue; }
        if rng.chance(extra_p) { bonds.push((i, j)); }
    }}
    Shape { cells, bonds }
}
fn make_mol(cells: &[(i32, i32)], els: &[u8], bonds: &[(usize, usize)]) -> Molecule {
    normalize_mol(&Molecule { atoms: cells.iter().zip(els).map(|(&(u, v), &el)| MolAtom { el, u, v }).collect(), bonds: bonds.iter().map(|&(i, j)| Bond { i, j, triplex: false, colors: 0 }).collect(), open: vec![] })
}
fn single(el: u8) -> Molecule { Molecule { atoms: vec![MolAtom { el, u: 0, v: 0 }], bonds: vec![], open: vec![] } }
fn line_shape(n: usize, bent: bool) -> Shape {
    if n == 2 { return Shape { cells: vec![(0, 0), (1, 0)], bonds: vec![(0, 1)] }; }
    if bent { Shape { cells: vec![(0, 0), (1, 0), (1, 1)], bonds: vec![(0, 1), (1, 2)] } } else { Shape { cells: vec![(0, 0), (1, 0), (2, 0)], bonds: vec![(0, 1), (1, 2)] } }
}
fn pick_el(rng: &mut Rng, v: &[u8]) -> u8 { *rng.pick(v) }
fn with_salt() -> Vec<u8> { let mut v = vec![SALT]; v.extend(CARDINALS); v }

struct Tmpl { category: &'static str, title: String, reagents: Vec<Molecule>, products: Vec<Molecule> }

fn template(name: &str, rng: &mut Rng) -> Tmpl {
    match name {
        "join" => {
            let n = rng.weighted(&[(2usize, 4.0), (3, 4.0), (4, 2.0)]);
            let shape = random_shape(rng, n, 0.3);
            let mut pal = with_salt(); rng.shuffle(&mut pal);
            let k = rng.weighted(&[(1usize, 2.0), (2, 3.0)]);
            let pal: Vec<u8> = pal[..k].to_vec();
            let els: Vec<u8> = shape.cells.iter().map(|_| pick_el(rng, &pal)).collect();
            let mut used: Vec<u8> = vec![]; for &e in &els { if !used.contains(&e) { used.push(e); } }
            Tmpl { category: "bond", title: format!("Bond {n}"), reagents: used.iter().map(|&e| single(e)).collect(), products: vec![make_mol(&shape.cells, &els, &shape.bonds)] }
        }
        "calcify" => {
            let card = pick_el(rng, &CARDINALS);
            if rng.chance(0.3) { return Tmpl { category: "calcify", title: "Calcify".into(), reagents: vec![single(card)], products: vec![single(SALT)] }; }
            let n = rng.weighted(&[(2usize, 3.0), (3, 2.0)]);
            let shape = random_shape(rng, n, 0.2);
            let mut els: Vec<u8> = (0..shape.cells.len()).map(|i| if i == 0 || rng.chance(0.4) { SALT } else { card }).collect();
            if !els.contains(&card) { let l = els.len() - 1; els[l] = card; }
            Tmpl { category: "calcify", title: format!("Calcify + bond {n}"), reagents: vec![single(card)], products: vec![make_mol(&shape.cells, &els, &shape.bonds)] }
        }
        "split" => {
            let a = pick_el(rng, &[AIR, EARTH, FIRE, WATER, SALT]); let b = pick_el(rng, &[AIR, EARTH, FIRE, WATER, SALT]);
            if a == b {
                let n = rng.weighted(&[(2usize, 3.0), (3, 1.0)]);
                let sh = line_shape(n, rng.chance(0.5));
                let els = vec![a; sh.cells.len()];
                return Tmpl { category: "unbond", title: format!("Split {n}"), reagents: vec![make_mol(&sh.cells, &els, &sh.bonds)], products: vec![single(a)] };
            }
            let sh = line_shape(2, false);
            Tmpl { category: "unbond", title: "Split pair".into(), reagents: vec![make_mol(&sh.cells, &[a, b], &sh.bonds)], products: vec![single(a), single(b)] }
        }
        "transmute" => {
            let from = pick_el(rng, &[LEAD, TIN, IRON, COPPER, SILVER]);
            let steps = if from != SILVER && rng.chance(0.25) { 2 } else { 1 };
            let to = from - steps;
            if rng.chance(0.3) {
                let sh = line_shape(2, false);
                return Tmpl { category: "project", title: "Project + bond".into(), reagents: vec![single(QS), single(from), single(SALT)], products: vec![make_mol(&sh.cells, &[to, SALT], &sh.bonds)] };
            }
            Tmpl { category: "project", title: if steps > 1 { "Project ×2".into() } else { "Project".into() }, reagents: vec![single(QS), single(from)], products: vec![single(to)] }
        }
        "reshape" => {
            let e1 = pick_el(rng, &CARDINALS);
            let e2 = if rng.chance(0.5) { e1 } else { pick_el(rng, &[AIR, EARTH, FIRE, WATER, SALT]) };
            let src = line_shape(3, false);
            let mut dst = line_shape(3, true);
            if rng.chance(0.4) { dst = Shape { cells: vec![(0, 0), (1, 0), (0, 1)], bonds: vec![(0, 1), (0, 2), (1, 2)] }; }
            Tmpl { category: "reshape", title: "Reshape".into(), reagents: vec![make_mol(&src.cells, &[e1, e2, e1], &src.bonds)], products: vec![make_mol(&dst.cells, &[e1, e2, e1], &dst.bonds)] }
        }
        "carry" => {
            let n = rng.weighted(&[(1usize, 1.0), (2, 3.0), (3, 2.0)]);
            let shape = random_shape(rng, n, 0.3);
            let pal = [SALT, AIR, EARTH, FIRE, WATER, QS];
            let els: Vec<u8> = shape.cells.iter().map(|_| pick_el(rng, &pal)).collect();
            let m = make_mol(&shape.cells, &els, &shape.bonds);
            Tmpl { category: "carry", title: format!("Carry {n}"), reagents: vec![m.clone()], products: vec![m] }
        }
        _ => { // mix
            let shape = random_shape(rng, 3, 0.25);
            let pal = with_salt();
            let els: Vec<u8> = shape.cells.iter().map(|_| pick_el(rng, &pal)).collect();
            let pair = make_mol(&[shape.cells[0], shape.cells[1]], &[els[0], els[1]], &[(0, 1)]);
            Tmpl { category: "mix", title: "Mix".into(), reagents: vec![pair, single(els[2])], products: vec![make_mol(&shape.cells, &els, &shape.bonds)] }
        }
    }
}

pub fn generate_puzzles(seed: u32, count: usize) -> Vec<Puzzle> {
    let mut rng = Rng::new(seed);
    let weights = [("join", 30.0), ("calcify", 15.0), ("split", 12.0), ("transmute", 12.0), ("reshape", 8.0), ("carry", 8.0), ("mix", 15.0)];
    let mut list: Vec<(Puzzle, String)> = vec![];
    let mut guard = 0;
    while list.len() < count && guard < count * 30 {
        guard += 1;
        let t = rng.weighted(&weights.iter().map(|(n, w)| (*n, *w)).collect::<Vec<_>>());
        let g = template(t, &mut rng);
        let mut p = Puzzle { reagents: g.reagents, products: g.products, output_scale: 1, category: Some(g.category.into()), title: Some(g.title.clone()), ..Default::default() };
        let an = analyze_puzzle(&p);
        if !an.supported { continue; }
        let sig = serde_json::to_string(&(&p.reagents, &p.products)).unwrap();
        if list.iter().any(|q| q.1 == sig) { continue; }
        let cap = 2.max((count + 7) / 8);
        if list.iter().filter(|q| q.0.title == p.title).count() >= cap { continue; }
        let needs: usize = an.needs.iter().filter(|&&x| x).count();
        p.difficulty = Some((p.products.iter().map(|m| m.atoms.len() + m.bonds.len()).sum::<usize>() + needs * 2 + p.reagents.len()) as f64);
        list.push((p, sig));
    }
    let mut v: Vec<Puzzle> = list.into_iter().map(|x| x.0).collect();
    v.sort_by(|a, b| a.difficulty.partial_cmp(&b.difficulty).unwrap()); // stable, like Array.prototype.sort
    for (i, p) in v.iter_mut().enumerate() {
        p.id = format!("g{seed}-{}", i + 1);
        p.file_id = Some(format!("OPUSLAB_{seed}_{}", i + 1));
        p.name = format!("{:02} · {}", i + 1, p.title.clone().unwrap_or_default());
    }
    v
}

// ---------------------------------------------------------------- the rich mix
// Everything the leaderboard has, in about the same amounts: polymers, triplex bonds, quintessence, life and death,
// metals, several products, multi-atom reagents, part limits and products up to 30 atoms. `generate_puzzles` stays as it
// is, because the frozen test depends on it.

/// The commonest part masks on the leaderboard.
const PART_MASKS: [u64; 5] = [130029327, 130045711, 130078479, 130037519, 398472975];

/// The reagents an atom of this element can come from.
fn sources(el: u8, rng: &mut Rng) -> Vec<u8> {
    match el {
        SALT => if rng.chance(0.5) { vec![SALT] } else { vec![pick_el(rng, &CARDINALS)] },
        AIR | EARTH | FIRE | WATER => if rng.chance(0.85) { vec![el] } else { vec![SALT, el] },
        VITAE | MORS => if rng.chance(0.7) { vec![SALT] } else { vec![el] },
        QUINT => if rng.chance(0.6) { CARDINALS.to_vec() } else { vec![QUINT] },
        GOLD | SILVER | COPPER | IRON | TIN => if rng.chance(0.5) { vec![el] } else { vec![QS, el + 1] },
        _ => vec![el],
    }
}

fn palette(rng: &mut Rng) -> Vec<u8> {
    let mut v: Vec<u8> = match rng.weighted(&[(0usize, 5.0), (1, 3.0), (2, 2.0), (3, 1.5), (4, 2.0)]) {
        0 => with_salt(),
        1 => vec![GOLD, SILVER, COPPER, IRON, TIN, LEAD],
        2 => vec![VITAE, MORS, SALT, VITAE, MORS],
        3 => vec![QUINT, AIR, EARTH, FIRE, WATER, SALT],
        _ => vec![SALT, AIR, EARTH, FIRE, WATER, QS, GOLD, SILVER, COPPER, IRON, TIN, LEAD, VITAE, MORS, QUINT],
    };
    rng.shuffle(&mut v);
    let k = rng.weighted(&[(1usize, 2.0), (2, 4.0), (3, 3.0), (4, 1.5)]).min(v.len());
    v.truncate(k);
    v
}

/// One monomer along +u, closed by a REPEAT atom, as on the leaderboard.
fn polymer(rng: &mut Rng, pal: &[u8]) -> Molecule {
    let w = rng.weighted(&[(2i32, 3.0), (3, 3.0), (4, 2.0)]);
    let mut cells: Vec<(i32, i32)> = (0..w).map(|u| (u, 0)).collect();
    let mut bonds: Vec<(usize, usize)> = (1..w as usize).map(|i| (i - 1, i)).collect();
    for u in 0..w {
        if !rng.chance(0.5) { continue; }
        cells.push((u, if rng.chance(0.5) { 1 } else { -1 }));
        bonds.push((u as usize, cells.len() - 1));
    }
    let mut els: Vec<u8> = cells.iter().map(|_| pick_el(rng, pal)).collect();
    cells.push((w, 0)); els.push(REPEAT);
    bonds.push(((w - 1) as usize, cells.len() - 1));
    make_mol(&cells, &els, &bonds)
}

/// A molecule of `n` atoms; touching fire atoms get triplex bonds when asked.
fn rich_mol(rng: &mut Rng, n: usize, pal: &[u8], triplex: bool) -> Molecule {
    let extra = 0.1 + 0.5 * rng.next_f64();
    let shape = random_shape(rng, n, extra);
    let mut els: Vec<u8> = shape.cells.iter().map(|_| pick_el(rng, pal)).collect();
    if triplex && !shape.bonds.is_empty() {
        for _ in 0..(1 + n / 5) { let b = shape.bonds[rng.int(shape.bonds.len())]; els[b.0] = FIRE; els[b.1] = FIRE; }
    }
    let mut m = make_mol(&shape.cells, &els, &shape.bonds);
    if triplex { for b in &mut m.bonds { if els[b.i] == FIRE && els[b.j] == FIRE { b.triplex = true; b.colors = 7; } } }
    m
}

/// The atoms of a connected piece of `m`, of about `k` atoms.
fn fragment(m: &Molecule, k: usize, rng: &mut Rng) -> Vec<usize> {
    let mut got = vec![rng.int(m.atoms.len())];
    while got.len() < k {
        let next: Vec<usize> = m.bonds.iter().filter_map(|b| {
            if got.contains(&b.i) && !got.contains(&b.j) { Some(b.j) } else if got.contains(&b.j) && !got.contains(&b.i) { Some(b.i) } else { None }
        }).filter(|&i| m.atoms[i].el != REPEAT).collect();
        if next.is_empty() { break; }
        got.push(next[rng.int(next.len())]);
    }
    got
}

fn rich_puzzle(rng: &mut Rng) -> Puzzle {
    let pal = palette(rng);
    let is_polymer = rng.chance(0.18);
    let n_products = if is_polymer { 1 } else { rng.weighted(&[(1usize, 171.0), (2, 39.0), (3, 8.0), (4, 6.0)]) };
    let total = rng.weighted(&[(2usize, 2.0), (3, 3.0), (4, 4.0), (5, 4.0), (6, 5.0), (7, 5.0), (8, 5.0), (10, 5.0), (12, 4.0), (15, 3.0), (19, 2.0), (24, 1.0), (30, 0.5)]);
    let triplex = !is_polymer && rng.chance(0.1);
    let products: Vec<Molecule> = if is_polymer { vec![polymer(rng, &pal)] } else {
        (0..n_products).map(|_| { let n = (total / n_products).max(1); let n = n + rng.int(n.div_ceil(2) + 1); rich_mol(rng, n, &pal, triplex) }).collect()
    };
    let mut reagents: Vec<Molecule> = vec![];
    let mut covered: Vec<(usize, usize)> = vec![];
    // half of the leaderboard's puzzles start from a piece of the product
    let m = &products[0];
    if m.atoms.len() > 2 && rng.chance(0.55) {
        let k = 2 + rng.int((m.atoms.len() - 1).min(7));
        let ids = fragment(m, k, rng);
        if ids.len() > 1 {
            let at = |i: usize| ids.iter().position(|&x| x == i);
            let bonds: Vec<Bond> = m.bonds.iter().filter_map(|b| Some(Bond { i: at(b.i)?, j: at(b.j)?, triplex: b.triplex, colors: b.colors })).collect();
            reagents.push(normalize_mol(&Molecule { atoms: ids.iter().map(|&i| m.atoms[i].clone()).collect(), bonds, open: vec![] }));
            covered.extend(ids.iter().map(|&i| (0, i)));
        }
    }
    let mut singles: Vec<u8> = vec![];
    for (j, m) in products.iter().enumerate() {
        for (i, a) in m.atoms.iter().enumerate() {
            if a.el == REPEAT || covered.contains(&(j, i)) || singles.contains(&a.el) { continue; }
            singles.push(a.el);
        }
    }
    let mut from: Vec<u8> = vec![];
    for e in singles { for s in sources(e, rng) { if !from.contains(&s) { from.push(s); } } }
    reagents.extend(from.into_iter().map(single));
    let (title, category) = if is_polymer { ("Polymer", "polymer") } else if triplex { ("Triplex", "triplex") } else { ("Rich", "rich") };
    let atoms: usize = products.iter().map(|m| m.atoms.len()).sum();
    Puzzle {
        reagents, products, output_scale: if rng.chance(0.04) { 2 + rng.int(3) as u32 } else { 1 },
        parts_available: if rng.chance(0.3) { Some(PART_MASKS[rng.int(PART_MASKS.len())] as f64) } else { None },
        unsupported_feature: if is_polymer { Some("polymer (repeating) outputs are not simulated".into()) } else { None },
        category: Some(category.into()), title: Some(format!("{title} {atoms}")), ..Default::default()
    }
}

/// Puzzles with a recipe and the parts it needs, ids `r<seed>-<n>`.
pub fn generate_rich(seed: u32, count: usize) -> Vec<Puzzle> {
    let mut rng = Rng::new(seed ^ 0x51ed);
    let mut list: Vec<(Puzzle, String)> = vec![];
    let mut guard = 0;
    while list.len() < count && guard < count * 200 {
        guard += 1;
        let mut p = rich_puzzle(&mut rng);
        if p.reagents.len() > 5 { continue; }
        let an = crate::solvers::pipeline::analysis(&p);
        if !an.supported || (0..N_GLYPHS).any(|g| an.needs[g] && !an.allowed_glyph[g]) { continue; }
        let sig = serde_json::to_string(&(&p.reagents, &p.products)).unwrap();
        if list.iter().any(|q| q.1 == sig) { continue; }
        let needs = an.needs.iter().filter(|&&x| x).count();
        p.difficulty = Some((p.products.iter().map(|m| m.atoms.len() + m.bonds.len()).sum::<usize>() + needs * 2 + p.reagents.len()) as f64);
        list.push((p, sig));
    }
    let mut v: Vec<Puzzle> = list.into_iter().map(|x| x.0).collect();
    v.sort_by(|a, b| a.difficulty.partial_cmp(&b.difficulty).unwrap());
    for (i, p) in v.iter_mut().enumerate() {
        p.id = format!("r{seed}-{}", i + 1);
        p.file_id = Some(format!("OPUSLAB_R{seed}_{}", i + 1));
        p.name = format!("{:02} · {}", i + 1, p.title.clone().unwrap_or_default());
    }
    v
}
