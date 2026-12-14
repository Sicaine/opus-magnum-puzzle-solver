//! Small contextual ranker. Score each completed proposal before updating
//! its weights. Compare with a running base rate on exactly the same stream.
use super::*;
use serde_json::{json, Value};

const N: usize = 22;
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Ranker {
    weights: [f64; N],
    squared: [f64; N],
    samples: u64,
    hits: u64,
    loss: f64,
    baseline: f64,
    curve: std::collections::VecDeque<(u64, f64, f64)>,
}

fn features(p: &Puzzle, x: &Pattern) -> [f64; N] {
    let size = p.products.iter().map(|m| m.atoms.len()).sum::<usize>();
    let bonds = p.products.iter().map(|m| m.bonds.len()).sum::<usize>();
    let assembly = (bonds > 0) as u8 as f64;
    let many = (p.products.len() > 1) as u8 as f64;
    let inputs = (p.reagents.len() > 1) as u8 as f64;
    let paired = x.moves.contains('|') as u8 as f64;
    let station = x.station.is_some() as u8 as f64;
    let pivot = (station == 0. && x.moves.contains(['q', 'e'])) as u8 as f64;
    let special = (station == 0. && x.moves.contains(['w', 's', 'g', 't'])) as u8 as f64;
    let len = (x.moves.len().min(16) as f64) / 16.;
    let cargo = x.cargo.min(12) as f64 / 12.;
    let width = size.min(12) as f64 / 12.;
    let same = (x.cargo == size) as u8 as f64;
    [
        1.,
        assembly,
        many,
        inputs,
        width,
        paired,
        station,
        pivot,
        special,
        len,
        cargo,
        same,
        assembly * paired,
        assembly * pivot,
        assembly * station,
        many * station,
        inputs * paired,
        width * len,
        width * cargo,
        width * special,
        (x.lineage.generation > 0) as u8 as f64,
        ((x.wins + 1) as f64 / (x.attempts + 2) as f64).min(1.),
    ]
}
impl Ranker {
    fn infer(&self, f: &[f64; N]) -> f64 {
        let z = self.weights.iter().zip(f).map(|(w, x)| w * x).sum::<f64>() - 2.2;
        1. / (1. + (-z.clamp(-20., 20.)).exp())
    }
    pub(super) fn ready(&self) -> bool {
        self.samples >= 32 && self.hits >= 2 && self.loss < self.baseline
    }
    pub(super) fn score(&self, p: &Puzzle, x: &Pattern) -> f64 {
        self.infer(&features(p, x))
    }
    pub(super) fn feedback(&mut self, p: &Puzzle, x: &Pattern, win: bool) {
        if p.id == x.source || p.id.starts_with("seed:") {
            return;
        }
        let f = features(p, x);
        let prediction = self.infer(&f);
        let base = (self.hits + 1) as f64 / (self.samples + 10) as f64;
        let y = win as u8 as f64;
        self.samples += 1;
        self.hits += win as u64;
        let alpha = 1. / self.samples.min(256) as f64;
        self.loss += alpha * ((prediction - y).powi(2) - self.loss);
        self.baseline += alpha * ((base - y).powi(2) - self.baseline);
        for (i, v) in f.iter().enumerate() {
            let grad = (prediction - y) * v;
            self.squared[i] += grad * grad;
            self.weights[i] -= 0.16 * grad / (1. + self.squared[i]).sqrt();
        }
        if self.samples % 16 == 0 {
            self.curve
                .push_back((self.samples, self.loss, self.baseline));
            if self.curve.len() > 96 {
                self.curve.pop_front();
            }
        }
    }
    pub(super) fn status(&self) -> Value {
        json!({"samples":self.samples,"hits":self.hits,"loss":self.loss,
            "baseline":self.baseline,"active":self.ready(),"curve":self.curve})
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn learns_context_before_guiding_selection() {
        let mut r = Ranker::default();
        let mut p = Puzzle {
            id: "p".into(),
            ..Default::default()
        };
        let mut x = Pattern {
            moves: "a".into(),
            source: "other".into(),
            name: "".into(),
            cargo: 1,
            runner: "test".into(),
            attempts: 0,
            wins: 0,
            station: None,
            lineage: Default::default(),
        };
        assert!(!r.ready());
        for _ in 0..128 {
            x.moves = "a".into();
            r.feedback(&p, &x, true);
            x.moves = "aq|1|d".into();
            r.feedback(&p, &x, false);
        }
        assert!(r.ready());
        let low = r.score(&p, &x);
        x.moves = "a".into();
        assert!(r.score(&p, &x) > low);
        p.id = "seed:excluded".into();
        r.feedback(&p, &x, true);
        assert_eq!(r.samples, 256);
        let restored: Ranker = serde_json::from_slice(&serde_json::to_vec(&r).unwrap()).unwrap();
        assert_eq!(restored.samples, r.samples);
        assert_eq!(restored.curve.len(), 16);
    }
}
