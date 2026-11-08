//! Opus Magnum `.puzzle` reader and `.solution` writer (formats as in omsim's parse.c / decode.c).

use crate::chem::*;
use crate::sim::{expand_tape, Score, Solution};

struct Reader<'a> { b: &'a [u8], p: usize }
impl<'a> Reader<'a> {
    fn u8(&mut self) -> Result<u8, String> { let v = *self.b.get(self.p).ok_or("unexpected end of file")?; self.p += 1; Ok(v) }
    fn i8(&mut self) -> Result<i32, String> { Ok(self.u8()? as i8 as i32) }
    fn u32(&mut self) -> Result<u32, String> {
        if self.p + 4 > self.b.len() { return Err("unexpected end of file".into()); }
        let v = u32::from_le_bytes(self.b[self.p..self.p + 4].try_into().unwrap()); self.p += 4; Ok(v)
    }
    fn u64(&mut self) -> Result<u64, String> { let lo = self.u32()? as u64; let hi = self.u32()? as u64; Ok(hi << 32 | lo) }
    fn str(&mut self) -> Result<String, String> {
        let (mut len, mut shift) = (0usize, 0);
        loop { let b = self.u8()?; len |= ((b & 0x7f) as usize) << shift; shift += 7; if b & 0x80 == 0 { break; } }
        let end = (self.p + len).min(self.b.len());
        let s = String::from_utf8_lossy(&self.b[self.p..end]).into_owned(); self.p = end; Ok(s)
    }
}

/// The inverse of `parse_puzzle`, so that omsim can check machines for generated puzzles.
pub fn write_puzzle(p: &Puzzle) -> Vec<u8> {
    fn mol(o: &mut Vec<u8>, m: &Molecule) {
        o.extend((m.atoms.len() as u32).to_le_bytes());
        for a in &m.atoms { o.extend([a.el, a.u as i8 as u8, a.v as i8 as u8]); }
        o.extend((m.bonds.len() as u32).to_le_bytes());
        for b in &m.bonds {
            // the file orders the colours red, black, yellow; the simulator red, yellow, black
            let t = if b.triplex { (b.colors & 1) << 1 | (b.colors >> 2 & 1) << 2 | (b.colors >> 1 & 1) << 3 } else { 1 };
            let (x, y) = (&m.atoms[b.i], &m.atoms[b.j]);
            o.extend([t, x.u as i8 as u8, x.v as i8 as u8, y.u as i8 as u8, y.v as i8 as u8]);
        }
    }
    let mut o = 3u32.to_le_bytes().to_vec();
    let name = p.file_id.as_deref().unwrap_or(&p.id);
    o.push(name.len() as u8); o.extend(name.as_bytes());
    o.extend(0u64.to_le_bytes());
    o.extend(p.parts_available.map_or(u64::MAX >> 32, |b| b as u64).to_le_bytes());
    o.extend((p.reagents.len() as u32).to_le_bytes());
    for m in &p.reagents { mol(&mut o, m); }
    o.extend((p.products.len() as u32).to_le_bytes());
    for m in &p.products { mol(&mut o, m); }
    o.extend(p.output_scale.to_le_bytes());
    o.push(p.production as u8);
    o
}

