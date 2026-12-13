//! Shared features for the offline factory dataset and the native runner.
//! No puzzle IDs, solution tapes or simulator outcomes enter the features.
use super::*;
pub fn chemistry(p: &Puzzle, an: &Analysis) -> Vec<f32> {
    let mut x = vec![];
    for side in [&p.reagents, &p.products] {
        x.extend(
            [
                side.len(),
                side.iter().map(|m| m.atoms.len()).sum(),
                side.iter().map(|m| m.atoms.len()).max().unwrap_or(0),
                side.iter().map(|m| m.bonds.len()).sum(),
                side.iter()
                    .filter(|m| m.bonds.len() >= m.atoms.len())
                    .count(),
            ]
            .map(|v| v as f32),
        );
    }
    x.extend(an.needs.iter().map(|&v| v as u8 as f32));
    x
}
pub fn geometry(sol: &Solution, first: usize) -> Vec<f32> {
    let out = &sol.outputs[first];
    let dist = |u: i32, v: i32| crate::geom::hex_dist(u - out.u, v - out.v) as f32;
    let mut x = vec![
        sol.arms.len() as f32,
        sol.glyphs.len() as f32,
        sol.arms
            .iter()
            .filter_map(|a| a.track.as_ref())
            .map(|t| t.hexes.len())
            .sum::<usize>() as f32,
        out.idx as f32,
    ];
    for d in [
        sol.inputs
            .iter()
            .map(|i| dist(i.u, i.v))
            .collect::<Vec<_>>(),
        sol.glyphs.iter().map(|g| dist(g.u, g.v)).collect(),
        sol.arms.iter().map(|a| dist(a.u, a.v)).collect(),
    ] {
        x.push(d.iter().sum::<f32>() / d.len().max(1) as f32);
        x.push(d.into_iter().fold(0., f32::max));
    }
    for i in 0..6 {
        x.push((out.rot.rem_euclid(6) == i) as u8 as f32);
    }
    x
}
#[derive(Deserialize)]
struct Net {
    w: Vec<Vec<f32>>,
    b: Vec<f32>,
    v: Vec<f32>,
    c: f32,
}
impl Net {
    fn predict(&self, x: &[f32]) -> f32 {
        self.w
            .iter()
            .zip(&self.b)
            .zip(&self.v)
            .fold(self.c, |sum, ((row, b), v)| {
                debug_assert_eq!(row.len(), x.len());
                sum + v * (row.iter().zip(x).fold(*b, |a, (w, x)| a + w * x)).tanh()
            })
    }
}
#[derive(Deserialize)]
struct Policy {
    route: Net,
    layout: Net,
}
fn model() -> &'static Policy {
    static POLICY: std::sync::OnceLock<Policy> = std::sync::OnceLock::new();
    POLICY.get_or_init(|| {
        serde_json::from_str(include_str!("factory.json")).expect("embedded factory model")
    })
}
pub fn rank(p: &Puzzle, an: &Analysis, x: &[f32]) -> f32 {
    let mut input = chemistry(p, an);
    input.extend_from_slice(x);
    model().layout.predict(&input)
}
pub fn compact(p: &Puzzle, an: &Analysis) -> f32 {
    model().route.predict(&chemistry(p, an)).clamp(0., 1.)
}
