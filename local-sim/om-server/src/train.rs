//! Training control and monitoring. The server holds the *desired state* (active run, stage,
//! running/paused/stopped, settings with a version number); the trainer checks in every few seconds
//! (POST /api/train/report) with its progress and gets the desired state back. See
//! docs/TRAINER_PROTOCOL.md.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_s() -> f64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0) }

pub const STAGES: [&str; 2] = ["imitation", "selfplay"];

/// Every setting the UI can edit: where it lives, how it is edited, and whether it applies live
/// (picked up at the trainer's next check-in) or only when the stage restarts.
pub fn settings_schema() -> Value {
    json!([
      { "group": "imitation", "key": "mix_leaderboard", "label": "Data mix: leaderboard", "type": "number", "min": 0, "max": 1, "step": 0.05, "live": true },
      { "group": "imitation", "key": "mix_solver", "label": "Data mix: solver results", "type": "number", "min": 0, "max": 1, "step": 0.05, "live": true },
      { "group": "imitation", "key": "mix_hindsight", "label": "Data mix: hindsight", "type": "number", "min": 0, "max": 1, "step": 0.05, "live": true },
      { "group": "imitation", "key": "lr", "label": "Learning rate", "type": "number", "min": 0.00001, "max": 0.01, "step": 0.00005, "live": true },
      { "group": "imitation", "key": "batch", "label": "Batch size", "type": "integer", "min": 64, "max": 16384, "step": 64, "live": false },
      { "group": "imitation", "key": "max_steps", "label": "Training steps", "type": "integer", "min": 1000, "max": 10000000, "step": 1000, "live": true },
      { "group": "imitation", "key": "target_accuracy", "label": "Finish at instruction accuracy", "type": "number", "min": 0.1, "max": 0.99, "step": 0.01, "live": true },
      { "group": "imitation", "key": "auto_advance", "label": "Advance to self-play when finished", "type": "bool", "live": true },
      { "group": "selfplay", "key": "lookaheads", "label": "Look-aheads per move", "type": "integer", "min": 4, "max": 256, "step": 4, "live": true },
      { "group": "selfplay", "key": "macro_programs", "label": "Teach arm instructions from verified macro wins", "type": "bool", "live": true },
      { "group": "selfplay", "key": "adaptive_search", "label": "Finish high-confidence program moves at half budget (experimental)", "type": "bool", "live": true },
      { "group": "selfplay", "key": "auto_lookaheads", "label": "Auto look-aheads: raise them when progress stalls", "type": "bool", "live": true },
      { "group": "selfplay", "key": "lookaheads_max", "label": "Auto look-aheads: maximum", "type": "integer", "min": 4, "max": 256, "step": 4, "live": true },
      { "group": "selfplay", "key": "macro_lookaheads", "label": "Macro look-ahead limit", "type": "integer", "min": 4, "max": 256, "step": 4, "live": true },
      { "group": "selfplay", "key": "reuse_limit", "label": "Replay uses per fresh decision", "type": "integer", "min": 0, "max": 100, "step": 1, "live": true },
      { "group": "selfplay", "key": "success_priority", "label": "Share reserved for solved attempts", "type": "number", "min": 0, "max": 0.5, "step": 0.05, "live": true },
      { "group": "selfplay", "key": "rollback", "label": "Branch from a better exam on auto-pause", "type": "bool", "live": true },
      { "group": "selfplay", "key": "difficulty_min", "label": "Curriculum: min difficulty", "type": "integer", "min": 1, "max": 40, "step": 1, "live": true },
      { "group": "selfplay", "key": "difficulty_max", "label": "Curriculum: max difficulty", "type": "integer", "min": 1, "max": 40, "step": 1, "live": true },
      { "group": "selfplay", "key": "auto_curriculum", "label": "Auto curriculum: move the difficulty ceiling to keep 20–50 % of attempts solved", "type": "bool", "live": true },
      { "group": "selfplay", "key": "leaderboard_share", "label": "Share of leaderboard puzzles", "type": "number", "min": 0, "max": 1, "step": 0.05, "live": true },
      { "group": "selfplay", "key": "reward_percentile", "label": "Reward: beat this percentile of recent attempts", "type": "number", "min": 0.5, "max": 0.99, "step": 0.01, "live": true },
      { "group": "selfplay", "key": "w_cost", "label": "Objective weight: cost", "type": "number", "min": 0, "max": 5, "step": 0.1, "live": true },
      { "group": "selfplay", "key": "w_cycles", "label": "Objective weight: cycles", "type": "number", "min": 0, "max": 5, "step": 0.1, "live": true },
      { "group": "selfplay", "key": "w_area", "label": "Objective weight: area", "type": "number", "min": 0, "max": 5, "step": 0.1, "live": true },
      { "group": "selfplay", "key": "lr", "label": "Learning rate", "type": "number", "min": 0.00001, "max": 0.01, "step": 0.00005, "live": true },
      { "group": "selfplay", "key": "checkpoint_every", "label": "Checkpoint every (steps)", "type": "integer", "min": 100, "max": 1000000, "step": 100, "live": true },
      { "group": "selfplay", "key": "eval_every", "label": "Evaluate every (checkpoints)", "type": "integer", "min": 1, "max": 100, "step": 1, "live": true },
      { "group": "selfplay", "key": "fresh_layouts", "label": "New sampled layouts every 2 000 steps", "type": "bool", "live": true },
      { "group": "selfplay", "key": "layout_scorer", "label": "Choose layouts with the learned scorer", "type": "bool", "live": true },
      { "group": "selfplay", "key": "auto_pause", "label": "Pause when the evaluation stops improving", "type": "bool", "live": true },
      { "group": "selfplay", "key": "plateau_steps", "label": "Steps without a gain before pausing", "type": "integer", "min": 2000, "max": 1000000, "step": 2000, "live": true },
      { "group": "common", "key": "model", "label": "Model size", "type": "choice", "choices": ["tiny (CPU test)", "small (7M)", "medium (40M)"], "live": false },
      { "group": "common", "key": "teacher", "label": "Teacher: show the network a direction token (next input, glyph or output)", "type": "bool", "live": false },
      { "group": "common", "key": "inference_gpus", "label": "GPUs serving inference", "type": "text", "placeholder": "0", "live": false },
      { "group": "common", "key": "learner_gpus", "label": "GPUs training", "type": "text", "placeholder": "1", "live": false },
      { "group": "common", "key": "replay_buffer", "label": "Replay buffer (states)", "type": "integer", "min": 10000, "max": 50000000, "step": 10000, "live": false },
      { "group": "jobs", "key": "hindsight_job", "label": "Hindsight data generation", "type": "bool", "live": true },
      { "group": "jobs", "key": "eval_job", "label": "Evaluation on held-out puzzles", "type": "bool", "live": true }
    ])
}
pub fn default_settings() -> Value {
    json!({
      "imitation": { "mix_leaderboard": 0.4, "mix_solver": 0.3, "mix_hindsight": 0.3, "lr": 0.0003, "batch": 2048, "max_steps": 200000, "target_accuracy": 0.6, "auto_advance": true },
      "selfplay": { "lookaheads": 16, "macro_programs": true, "adaptive_search": false, "auto_lookaheads": true, "lookaheads_max": 64, "difficulty_min": 2, "difficulty_max": 12, "auto_curriculum": true, "leaderboard_share": 0.2, "reward_percentile": 0.75, "w_cost": 1.0, "w_cycles": 1.0, "w_area": 1.0, "lr": 0.0002, "checkpoint_every": 1000, "reuse_limit": 8, "success_priority": 0.0, "macro_lookaheads": 8, "rollback": false, "eval_every": 3, "auto_pause": true, "plateau_steps": 20000, "fresh_layouts": true, "layout_scorer": true },
      "common": { "model": "small (7M)", "teacher": false, "inference_gpus": "0", "learner_gpus": "1", "replay_buffer": 6000000 },
      "jobs": { "hindsight_job": true, "eval_job": true }
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Point { pub t: f64, pub step: f64, pub v: f64 }
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogEntry { pub t: f64, pub kind: String, pub msg: String }
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Checkpoint {
    pub id: String, pub step: f64, pub t: f64, pub stage: String,
    #[serde(default)] pub metrics: Value,
    #[serde(default)] pub eval: Option<Value>,
    #[serde(default)] pub promoted: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub name: String,
    /// why this run exists, in a few words
    #[serde(default)] pub reason: String,
    pub created: f64,
    /// (parent run, checkpoint) this run was branched from
    pub parent: Option<(String, String)>,
    pub stage: String,
    /// desired: running | paused | stopped
    pub status: String,
    pub settings: Value,
    pub settings_version: u64,
    /// keys changed that only apply on a stage restart (cleared when the trainer restarts)
    pub restart_pending: Vec<String>,
    pub restart_requested: u64,
    /// what the trainer reports back
    pub trainer_stage: Option<String>,
    pub trainer_status: Option<String>,
    pub step: f64,
    pub stage_progress: f64,
    pub stage_done: BTreeMap<String, bool>,
    pub metrics: BTreeMap<String, Vec<Point>>,
    pub checkpoints: Vec<Checkpoint>,
    pub log: Vec<LogEntry>,
    #[serde(default)] pub throughput: Value,
    #[serde(default)] pub data: Value,
    #[serde(default)] pub sample: Value,
    /// latest trainer diagnostics (phase timings, episode outcomes, replay contents)
    #[serde(default)] pub diag: Value,
    #[serde(default)] pub records: Vec<Value>,
    #[serde(default)] pub tests: Vec<TestJob>,
    /// what the trainer's jobs are doing right now: evaluation, hindsight, plateau
    #[serde(default)] pub jobs: Value,
}

/// "Test this checkpoint on these puzzles": queued from the UI, run by the trainer.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TestJob {
    pub id: String,
    pub checkpoint: String,
    /// puzzle ids, or one of "heldout" | "leaderboard" | "generated"
    pub puzzles: Value,
    pub label: String,
    pub lookaheads: u64,
    pub layouts: u64,
    /// queued | running | stopping | stopped | done | failed
    pub status: String,
    pub created: f64,
    #[serde(default)] pub done: u64,
    #[serde(default)] pub total: u64,
    #[serde(default)] pub results: Vec<Value>,
    #[serde(default)] pub message: String,
}
impl Run {
    fn new(id: String, name: String, parent: Option<(String, String)>, settings: Value, stage: &str) -> Run {
        Run { id, name, reason: String::new(), created: now_s(), parent, stage: stage.into(), status: "paused".into(), settings, settings_version: 1, restart_pending: vec![], restart_requested: 0,
              trainer_stage: None, trainer_status: None, step: 0.0, stage_progress: 0.0, stage_done: BTreeMap::new(), metrics: BTreeMap::new(), checkpoints: vec![], log: vec![],
              throughput: Value::Null, data: Value::Null, sample: Value::Null, diag: Value::Null, records: vec![], tests: vec![], jobs: Value::Null }
    }
    pub fn note(&mut self, kind: &str, msg: String) { self.log.push(LogEntry { t: now_s(), kind: kind.into(), msg }); if self.log.len() > 500 { self.log.drain(0..100); } }
}

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct TrainState {
    pub runs: Vec<Run>,
    pub active: Option<String>,
    #[serde(skip)] pub trainer_seen: f64,
    #[serde(skip)] pub insights: Option<(String, Value)>,
    #[serde(skip)] pub trainer_info: Value,
    #[serde(skip)] pub trainer_gpus: Value,
    #[serde(skip)] pub trainer_system: Value,
}

pub struct Training {
    pub state: std::sync::Mutex<TrainState>,
    pub path: Option<std::path::PathBuf>,
    dirty: AtomicBool,
}

/// Keep at most ~3000 points per series: when full, thin the older half.
fn push_point(series: &mut Vec<Point>, p: Point) {
    series.push(p);
    if series.len() > 3000 {
        let half = series.len() / 2;
        let old: Vec<Point> = series.drain(..half).enumerate().filter(|(i, _)| i % 2 == 0).map(|(_, x)| x).collect();
        series.splice(0..0, old);
    }
}

impl Training {
    pub fn new(path: Option<std::path::PathBuf>) -> Training {
        let mut st: TrainState = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        if st.runs.is_empty() {
            let mut r = Run::new("run-1".into(), "run 1".into(), None, default_settings(), "imitation");
            r.note("info", "created with default settings".into());
            st.runs.push(r);
            st.active = Some("run-1".into());
        }
        Training { state: std::sync::Mutex::new(st), path, dirty: AtomicBool::new(false) }
    }
    pub fn mark(&self) { self.dirty.store(true, Ordering::Relaxed); }
    pub fn save(&self) {
        if !self.dirty.swap(false, Ordering::Relaxed) { return; }
        let Some(p) = &self.path else { return };
        let st = self.state.lock().unwrap();
        if let Ok(b) = serde_json::to_vec(&*st) { let tmp = p.with_extension("tmp"); if std::fs::write(&tmp, b).is_ok() { let _ = std::fs::rename(&tmp, p); } }
    }

    /// Full state for the Training tab.
    pub fn view(&self, gpus: Value) -> Value {
        let st = self.state.lock().unwrap();
        let connected = now_s() - st.trainer_seen < 10.0;
        let gpus = if gpus.as_array().map_or(false, |a| !a.is_empty()) { json!({ "source": "nvml", "list": gpus }) }
                   else if st.trainer_gpus.as_array().map_or(false, |a| !a.is_empty()) { json!({ "source": "trainer", "list": st.trainer_gpus }) }
                   else { json!({ "source": "none", "list": [] }) };
        json!({
            "now": now_s(), "schema": settings_schema(), "stages": STAGES, "active": st.active,
            "trainer": { "connected": connected, "lastSeen": st.trainer_seen, "info": st.trainer_info, "system": st.trainer_system },
            "gpus": gpus, "runs": st.runs,
        })
    }

    /// A UI action. Returns an error message for invalid requests.
    pub fn control(&self, a: &Value) -> Result<(), String> {
        let mut st = self.state.lock().unwrap();
        let action = a["action"].as_str().unwrap_or("");
        let run_id = a["run"].as_str().map(String::from).or(st.active.clone()).ok_or("no run")?;
        if a["automatic"] == true {
            let r = st.runs.iter().find(|r| r.id == run_id).ok_or("no such run")?;
            if st.active.as_ref() != Some(&run_id) || r.status != "running" || r.stage != "selfplay"
                || r.settings["selfplay"]["auto_pause"] == false
                || (action == "branch" && r.settings["selfplay"]["rollback"] != true) {
                return Ok(());
            }
        }
        if action == "select" { st.active = Some(run_id); self.mark(); return Ok(()); }
        if action == "branch" {
            let (settings, stage, name) = {
                let r = st.runs.iter().find(|r| r.id == run_id).ok_or("no such run")?;
                let ck = a["checkpoint"].as_str().ok_or("pick a checkpoint")?;
                let c = r.checkpoints.iter().find(|c| c.id == ck).ok_or("no such checkpoint")?;
                let mut s = r.settings.clone();
                if let Some(over) = a["settings"].as_object() { merge(&mut s, &Value::Object(over.clone())); }
                (s, c.stage.clone(), a["name"].as_str().filter(|n| !n.is_empty()).map(String::from).unwrap_or(format!("{} from {}", r.name, ck)))
            };
            let id = format!("run-{}", st.runs.len() + 1);
            let mut r = Run::new(id.clone(), name, Some((run_id.clone(), a["checkpoint"].as_str().unwrap().to_string())), settings, &stage);
            r.reason = a["reason"].as_str().unwrap_or("").to_string();
            r.status = "running".into();
            r.note("info", format!("branched from {} at {}", run_id, a["checkpoint"].as_str().unwrap()));
            for o in st.runs.iter_mut() { if o.status == "running" { o.status = "paused".into(); o.note("info", "paused: another run was started".into()); } }
            st.runs.push(r);
            st.active = Some(id);
            self.mark();
            return Ok(());
        }
        if action == "new" {
            let r = st.runs.iter().find(|r| r.id == run_id).ok_or("no such run")?;
            let mut settings = r.settings.clone();
            if let Some(over) = a["settings"].as_object() { merge(&mut settings, &Value::Object(over.clone())); }
            let id = format!("run-{}", st.runs.len() + 1);
            let mut r = Run::new(id.clone(), a["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(&id).to_string(), None, settings, STAGES[0]);
            r.reason = a["reason"].as_str().unwrap_or("").to_string();
            r.status = "running".into();
            r.note("info", "started from scratch: new weights, imitation first".into());
            for o in st.runs.iter_mut() { if o.status == "running" { o.status = "paused".into(); o.note("info", "paused: another run was started".into()); } }
            st.runs.push(r);
            st.active = Some(id);
            self.mark();
            return Ok(());
        }
        let others_running = st.runs.iter().any(|r| r.id != run_id && r.status == "running");
        let r = st.runs.iter_mut().find(|r| r.id == run_id).ok_or("no such run")?;
        match action {
            "start" | "resume" => { if others_running { return Err("another run is running; pause it first".into()); } r.status = "running".into(); r.note("control", "start".into()); }
            "pause" => { r.status = "paused".into(); r.note("control", "pause".into()); }
            "stop" => { r.status = "stopped".into(); r.note("control", "stop".into()); }
            "advance" => {
                let i = STAGES.iter().position(|s| *s == r.stage).unwrap_or(0);
                if i + 1 >= STAGES.len() { return Err("already at the last stage".into()); }
                r.stage = STAGES[i + 1].into(); r.stage_progress = 0.0;
                r.note("stage", format!("advanced to {}", r.stage));
            }
            "restart_stage" => { r.restart_requested += 1; r.note("control", format!("restart of stage {} requested", r.stage)); }
            "settings" => {
                let schema = settings_schema();
                let mut live = vec![]; let mut restart = vec![];
                let changes = a["settings"].as_object().ok_or("no settings")?;
                for (group, kv) in changes {
                    let Some(kv) = kv.as_object() else { continue };
                    for (k, v) in kv {
                        let def = schema.as_array().unwrap().iter().find(|d| d["group"] == group.as_str() && d["key"] == k.as_str()).ok_or(format!("unknown setting {group}.{k}"))?;
                        let v = validate(def, v)?;
                        if r.settings[group][k] == v { continue; }
                        let old = r.settings[group][k].clone();
                        r.settings[group][k] = v.clone();
                        let label = def["label"].as_str().unwrap_or(k);
                        if def["live"].as_bool().unwrap_or(true) { live.push(format!("{label}: {old} → {v}")); }
                        else { restart.push(format!("{label}: {old} → {v}")); r.restart_pending.push(format!("{group}.{k}")); }
                    }
                }
                if live.is_empty() && restart.is_empty() { return Ok(()); }
                r.settings_version += 1;
                for m in live { r.note("setting", m); }
                for m in restart { r.note("setting", format!("{m} (applies when the stage restarts)")); }
            }
            "promote" => {
                let ck = a["checkpoint"].as_str().ok_or("pick a checkpoint")?;
                for c in r.checkpoints.iter_mut() { c.promoted = c.id == ck; }
                r.note("control", format!("checkpoint {ck} promoted to the neural solver"));
            }
            "rename" => {
                r.name = a["name"].as_str().unwrap_or(&r.name).to_string();
                if let Some(x) = a["reason"].as_str() { r.reason = x.to_string(); }
            }
            "test" => {
                let ck = a["checkpoint"].as_str().ok_or("pick a checkpoint")?.to_string();
                if !r.checkpoints.iter().any(|c| c.id == ck) { return Err("no such checkpoint".into()); }
                let puzzles = a["puzzles"].clone();
                let label = match &puzzles {
                    Value::String(k) if ["heldout", "leaderboard", "generated"].contains(&k.as_str()) => k.clone(),
                    Value::Array(v) if !v.is_empty() && v.iter().all(|x| x.is_string()) => if v.len() == 1 { v[0].as_str().unwrap().to_string() } else { format!("{} puzzles", v.len()) },
                    _ => return Err("puzzles: a list of ids or heldout | leaderboard | generated".into()),
                };
                let n = r.tests.len() + 1;
                let lookaheads = a["lookaheads"].as_u64().unwrap_or(32).clamp(1, 1024);
                let layouts = a["layouts"].as_u64().unwrap_or(8).clamp(1, 256);
                let id = format!("test-{n}");
                r.note("control", format!("{id}: {ck} on {label} ({lookaheads} look-aheads, {layouts} layouts per puzzle)"));
                r.tests.push(TestJob { id, checkpoint: ck, puzzles, label, lookaheads, layouts, status: "queued".into(), created: now_s(), done: 0, total: 0, results: vec![], message: String::new() });
                let keep = r.tests.len().saturating_sub(30);
                r.tests.drain(..keep);
            }
            "test_stop" => {
                let id = a["test"].as_str().ok_or("which test?")?;
                let t = r.tests.iter_mut().find(|t| t.id == id).ok_or("no such test")?;
                t.status = if t.status == "queued" { "stopped".into() } else if t.status == "running" { "stopping".into() } else { t.status.clone() };
            }
            "test_delete" => {
                let id = a["test"].as_str().ok_or("which test?")?;
                r.tests.retain(|t| t.id != id || ["queued", "running", "stopping"].contains(&t.status.as_str()));
            }
            _ => return Err(format!("unknown action {action}")),
        }
        self.mark();
        Ok(())
    }

    /// A trainer check-in: store its report, answer with the desired state.
    pub fn report(&self, rep: &Value) -> Value {
        let mut st = self.state.lock().unwrap();
        st.trainer_seen = now_s();
        if !rep["trainer"].is_null() { st.trainer_info = rep["trainer"].clone(); }
        if !rep["gpus"].is_null() { st.trainer_gpus = rep["gpus"].clone(); }
        if !rep["system"].is_null() { st.trainer_system = rep["system"].clone(); }
        let active = st.active.clone();
        if let Some(rid) = rep["run"].as_str() {
            if active.as_deref()==Some(rid) && rep["technique_insights"].is_object() {
                st.insights=Some((rid.to_owned(),rep["technique_insights"].clone()));
            }
            if let Some(r) = st.runs.iter_mut().find(|r| r.id == rid) {
                let t = now_s();
                if let Some(s) = rep["stage"].as_str() { r.trainer_stage = Some(s.into()); }
                if let Some(s) = rep["status"].as_str() { r.trainer_status = Some(s.into()); }
                if let Some(s) = rep["step"].as_f64() { r.step = s; }
                if let Some(p) = rep["stage_progress"].as_f64() { r.stage_progress = p; }
                if rep["restarted"].as_bool() == Some(true) && !r.restart_pending.is_empty() {
                    let keys = r.restart_pending.join(", ");
                    r.restart_pending.clear();
                    r.note("stage", format!("stage restarted; now applied: {keys}"));
                }
                if let Some(done) = rep["stage_finished"].as_str() {
                    if r.stage_done.get(done) != Some(&true) {
                        r.stage_done.insert(done.into(), true);
                        r.note("stage", format!("{done} finished its criterion"));
                        let auto = r.settings["imitation"]["auto_advance"].as_bool().unwrap_or(true);
                        if done == "imitation" && r.stage == "imitation" && auto { r.stage = "selfplay".into(); r.stage_progress = 0.0; r.note("stage", "advanced to selfplay automatically".into()); }
                    }
                }
                if let Some(m) = rep["metrics"].as_object() {
                    let step = rep["step"].as_f64().unwrap_or(r.step);
                    for (k, v) in m { if let Some(v) = v.as_f64() { push_point(r.metrics.entry(k.clone()).or_default(), Point { t, step, v }); } }
                }
                if let Some(c) = rep["checkpoint"].as_object() {
                    let id = c.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    if !id.is_empty() && !r.checkpoints.iter().any(|x| x.id == id) {
                        r.checkpoints.push(Checkpoint { id: id.clone(), step: c.get("step").and_then(|x| x.as_f64()).unwrap_or(r.step), t, stage: c.get("stage").and_then(|x| x.as_str()).unwrap_or(&r.stage).to_string(), metrics: c.get("metrics").cloned().unwrap_or(Value::Null), eval: None, promoted: false });
                    }
                }
                if let Some(e) = rep["eval"].as_object() {
                    let ck = e.get("checkpoint").and_then(|x| x.as_str()).unwrap_or("");
                    if let Some(c) = r.checkpoints.iter_mut().find(|c| c.id == ck) { c.eval = Some(Value::Object(e.clone())); }
                }
                if !rep["jobs"].is_null() { r.jobs = rep["jobs"].clone(); }
                if !rep["throughput"].is_null() { r.throughput = rep["throughput"].clone(); for (k, v) in rep["throughput"].as_object().into_iter().flatten() { if let Some(v) = v.as_f64() { push_point(r.metrics.entry(format!("tp.{k}")).or_default(), Point { t, step: r.step, v }); } } }
                if !rep["data"].is_null() { r.data = rep["data"].clone(); }
                if !rep["sample"].is_null() { r.sample = rep["sample"].clone(); }
                if !rep["diag"].is_null() { r.diag = rep["diag"].clone(); }
                if let Some(rs) = rep["records"].as_array() { for x in rs { r.records.push(x.clone()); } }
                if let Some(msg) = rep["message"].as_str() { r.note("trainer", msg.to_string()); }
                if let Some(tr) = rep["test"].as_object() {
                    let id = tr.get("id").and_then(|x| x.as_str()).unwrap_or("");
                    if let Some(t) = r.tests.iter_mut().find(|t| t.id == id) {
                        if let Some(st) = tr.get("status").and_then(|x| x.as_str()) {
                            // a stop request wins over a late "running" report
                            if !(t.status == "stopping" && st == "running") { t.status = st.to_string(); }
                        }
                        if let Some(x) = tr.get("done").and_then(|x| x.as_u64()) { t.done = x; }
                        if let Some(x) = tr.get("total").and_then(|x| x.as_u64()) { t.total = x; }
                        if let Some(x) = tr.get("results").and_then(|x| x.as_array()) { t.results = x.clone(); }
                        if let Some(x) = tr.get("message").and_then(|x| x.as_str()) { t.message = x.to_string(); }
                    }
                }
            }
        }
        self.mark();
        // desired state for the trainer
        let Some(aid) = active else { return json!({ "run": null }) };
        let r = st.runs.iter().find(|r| r.id == aid).unwrap();
        let parent_ckpt = r.parent.as_ref().map(|(run, ck)| json!({ "run": run, "checkpoint": ck }));
        json!({
            "run": r.id, "name": r.name, "stage": r.stage, "status": r.status,
            "settings": r.settings, "settings_version": r.settings_version,
            "restart_requested": r.restart_requested, "restart_pending": r.restart_pending,
            "parent": parent_ckpt,
            "promoted": r.checkpoints.iter().find(|c| c.promoted).map(|c| c.id.clone()),
            "tests": r.tests.iter().filter(|t| ["queued", "running", "stopping"].contains(&t.status.as_str()))
                .map(|t| json!({ "id": t.id, "checkpoint": t.checkpoint, "puzzles": t.puzzles, "lookaheads": t.lookaheads, "layouts": t.layouts, "status": t.status })).collect::<Vec<_>>(),
        })
    }
}

fn merge(dst: &mut Value, src: &Value) {
    match (dst, src) {
        (Value::Object(d), Value::Object(s)) => { for (k, v) in s { merge(d.entry(k.clone()).or_insert(Value::Null), v); } }
        (d, s) => *d = s.clone(),
    }
}
fn validate(def: &Value, v: &Value) -> Result<Value, String> {
    let label = def["label"].as_str().unwrap_or("value");
    match def["type"].as_str().unwrap_or("") {
        "number" | "integer" => {
            let x = v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).ok_or(format!("{label}: not a number"))?;
            let (lo, hi) = (def["min"].as_f64().unwrap_or(f64::MIN), def["max"].as_f64().unwrap_or(f64::MAX));
            if x < lo || x > hi { return Err(format!("{label}: must be between {lo} and {hi}")); }
            Ok(if def["type"] == "integer" { json!(x.round() as i64) } else { json!(x) })
        }
        "bool" => v.as_bool().map(Value::Bool).ok_or(format!("{label}: expected on/off")),
        "choice" => { let s = v.as_str().ok_or(format!("{label}: expected a choice"))?; if def["choices"].as_array().map_or(false, |c| c.iter().any(|x| x == s)) { Ok(json!(s)) } else { Err(format!("{label}: unknown choice")) } }
        _ => Ok(json!(v.as_str().map(String::from).unwrap_or_else(|| v.to_string()))),
    }
}

/// Value of a series `secs` seconds before its last point.
fn value_ago(s: &[Point], secs: f64) -> Option<f64> {
    let last = s.last()?;
    let i = s.partition_point(|p| p.t <= last.t - secs);
    if i == 0 { None } else { Some(s[i - 1].v) }
}

impl Training {
    /// Everything needed to judge a run at a glance, small enough to read: latest metrics with their
    /// trend, evaluations per checkpoint, the trainer's diagnostics and the end of the log.
    pub fn summary(&self, run: Option<&str>, log_n: usize, gpus: Value) -> Option<Value> {
        let st = self.state.lock().unwrap();
        let id = run.map(String::from).or(st.active.clone())?;
        let r = st.runs.iter().find(|r| r.id == id)?;
        let round = |x: f64| (x * 10000.0).round() / 10000.0;
        let metrics: serde_json::Map<String, Value> = r.metrics.iter().filter(|(k, _)| !k.starts_with("tp.")).filter_map(|(k, s)| {
            let last = s.last()?;
            Some((k.clone(), json!({ "last": round(last.v), "5m_ago": value_ago(s, 300.0).map(round), "1h_ago": value_ago(s, 3600.0).map(round) })))
        }).collect();
        let evaluated: Vec<&Checkpoint> = r.checkpoints.iter().filter(|c| c.eval.is_some()).collect();
        let evals: Vec<Value> = evaluated[evaluated.len().saturating_sub(12)..].iter().map(|c| {
            let e = c.eval.as_ref().unwrap();
            let rows = e["puzzles"].as_array().cloned().unwrap_or_default();
            let is_lb = |x: &&Value| x["pid"].as_str().map_or(false, |p| p.starts_with("lb:"));
            let solved = |lb: bool| { let v: Vec<&Value> = rows.iter().filter(|x| is_lb(x) == lb).collect(); json!([v.iter().filter(|x| !x["neural"].is_null()).count(), v.len()]) };
            let classical = rows.iter().filter(|x| !x["classical"].is_null()).count();
            json!({ "checkpoint": c.id, "step": c.step, "stage": c.stage, "solve_rate": e["solve_rate"], "solved_generated": solved(false), "solved_leaderboard": solved(true),
                    "classical_solved": classical, "solved_sampled": e["solved_sampled"], "solved_solver_layouts": e["solved_solver_layouts"], "solved_scored": e["solved_scored"], "scored_attempts": e["scored_attempts"], "scored_attempts_solved": e["scored_attempts_solved"], "attempts_solved": e["attempts_solved"], "attempts": e["attempts"], "median_gap_classical": e["median_gap_classical"], "median_gap_record": e["median_gap_record"], "lookaheads": e["lookaheads"] })
        }).collect();
        let tests: Vec<Value> = r.tests.iter().map(|t| json!({ "id": t.id, "checkpoint": t.checkpoint, "label": t.label, "status": t.status, "done": t.done, "total": t.total, "message": t.message })).collect();
        let log = &r.log[r.log.len().saturating_sub(log_n)..];
        let mut gpus = gpus;
        for g in gpus.as_array_mut().into_iter().flatten() { if let Some(o) = g.as_object_mut() { o.remove("histUtil"); o.remove("histMem"); } }
        let others: Vec<Value> = st.runs.iter().map(|x| json!({ "id": x.id, "name": x.name, "stage": x.stage, "status": x.status, "step": x.step })).collect();
        Some(json!({
            "now": now_s(), "run": r.id, "name": r.name, "parent": r.parent, "stage": r.stage, "status": r.status,
            "trainer": { "connected": now_s() - st.trainer_seen < 10.0, "seen_s_ago": round(now_s() - st.trainer_seen), "stage": r.trainer_stage, "status": r.trainer_status, "system": st.trainer_system },
            "step": r.step, "stage_progress": r.stage_progress, "stage_done": r.stage_done, "restart_pending": r.restart_pending,
            "throughput": r.throughput, "data": r.data, "metrics": metrics, "evals": evals, "checkpoints": r.checkpoints.len(), "records": r.records.len(), "tests": tests,
            "diag": r.diag, "settings": r.settings, "gpus": gpus, "runs": others, "log": log,
        }))
    }

    /// Learning curves, thinned to about `points` points per series: {key: [[step, unix time, value], ...]}.
    /// No `keys` lists what exists.
    pub fn series(&self, run: Option<&str>, keys: Option<&str>, points: usize) -> Option<Value> {
        let st = self.state.lock().unwrap();
        let id = run.map(String::from).or(st.active.clone())?;
        let r = st.runs.iter().find(|r| r.id == id)?;
        let Some(keys) = keys else { return Some(json!({ "run": id, "keys": r.metrics.keys().collect::<Vec<_>>() })) };
        let mut out = serde_json::Map::new();
        for k in keys.split(',') {
            let Some(s) = r.metrics.get(k) else { continue };
            let every = (s.len() / points.max(1)).max(1);
            let mut v: Vec<Value> = s.iter().step_by(every).map(|p| json!([p.step, p.t, p.v])).collect();
            if let Some(p) = s.last() { v.push(json!([p.step, p.t, p.v])); }
            out.insert(k.to_string(), Value::Array(v));
        }
        Some(json!({ "run": id, "series": out }))
    }

    /// A solution found by a test job (for the .solution download).
    pub fn test_solution(&self, run: &str, test: &str, pid: &str) -> Option<(Value, u64)> {
        let st = self.state.lock().unwrap();
        let r = st.runs.iter().find(|r| r.id == run)?;
        let t = r.tests.iter().find(|t| t.id == test)?;
        let row = t.results.iter().find(|x| x["pid"] == pid)?;
        Some((row["solution"].clone(), row["neural"].as_u64().unwrap_or(0)))
    }
}
