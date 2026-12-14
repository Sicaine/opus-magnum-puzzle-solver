//! Calendar buckets independent of the short UI event log and active population.
use super::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Default, Clone, Serialize, Deserialize)]
struct Gains {
    firsts: u64,
    improvements: u64,
    saved: u64,
}
impl Gains {
    fn add(&mut self, other: &Self) {
        self.firsts += other.firsts;
        self.improvements += other.improvements;
        self.saved += other.saved;
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
struct Bucket {
    trials: u64,
    discovered: u64,
    gains: BTreeMap<String, Gains>,
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub(super) struct Ledger {
    since: u64,
    hours: BTreeMap<u64, Bucket>,
    days: BTreeMap<u64, Bucket>,
}

pub(super) fn clock() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Ledger {
    fn each(&mut self, t: u64, mut update: impl FnMut(&mut Bucket)) {
        if self.since == 0 {
            self.since = t;
        }
        for (map, unit, n) in [(&mut self.hours, 3600, 24), (&mut self.days, 86400, 90)] {
            let at = t / unit;
            update(map.entry(at).or_default());
            while map.len() > n
                || map
                    .first_key_value()
                    .is_some_and(|(k, _)| *k + n as u64 <= at)
            {
                map.pop_first();
            }
        }
    }
    pub(super) fn discovery(&mut self) {
        self.each(clock(), |b| b.discovered += 1);
    }
    pub(super) fn attempts(&mut self, n: u64) {
        if n > 0 {
            self.each(clock(), |b| b.trials += n);
        }
    }
    pub(super) fn gain(&mut self, t: u64, key: &str, before: Option<u32>, after: u32) {
        self.each(t, |b| {
            let g = b.gains.entry(key.into()).or_default();
            if let Some(old) = before {
                g.improvements += 1;
                g.saved += u64::from(old - after);
            } else {
                g.firsts += 1;
            }
        });
    }
    fn window(&self, t: u64, unit: u64, n: u64) -> Value {
        let map = if unit == 3600 {
            &self.hours
        } else {
            &self.days
        };
        let mut totals: BTreeMap<&str, Gains> = BTreeMap::new();
        let mut series = vec![];
        let mut sum = Gains::default();
        let (mut trials, mut found) = (0, 0);
        for at in (t / unit).saturating_sub(n - 1)..=t / unit {
            let mut delta = Gains::default();
            let b = map.get(&at);
            if let Some(b) = b {
                trials += b.trials;
                found += b.discovered;
                for (id, g) in &b.gains {
                    delta.add(g);
                    totals.entry(id).or_default().add(g);
                }
            }
            sum.add(&delta);
            series.push(
                json!({"time":at*unit,"saved":delta.saved,"firsts":delta.firsts,
                "improvements":delta.improvements,"trials":b.map_or(0,|x|x.trials)}),
            );
        }
        let mut rows: Vec<_> = totals.into_iter().collect();
        rows.sort_by_key(|(_, g)| std::cmp::Reverse((g.saved, g.firsts, g.improvements)));
        let rows:Vec<_>=rows.into_iter().take(100).map(|(key,g)|json!({"key":key,"saved":g.saved,"firsts":g.firsts,"improvements":g.improvements})).collect();
        json!({"series":series,"rows":rows,"saved":sum.saved,"firsts":sum.firsts,
            "improvements":sum.improvements,"trials":trials,"found":found})
    }
}
impl Book {
    pub fn insights(&self) -> Value {
        let now = clock();
        let mut stations: Vec<_> = self
            .entries
            .iter()
            .filter(|e| e.station.is_some())
            .collect();
        stations.sort_by_key(|e| std::cmp::Reverse((e.wins, e.attempts)));
        let examples: Vec<_> = stations
            .iter()
            .take(24)
            .map(|x| {
                json!({"key":x.moves,"name":x.name,
            "title":x.title(),"trials":x.attempts,"wins":x.wins})
            })
            .collect();
        json!({"since":self.ledger.since,"now":now,"stations":stations.len(),"examples":examples,
            "predictor":self.predictor.status(),"count":self.len(),
            "hours":self.ledger.window(now,3600,24),
            "week":self.ledger.window(now,86400,7),
            "quarter":self.ledger.window(now,86400,90)})
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bucket_boundaries_and_retention() {
        let mut l = Ledger::default();
        let t = 20000 * 86400;
        l.gain(t - 90 * 86400, "expired", Some(500), 5);
        l.gain(t - 7 * 86400, "old", Some(45), 40);
        l.gain(t - 86400, "yesterday", Some(56), 40);
        for _ in 0..200 {
            l.gain(t, "a", Some(11), 10);
        }
        l.gain(t, "a", None, 70);
        let h = l.window(t, 3600, 24);
        assert_eq!(h["saved"], 200);
        assert_eq!(h["rows"][0]["firsts"], 1);
        assert_eq!(l.window(t, 86400, 7)["saved"], 216);
        let restored: Ledger = serde_json::from_slice(&serde_json::to_vec(&l).unwrap()).unwrap();
        assert_eq!(restored.window(t, 86400, 90)["saved"], 221);
        assert_eq!(restored.window(t + 90 * 86400, 86400, 90)["saved"], 0);
    }
}