pub fn parse_puzzle(bytes: &[u8], file_id: &str) -> Result<Puzzle, String> {
    let mut r = Reader { b: bytes, p: 0 };
    if r.u32()? != 3 { return Err("not an Opus Magnum .puzzle file (version ≠ 3)".into()); }
    let mut p = Puzzle { id: format!("file:{file_id}"), file_id: Some(file_id.to_string()), output_scale: 1, ..Default::default() };
    p.name = r.str()?;
    r.u64()?;
    p.parts_available = Some(r.u64()? as f64);
    let mut unsupported: Option<String> = None;
    let mut mol = |r: &mut Reader| -> Result<Molecule, String> {
        let mut m = Molecule::default();
        for _ in 0..r.u32()? {
            let el = r.u8()?; let u = r.i8()?; let v = r.i8()?;
            if el == REPEAT || el > 16 || el < 1 { unsupported.get_or_insert("polymer (repeating) outputs are not simulated".into()); }
            m.atoms.push(MolAtom { el, u, v });
        }
        for _ in 0..r.u32()? {
            let t = r.u8()?; let (fu, fv, tu, tv) = (r.i8()?, r.i8()?, r.i8()?, r.i8()?);
            let a = m.atoms.iter().position(|x| x.u == fu && x.v == fv);
            let b = m.atoms.iter().position(|x| x.u == tu && x.v == tv);
            // the file orders the colours red, black, yellow; the simulator red, yellow, black
            let colors = (t >> 1 & 1) | (t >> 3 & 1) << 1 | (t >> 2 & 1) << 2;
            let dir = crate::geom::dir_of(tu - fu, tv - fv);
            match (a, b, dir) {
                (Some(a), Some(b), Some(_)) => {
                    if t & 1 != 0 { m.bonds.push(Bond { i: a, j: b, triplex: false, colors: 0 }); }
                    if t & 14 != 0 { m.bonds.push(Bond { i: a, j: b, triplex: true, colors }); }
                }
                (Some(a), None, Some(d)) => m.open.push((a, d as u8, t & 1 != 0, colors)),
                (None, Some(b), Some(d)) => m.open.push((b, ((d + 3) % 6) as u8, t & 1 != 0, colors)),
                _ => { unsupported.get_or_insert("unusual bonds".into()); }
            }
        }
        Ok(m)
    };
    for _ in 0..r.u32()? { p.reagents.push(mol(&mut r)?); }
    for _ in 0..r.u32()? { p.products.push(mol(&mut r)?); }
    p.output_scale = r.u32()?.max(1);
    p.production = r.u8()? != 0;
    if p.production { unsupported = Some("production puzzles are not simulated".into()); }
    p.unsupported_feature = unsupported;
    p.category = Some("imported".into());
    Ok(p)
}

pub fn write_solution(p: &Puzzle, sol: &Solution, name: &str, score: Option<&Score>) -> Vec<u8> {
    let mut b: Vec<u8> = vec![];
    let u32w = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());
    let strw = |b: &mut Vec<u8>, s: &str| {
        let mut n = s.len();
        loop { let mut x = (n & 0x7f) as u8; n >>= 7; if n > 0 { x |= 0x80; } b.push(x); if n == 0 { break; } }
        b.extend_from_slice(s.as_bytes());
    };
    let file_instr = |c: u8| match c { b'B' => b'B', b'o' => b'O', b'd' => b'R', b'a' => b'r', b'w' => b'E', b's' => b'e', b'f' => b'G', b'r' => b'g', b'e' => b'P', b'q' => b'p', b'g' => b'A', b't' => b'a', _ => b'O' };
    u32w(&mut b, 7);
    strw(&mut b, p.file_id.as_deref().unwrap_or(&p.id));
    strw(&mut b, name);
    match score {
        Some(s) => { for (i, v) in [s.cycles, s.cost, s.area, s.instr].iter().enumerate() { if i == 0 { u32w(&mut b, 4); } u32w(&mut b, i as u32); u32w(&mut b, *v); } }
        None => u32w(&mut b, 0),
    }
    struct P { name: String, u: i32, v: i32, size: u32, rot: i32, io: u32, instr: Vec<(i32, u8)>, track: Option<Vec<(i32, i32)>>, arm: u32 }
    let mut parts: Vec<P> = vec![];
    for (i, a) in sol.arms.iter().enumerate() {
        let (tape, lead) = expand_tape(a);
        let instr = tape.iter().enumerate().filter(|(_, &c)| c != b'O').map(|(j, &c)| (a.start + lead + j as i32, file_instr(c))).collect();
        parts.push(P { name: a.kind.name().into(), u: a.u, v: a.v, size: a.len as u32, rot: a.rot, io: 0, instr, track: None, arm: i as u32 });
        // two arms on one track share one track part
        if let Some(t) = a.track.as_ref().filter(|t| !sol.arms[..i].iter().any(|b| b.track.as_ref().map_or(false, |bt| bt.hexes == t.hexes))) {
            let (u0, v0) = t.hexes[0];
            parts.push(P { name: "track".into(), u: u0, v: v0, size: 1, rot: 0, io: 0, instr: vec![], track: Some(t.hexes.iter().map(|&(u, v)| (u - u0, v - v0)).collect()), arm: 0 });
        }
    }
    for g in &sol.glyphs { parts.push(P { name: g.kind.file_name().into(), u: g.u, v: g.v, size: 1, rot: g.rot, io: 0, instr: vec![], track: None, arm: 0 }); }
    for x in &sol.inputs { parts.push(P { name: "input".into(), u: x.u, v: x.v, size: 1, rot: x.rot, io: x.idx as u32, instr: vec![], track: None, arm: 0 }); }
    for x in &sol.outputs { parts.push(P { name: if p.products[x.idx].atoms.iter().any(|a| a.el == REPEAT) { "out-rep" } else { "out-std" }.into(), u: x.u, v: x.v, size: 1, rot: x.rot, io: x.idx as u32, instr: vec![], track: None, arm: 0 }); }
    u32w(&mut b, parts.len() as u32);
    for q in parts {
        strw(&mut b, &q.name); b.push(1);
        u32w(&mut b, q.u as u32); u32w(&mut b, q.v as u32); u32w(&mut b, q.size); u32w(&mut b, q.rot as u32); u32w(&mut b, q.io);
        u32w(&mut b, q.instr.len() as u32);
        for (idx, ch) in q.instr { u32w(&mut b, idx as u32); b.push(ch); }
        if let Some(t) = q.track { u32w(&mut b, t.len() as u32); for (u, v) in t { u32w(&mut b, u as u32); u32w(&mut b, v as u32); } }
        u32w(&mut b, q.arm);
    }
    b
}

