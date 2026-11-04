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
            match (a, b) {
                (Some(a), Some(b)) if crate::geom::hex_dist(tu - fu, tv - fv) == 1 => {
                    if t == 1 { m.bonds.push(Bond { i: a, j: b, triplex: false }); }
                    else if t == 14 { m.bonds.push(Bond { i: a, j: b, triplex: true }); }
                    else { unsupported.get_or_insert("partial or mixed triplex bonds are not simulated".into()); }
                }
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
    let file_instr = |c: u8| match c { b'd' => b'R', b'a' => b'r', b'w' => b'E', b's' => b'e', b'f' => b'G', b'r' => b'g', b'e' => b'P', b'q' => b'p', b'g' => b'A', b't' => b'a', _ => b'O' };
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
        if let Some(t) = &a.track {
            let (u0, v0) = t.hexes[0];
            parts.push(P { name: "track".into(), u: u0, v: v0, size: 1, rot: 0, io: 0, instr: vec![], track: Some(t.hexes.iter().map(|&(u, v)| (u - u0, v - v0)).collect()), arm: 0 });
        }
    }
    for g in &sol.glyphs { parts.push(P { name: g.kind.file_name().into(), u: g.u, v: g.v, size: 1, rot: g.rot, io: 0, instr: vec![], track: None, arm: 0 }); }
    for x in &sol.inputs { parts.push(P { name: "input".into(), u: x.u, v: x.v, size: 1, rot: x.rot, io: x.idx as u32, instr: vec![], track: None, arm: 0 }); }
    for x in &sol.outputs { parts.push(P { name: "out-std".into(), u: x.u, v: x.v, size: 1, rot: x.rot, io: x.idx as u32, instr: vec![], track: None, arm: 0 }); }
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
