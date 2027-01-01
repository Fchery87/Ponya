//! Deterministic synthetic adapter for the desktop demo. No process, network
//! or live model is used. It returns before/after boundaries through the same
//! `Adapter` contract as real providers.

use ponya_core::adapter::{
    Adapter, AgentHandle, CheckResult, ConnectResult, ConnectTarget, ControlResult, Observation,
};
use ponya_core::api::Error;
use ponya_core::model::*;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

struct DemoHandle {
    receiver: Mutex<Option<mpsc::Receiver<Observation>>>,
    cancelled: Arc<AtomicBool>,
    sender: Mutex<Option<mpsc::Sender<Observation>>>,
}
impl AgentHandle for DemoHandle {
    fn deliver(&self, _turn: &Turn, prompt: &str) -> Result<Delivery, Error> {
        let sender = self.sender.lock().unwrap().clone();
        let cancelled = self.cancelled.clone();
        let prompt = prompt.to_owned();
        if let Some(tx) = sender {
            std::thread::spawn(move || {
                let _ = tx.send(Observation::ReplayBoundary);
                let _ = tx.send(Observation::Activity {
                    text: "Reviewing instructions and checking project context".into(),
                });
                std::thread::sleep(Duration::from_millis(500));
                if cancelled.load(Ordering::SeqCst) {
                    let _ = tx.send(Observation::Terminal {
                        state: TurnState::Killed,
                        text: None,
                        reason: Some("Cancelled by the demo adapter".into()),
                    });
                    return;
                }
                let _ = tx.send(Observation::Output {
                    source: Source::Acp,
                    text: format!("Sample response to: {prompt}\n\nNo files were changed; this is a scripted demo session."),
                });
                let _ = tx.send(Observation::Terminal {
                    state: TurnState::Completed,
                    text: Some(
                        "I reviewed the context and drafted a response. No files were changed."
                            .into(),
                    ),
                    reason: None,
                });
            });
        }
        Ok(Delivery::Sent)
    }
    fn observations(&self) -> Box<dyn Iterator<Item = Observation> + Send> {
        match self.receiver.lock().unwrap().take() {
            Some(rx) => Box::new(rx.into_iter()),
            None => Box::new(std::iter::empty()),
        }
    }
    fn cancel(&self, _turn_id: TurnId) -> ControlResult {
        self.cancelled.store(true, Ordering::SeqCst);
        ControlResult::Requested
    }
    fn close(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }
}

pub struct DemoAdapter {
    key: &'static str,
    models: Vec<(&'static str, &'static str, &'static str)>,
    default_model: &'static str,
    sessions: AtomicUsize,
    pub checks: AtomicUsize,
}
impl DemoAdapter {
    pub fn opencode() -> Arc<Self> {
        Arc::new(Self {
            key: "opencode",
            models: vec![
                ("gpt-5.2", "GPT-5.2", "high"),
                ("claude-sonnet-4.5", "Claude Sonnet 4.5", "medium"),
            ],
            default_model: "gpt-5.2",
            sessions: AtomicUsize::new(0),
            checks: AtomicUsize::new(0),
        })
    }
    pub fn agy() -> Arc<Self> {
        Arc::new(Self {
            key: "agy",
            models: vec![
                ("gemini-3-pro", "Gemini 3 Pro", "high"),
                ("gemini-3-flash", "Gemini 3 Flash", "high"),
            ],
            default_model: "gemini-3-pro",
            sessions: AtomicUsize::new(0),
            checks: AtomicUsize::new(0),
        })
    }
    fn capabilities(&self) -> Capabilities {
        let k = |s: &str| Key::parse(s).expect("constant");
        let models = self
            .models
            .iter()
            .map(|(id, label, default)| ModelOption {
                id: k(id),
                label: (*label).into(),
                default_effort: Some(k(default)),
                efforts: if *id == "gemini-3-flash" {
                    vec![]
                } else {
                    vec![
                        OptionItem {
                            id: k("high"),
                            label: "High".into(),
                        },
                        OptionItem {
                            id: k("medium"),
                            label: "Medium".into(),
                        },
                        OptionItem {
                            id: k("low"),
                            label: "Low".into(),
                        },
                    ]
                },
            })
            .collect();
        Capabilities {
            adapter: k(self.key),
            transport: Transport::Acp,
            models,
            default_model: Some(k(self.default_model)),
            efforts: vec![],
            policy: PolicyInfo::unknown(),
            supports_resume: true,
            existing_session_only: true,
            supports_usage: true,
            supports_usage_cost: true,
        }
    }
}
impl Adapter for DemoAdapter {
    fn key(&self) -> &str {
        self.key
    }
    fn probe(
        &self,
        _preset: &Preset,
        _dir: &Path,
        _binding: Option<&Binding>,
    ) -> Result<Capabilities, Error> {
        Ok(self.capabilities())
    }
    fn connect(
        &self,
        target: ConnectTarget,
        _selection: &Selection,
        _caps: &Capabilities,
    ) -> Result<ConnectResult, Error> {
        let preset = target.preset().clone();
        let binding = match &target {
            ConnectTarget::New { .. } => {
                let n = self.sessions.fetch_add(1, Ordering::SeqCst) + 1;
                Binding {
                    task_id: TaskId(1),
                    adapter: Key::parse(self.key).unwrap(),
                    transport: Transport::Acp,
                    executable: preset.executable.clone(),
                    args: preset.args.clone(),
                    version: "demo-1".into(),
                    account: None,
                    session_id: Some(OpaqueId::new(format!("demo-{}-{n}", self.key)).unwrap()),
                    session_key: Some(
                        OpaqueId::new(format!("{}:demo-{}-{n}", self.key, self.key)).unwrap(),
                    ),
                }
            }
            ConnectTarget::Resume { binding, .. } => binding.clone(),
        };
        let (tx, rx) = mpsc::channel();
        Ok(ConnectResult {
            handle: Arc::new(DemoHandle {
                receiver: Mutex::new(Some(rx)),
                cancelled: Arc::new(AtomicBool::new(false)),
                sender: Mutex::new(Some(tx)),
            }),
            binding,
            selected_model: None,
            selected_effort: None,
        })
    }
    fn deliver(
        &self,
        handle: &Arc<dyn AgentHandle>,
        turn: &Turn,
        prompt: &str,
    ) -> Result<Delivery, Error> {
        handle.deliver(turn, prompt)
    }
    fn observe(
        &self,
        handle: Arc<dyn AgentHandle>,
    ) -> Box<dyn Iterator<Item = Observation> + Send> {
        handle.observations()
    }
    fn cancel(&self, handle: &Arc<dyn AgentHandle>, turn: &Turn) -> ControlResult {
        handle.cancel(turn.id)
    }
    fn check(
        &self,
        _preset: &Preset,
        _binding: &Binding,
        _dir: &Path,
        _turn: &Turn,
    ) -> CheckResult {
        self.checks.fetch_add(1, Ordering::SeqCst);
        CheckResult::Inconclusive
    }
}

pub fn demo_presets() -> Vec<Preset> {
    let mut presets = ponya_core::presets::default_presets();
    for preset in &mut presets {
        // Demo never executes an executable; the adapter is in-process.
        preset.executable = std::path::PathBuf::from("/bin/true");
        preset.args.clear();
    }
    presets
}