// ---------------------------------------------------------------- .solution reader
/// A raw part of a `.solution` file (omsim's `solution_part`).
#[derive(Clone, Debug)]
pub struct RawPart { pub name: String, pub u: i32, pub v: i32, pub size: i32, pub rot: i32, pub io: usize, pub instr: Vec<(i32, u8)>, pub track: Vec<(i32, i32)>, pub arm_number: u32 }
#[derive(Clone, Debug)]
pub struct SolutionFile { pub puzzle: String, pub name: String, pub score: Option<(u32, u32, u32, u32)>, pub parts: Vec<RawPart> }

pub fn parse_solution(bytes: &[u8]) -> Result<SolutionFile, String> {
    let mut r = Reader { b: bytes, p: 0 };
    if r.u32()? != 7 { return Err("not a version-7 .solution file".into()); }
    let puzzle = r.str()?; let name = r.str()?;
    let score = if r.u32()? != 0 {
        let (_, c, _, g, _, a, _, i) = (r.u32()?, r.u32()?, r.u32()?, r.u32()?, r.u32()?, r.u32()?, r.u32()?, r.u32()?);
        Some((c, g, a, i))
    } else { None };
    let n = r.u32()?;
    if n > 9999 { return Err("too many parts".into()); }
    let mut parts = vec![];
    for _ in 0..n {
        let name = r.str()?;
        if r.u8()? != 1 { return Err("bad part header".into()); }
        let u = r.u32()? as i32; let v = r.u32()? as i32; let size = r.u32()? as i32; let rot = r.u32()? as i32; let io = r.u32()? as usize;
        let ni = r.u32()?;
        if ni > 99999 { return Err("too many instructions".into()); }
        let mut instr = vec![];
        for _ in 0..ni { let idx = r.u32()? as i32; let c = r.u8()?; instr.push((idx, c)); }
        let mut track = vec![];
        if name == "track" { let nt = r.u32()?; for _ in 0..nt { track.push((r.u32()? as i32, r.u32()? as i32)); } }
        let arm_number = r.u32()?;
        if name == "pipe" { r.u32()?; let nc = r.u32()?; for _ in 0..nc { r.u32()?; r.u32()?; } }
        parts.push(RawPart { name, u, v, size, rot, io, instr, track, arm_number });
    }
    Ok(SolutionFile { puzzle, name, score, parts })
}

/// Track geometry as omsim builds it: per hex, the motion for "+" and "-" (zero at an open end).
struct TrackMap { plus: rustc_hash::FxHashMap<(i32, i32), (i32, i32)>, minus: rustc_hash::FxHashMap<(i32, i32), (i32, i32)> }
fn track_map(tracks: &[Vec<(i32, i32)>]) -> TrackMap {
    let mut plus = rustc_hash::FxHashMap::default(); let mut minus = rustc_hash::FxHashMap::default();
    for h in tracks {
        let n = h.len();
        let looped = n > 2 && crate::geom::hex_dist(h[0].0 - h[n - 1].0, h[0].1 - h[n - 1].1) == 1;
        for j in 0..n {
            let nx = if j + 1 < n { Some(h[j + 1]) } else if looped { Some(h[0]) } else { None };
            let pv = if j > 0 { Some(h[j - 1]) } else if looped { Some(h[n - 1]) } else { None };
            plus.insert(h[j], nx.map_or((0, 0), |x| (x.0 - h[j].0, x.1 - h[j].1)));
            minus.insert(h[j], pv.map_or((0, 0), |x| (x.0 - h[j].0, x.1 - h[j].1)));
        }
    }
    TrackMap { plus, minus }
}

