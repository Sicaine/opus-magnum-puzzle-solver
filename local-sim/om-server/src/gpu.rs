//! Hardware monitor: GPUs through NVML (loaded at runtime, so machines without NVIDIA drivers just
//! report no GPUs) and CPU / RAM from /proc on Linux. Keeps 10 minutes of 1-second history.

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const HISTORY: usize = 600;

#[derive(Default)]
pub struct HwState { pub gpus: Vec<Value>, pub hist: Vec<(VecDeque<f64>, VecDeque<f64>)>, pub note: String, pub cpu_pct: f64, pub cpu_hist: VecDeque<f64>, pub ram: (f64, f64) }
pub struct HwMon { pub state: Mutex<HwState> }

impl HwMon {
    pub fn start() -> Arc<HwMon> {
        let mon = Arc::new(HwMon { state: Mutex::new(HwState::default()) });
        let m = mon.clone();
        std::thread::Builder::new().name("hwmon".into()).spawn(move || m.run()).ok();
        mon
    }
    fn run(&self) {
        let nvml = match nvml_wrapper::Nvml::init() {
            Ok(n) => Some(n),
            Err(e) => { self.state.lock().unwrap().note = format!("no NVIDIA GPU detected ({e})"); None }
        };
        let mut prev_cpu: Option<(u64, u64)> = None;
        loop {
            let mut list = vec![];
            if let Some(n) = &nvml {
                let count = n.device_count().unwrap_or(0);
                for i in 0..count {
                    let Ok(d) = n.device_by_index(i) else { continue };
                    let util = d.utilization_rates().map(|u| u.gpu as f64).unwrap_or(0.0);
                    let (mu, mt) = d.memory_info().map(|m| (m.used as f64, m.total as f64)).unwrap_or((0.0, 0.0));
                    let temp = d.temperature(nvml_wrapper::enum_wrappers::device::TemperatureSensor::Gpu).map(|t| t as f64).unwrap_or(0.0);
                    let power = d.power_usage().map(|p| p as f64 / 1000.0).unwrap_or(0.0);
                    let limit = d.enforced_power_limit().map(|p| p as f64 / 1000.0).unwrap_or(0.0);
                    list.push(json!({ "index": i, "name": d.name().unwrap_or_default(), "util": util, "memUsed": mu, "memTotal": mt, "temp": temp, "powerW": power, "powerLimitW": limit }));
                }
            }
            // CPU and RAM (Linux)
            let cpu = std::fs::read_to_string("/proc/stat").ok().and_then(|s| {
                let f: Vec<u64> = s.lines().next()?.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
                let idle = f.get(3)? + f.get(4).copied().unwrap_or(0);
                Some((f.iter().sum::<u64>(), idle))
            });
            let ram = std::fs::read_to_string("/proc/meminfo").ok().map(|s| {
                let get = |k: &str| s.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0) * 1024.0;
                let total = get("MemTotal:"); (total - get("MemAvailable:"), total)
            });
            {
                let mut st = self.state.lock().unwrap();
                while st.hist.len() < list.len() { st.hist.push((VecDeque::new(), VecDeque::new())); }
                for (i, g) in list.iter().enumerate() {
                    let h = &mut st.hist[i];
                    h.0.push_back(g["util"].as_f64().unwrap_or(0.0));
                    let mt = g["memTotal"].as_f64().unwrap_or(1.0).max(1.0);
                    h.1.push_back(100.0 * g["memUsed"].as_f64().unwrap_or(0.0) / mt);
                    while h.0.len() > HISTORY { h.0.pop_front(); } while h.1.len() > HISTORY { h.1.pop_front(); }
                }
                st.gpus = list;
                if let (Some((t, i)), Some((pt, pi))) = (cpu, prev_cpu) {
                    let dt = t.saturating_sub(pt) as f64; let di = i.saturating_sub(pi) as f64;
                    if dt > 0.0 { let pct = 100.0 * (1.0 - di / dt); st.cpu_pct = pct; st.cpu_hist.push_back(pct); while st.cpu_hist.len() > HISTORY { st.cpu_hist.pop_front(); } }
                }
                prev_cpu = cpu;
                if let Some(r) = ram { st.ram = r; }
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    /// GPU list with history (empty when no GPU is visible) plus system figures.
    pub fn view(&self) -> (Value, Value) {
        let st = self.state.lock().unwrap();
        let gpus: Vec<Value> = st.gpus.iter().enumerate().map(|(i, g)| {
            let mut g = g.clone();
            if let Some(h) = st.hist.get(i) { g["histUtil"] = json!(h.0); g["histMem"] = json!(h.1); }
            g
        }).collect();
        let sys = json!({ "cpuPct": st.cpu_pct, "cpuHist": st.cpu_hist, "ramUsed": st.ram.0, "ramTotal": st.ram.1, "note": st.note });
        (Value::Array(gpus), sys)
    }
}