/// Decode one arm's instructions into a fully expanded tape exactly like omsim's decode.c
/// (reset 'X' and repeat 'C' included). Returns (tape with b'O' for blanks, start index).
fn decode_tape(part: &RawPart, tm: &TrackMap) -> Result<(Vec<u8>, i32), String> {
    let mut ins = part.instr.clone();
    ins.sort_by_key(|x| x.0);
    let min_tape = ins[0].0; let max_tape = ins[ins.len() - 1].0;
    let mut tape_length = (max_tape - min_tape + 1) as usize;
    let mut tape = vec![0u8; tape_length * 2 + 16];
    let set = |tape: &mut Vec<u8>, n: usize, c: u8| -> Result<(), String> {
        if n >= tape.len() { tape.resize(n + 16, 0); }
        if tape[n] != 0 { return Err("reset/repeat overlaps another instruction".into()); }
        tape[n] = c; Ok(())
    };
    let (mut last_end, mut last_repeat, mut reset_from) = (0i32, 0i32, 0i32);
    let mut j = 0;
    while j < ins.len() {
        let (idx, c) = ins[j];
        if j > 0 && idx == ins[j - 1].0 { return Err("two instructions at the same index".into()); }
        let mut n = idx - min_tape;
        match c {
            b'C' => {
                if last_repeat < -min_tape { last_repeat = -min_tape; }
                while j < ins.len() && ins[j].1 == b'C' {
                    let at = ins[j].0 - min_tape;
                    if last_end > at { return Err("repeat overlaps a reset".into()); }
                    if last_end > last_repeat {
                        let seg: Vec<u8> = tape[last_repeat as usize..last_end as usize].to_vec();
                        let end = at as usize + seg.len();
                        if end > tape.len() { tape.resize(end + 16, 0); }
                        tape[at as usize..end].copy_from_slice(&seg);
                        if end > tape_length { tape_length = end; }
                    }
                    j += 1;
                }
                if j < ins.len() { last_repeat = ins[j].0 - min_tape; reset_from = last_repeat; }
                continue;
            }
            b'X' => {
                let pos = (part.u, part.v);
                let mut track = pos;
                let (mut track_steps, mut track_looping, mut rotation, mut piston, mut grab) = (0i32, 0i32, 0i32, part.size, false);
                for k in reset_from.max(0)..n {
                    let mut motion = (0, 0);
                    match tape[k as usize] {
                        b'a' => rotation += 1, b'd' => rotation -= 1,
                        b'w' => if piston < 3 { piston += 1 }, b's' => if piston > 1 { piston -= 1 },
                        b'g' => if let Some(&m) = tm.plus.get(&track) { motion = m; if m != (0, 0) { track_steps += 1; } },
                        b't' => if let Some(&m) = tm.minus.get(&track) { motion = m; if m != (0, 0) { track_steps -= 1; } },
                        b'f' => grab = true, b'r' => grab = false,
                        _ => {}
                    }
                    track = (track.0 + motion.0, track.1 + motion.1);
                    if track == pos { track_looping += track_steps; track_steps = 0; }
                }
                let mut n2 = n as usize;
                if grab { set(&mut tape, n2, b'r')?; n2 += 1; }
                while piston > part.size { set(&mut tape, n2, b's')?; n2 += 1; piston -= 1; }
                while rotation > 3 { rotation -= 6; }
                while rotation < -3 { rotation += 6; }
                while rotation > 0 { set(&mut tape, n2, b'd')?; n2 += 1; rotation -= 1; }
                while rotation < 0 { set(&mut tape, n2, b'a')?; n2 += 1; rotation += 1; }
                if track_steps != 0 {
                    let mut depth = track_steps; let mut dir = 1; let mut fwd = &tm.plus;
                    if depth < 0 { depth = -depth; dir = -1; fwd = &tm.minus; }
                    if track_steps * (track_steps + track_looping) < 0 { depth += 1; }
                    let mut p = track;
                    for i in 0..depth {
                        if p == pos { track_steps = -i * dir; break; }
                        let Some(m) = fwd.get(&p) else { break };
                        p = (p.0 + m.0, p.1 + m.1);
                    }
                }
                while track_steps > 0 { set(&mut tape, n2, b't')?; n2 += 1; track_steps -= 1; }
                while track_steps < 0 { set(&mut tape, n2, b'g')?; n2 += 1; track_steps += 1; }
                while piston < part.size { set(&mut tape, n2, b'w')?; n2 += 1; piston += 1; }
                if n2 as i32 == idx - min_tape { set(&mut tape, n2, b' ')?; n2 += 1; }
                n = n2 as i32;
                reset_from = n;
                if n as usize > tape_length { tape_length = n as usize; }
                last_end = n;
            }
            b'B' => { set(&mut tape, n as usize, b'B')?; last_end = n + 1; }
            _ => {
                let d = match c { b'R' => b'd', b'r' => b'a', b'E' => b'w', b'e' => b's', b'G' => b'f', b'g' => b'r', b'P' => b'e', b'p' => b'q', b'A' => b'g', b'a' => b't', b'O' => b' ', _ => return Err(format!("unknown instruction {}", c as char)) };
                set(&mut tape, n as usize, d)?;
                last_end = n + 1;
            }
        }
        j += 1;
    }
    tape.truncate(tape_length);
    // an explicit no-op at either end still counts toward the shared period, so it stays: 'o' is a blank nothing strips
    if tape.first() == Some(&b' ') { tape[0] = b'o'; }
    if tape.last() == Some(&b' ') { *tape.last_mut().unwrap() = b'o'; }
    Ok((tape.into_iter().map(|c| if c == 0 || c == b' ' { b'O' } else { c }).collect(), min_tape))
}

/// Convert a parsed `.solution` into a Solution for this simulator (tapes fully expanded).
/// Returns the solution and the file's instruction count.
pub fn to_solution(p: &Puzzle, f: &SolutionFile) -> Result<(Solution, u32), String> {
    use crate::sim::{ArmPart, GlyphPart, IoPart, Track};
    let tracks: Vec<Vec<(i32, i32)>> = f.parts.iter().filter(|x| x.name == "track").map(|x| x.track.iter().map(|&(du, dv)| (x.u + du, x.v + dv)).collect()).collect();
    let tm = track_map(&tracks);
    let mut sol = Solution::default();
    let mut instr = 0u32;
    for part in &f.parts {
        let n = part.name.as_str();
        if let Some(kind) = ArmType::from_name(n) {
            let track = tracks.iter().find(|t| t.contains(&(part.u, part.v))).map(|h| Track { hexes: h.clone() });
            let (mut tape, start) = if part.instr.is_empty() { (vec![], 0) } else { decode_tape(part, &tm)? };
            // explicit trailing no-ops still lengthen the tape (and so the period) in the game
            for c in tape.iter_mut().rev() { if *c == b'O' { *c = b' '; } else { break; } }
            instr += part.instr.iter().filter(|x| x.1 != b'O').count() as u32;
            sol.arms.push(ArmPart { kind, u: part.u, v: part.v, rot: part.rot, len: part.size.clamp(1, 3), start, tape: String::from_utf8(tape).unwrap(), track });
        } else if let Some(g) = crate::chem::ALL_GLYPHS.iter().find(|g| g.file_name() == n) {
            sol.glyphs.push(GlyphPart { kind: *g, u: part.u, v: part.v, rot: part.rot });
        } else if n == "input" {
            sol.inputs.push(IoPart { idx: part.io, u: part.u, v: part.v, rot: part.rot });
        } else if n == "out-std" || n == "out-rep" {
            sol.outputs.push(IoPart { idx: part.io, u: part.u, v: part.v, rot: part.rot });
        } else if n == "track" || n == "glyph-marker" { // the equilibrium glyph does nothing
        } else {
            return Err(format!("part {n} is not simulated"));
        }
    }
    sol.spare_track = tracks.iter().filter(|t| !sol.arms.iter().any(|a| t.contains(&(a.u, a.v)))).flatten().copied().collect();
    let _ = p;
    Ok((sol, instr))
}

/// Puzzles from the bundled leaderboard list (`src/leaderboard.json`: id, name, group, base64 file,
/// record …). Ids become `lb:<id>`; the raw JSON entry is returned alongside.
pub fn leaderboard_puzzles(json: &str) -> Vec<(Puzzle, serde_json::Value)> {
    use base64::Engine;
    let data: Vec<serde_json::Value> = serde_json::from_str(json).unwrap_or_default();
    let mut out = vec![];
    for x in data {
        let id = x["id"].as_str().unwrap_or_default().to_string();
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(x["file"].as_str().unwrap_or_default()) else { continue };
        let Ok(mut p) = parse_puzzle(&bytes, &id) else { continue };
        p.id = format!("lb:{id}");
        p.name = x["name"].as_str().unwrap_or(&id).to_string();
        p.category = x["group"].as_str().map(String::from);
        out.push((p, x));
    }
    out
}
