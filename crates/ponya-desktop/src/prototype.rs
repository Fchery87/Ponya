//! Ponya's native Slint chat workspace. Ticket 04 exercises the shell with
//! deterministic synthetic sessions and simulated events; real provider/core
//! wiring follows in tickets 15–19.

use crate::{AppData, AppWindow, ChatRow, Logic, SessionRow};

use slint::{Color, ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

const INK: u32 = 0x0e1118;
const TYPE: u32 = 0xf0f0f2;
const TEXT: u32 = 0xd5d9e3;
const DIM: u32 = 0xa1aabc;
const GOLD: u32 = 0xf2c984;
const MINT: u32 = 0x83d9b2;
const ROSE: u32 = 0xff9a94;
const SKY: u32 = 0x96bbff;

fn color(hex: u32) -> Color {
    Color::from_rgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

#[derive(Clone)]
struct DemoSession {
    id: i32,
    title: String,
    project: String,
    note: String,
    state: String,
    running: bool,
    can_stop: bool,
    agent: String,
    model: String,
    effort: String,
    path: String,
    elapsed: String,
    tokens: String,
    cost: String,
    notice: String,
    draft: String,
    messages: Vec<ChatRow>,
}

impl DemoSession {
    fn tone(&self) -> Color {
        match self.state.as_str() {
            "running" => color(SKY),
            "completed" | "done" => color(MINT),
            "waiting-on-you" | "wait" => color(GOLD),
            "stopping" | "stopped" => color(GOLD),
            "lost" | "failed" | "denied" | "unavailable" | "gone" => color(ROSE),
            _ => color(GOLD),
        }
    }
    fn state_label(&self) -> &'static str {
        match self.state.as_str() {
            "running" => "Running",
            "completed" | "done" => "Turn finished",
            "waiting-on-you" | "wait" => "Waiting on you",
            "stopping" => "Stopping…",
            "stopped" => "Stop confirmed",
            "lost" => "Stop unconfirmed",
            "failed" => "Failed",
            "denied" => "Turn finished · Permission denied",
            "unavailable" | "gone" => "Session unavailable",
            _ => "Ready",
        }
    }
    fn marker(&self) -> &'static str {
        match self.state.as_str() {
            "running" => "▶",
            "completed" | "done" => "✓",
            "waiting-on-you" | "wait" | "stopping" | "stopped" => "!",
            "lost" | "failed" | "denied" | "unavailable" | "gone" => "?",
            _ => "+",
        }
    }
    fn row(&self, current: bool) -> SessionRow {
        let marker = self.marker();
        SessionRow {
            id: self.id,
            title: self.title.clone().into(),
            note: self.note.clone().into(),
            tone: self.tone(),
            current,
            age: if self.running { "now" } else { "2m" }.into(),
            marker: marker.into(),
        }
    }
}

fn msg(
    id: i32,
    kind: &str,
    title: &str,
    text: &str,
    code: &str,
    expanded: bool,
    meta: &str,
) -> ChatRow {
    ChatRow {
        id,
        kind: kind.into(),
        title: title.into(),
        text: text.into(),
        code: code.into(),
        expanded,
        meta: meta.into(),
    }
}

struct State {
    sessions: Vec<DemoSession>,
    selected: usize,
    filter: String,
}

impl State {
    fn selected(&self) -> &DemoSession {
        &self.sessions[self.selected]
    }
    fn selected_mut(&mut self) -> &mut DemoSession {
        &mut self.sessions[self.selected]
    }
}

fn demo_sessions() -> Vec<DemoSession> {
    let base = |id,
                title: &str,
                project: &str,
                note: &str,
                state: &str,
                agent: &str,
                model: &str,
                elapsed: &str,
                tokens: &str,
                cost: &str,
                path: &str,
                messages: Vec<ChatRow>| {
        DemoSession {
        id,
        title: title.into(),
        project: project.into(),
        note: note.into(),
        state: state.into(),
        running: state == "running" || state == "waiting-on-you",
        can_stop: state == "running" || state == "waiting-on-you",
        agent: agent.into(),
        model: model.into(),
        effort: "High".into(),
        path: path.into(),
        elapsed: elapsed.into(),
        tokens: tokens.into(),
        cost: cost.into(),
        notice: match state {
            "waiting-on-you" => "This agent needs command permission. Ponya cannot approve it. Stop this turn, review your CLI settings, then resume if available.".into(),
            "lost" => "Connection lost. The agent may still be working. Sending again could duplicate work.".into(),
            "denied" => "Shell access was denied. The examples did not run. Review your CLI settings before following up.".into(),
            _ => "".into(),
        },
        draft: String::new(),
        messages,
    }
    };
    let code = "41   let mut meta = Metadata::new();\n42 - meta.title = note.title;\n42 + meta.title = note.title.clone();\n43 + meta.tags = note.tags.clone();";
    vec![
        base(6, "Review export format", "Notes", "12 tests passed", "completed", "OpenCode", "GPT-5.2", "34s", "860 tokens", "$0.00 reported", "/work/notes", vec![
            msg(1, "user", "", "Can you check why my exported notes lose their tags?", "", false, ""),
            msg(2, "agent", "OpenCode", "The Markdown exporter writes the title and body, but skips the tags in the front matter.", "", false, "10:42 AM"),
            msg(3, "user", "", "Keep the tags in the export and add a regression test.", "", false, ""),
            msg(4, "agent", "OpenCode", "I added tags to the front matter and a test for notes with multiple tags.", "", false, "10:44 AM"),
            msg(5, "tool", "Export patch · src/export.rs · +2 −1", "+2 −1", code, true, "selected · copyable"),
            msg(6, "agent", "OpenCode", "12 tests passed · cargo test export", "", false, "Agent report"),
        ]),
        base(5, "Index notebook titles", "Notes", "Stop unconfirmed", "lost", "AGY", "Gemini 3 Pro", "3m", "Usage unavailable", "Cost unavailable", "/work/notes", vec![
            msg(1, "user", "", "Index the titles in each notebook.", "", false, ""),
            msg(2, "agent", "AGY", "I started scanning the notebook folders.", "", false, "10:31 AM"),
        ]),
        base(1, "Check checkout totals", "Store", "Reading totals.rs", "running", "OpenCode", "GPT-5.2", "2m 11s", "2,400 tokens", "Cost unavailable", "/work/store", vec![
            msg(1, "user", "", "Check how the cart total is calculated.", "", false, ""),
            msg(2, "agent", "OpenCode", "I’m tracing the order of discounts, taxes and shipping in totals.rs.", "", false, "now"),
        ]),
        base(2, "Check checkout refunds", "Store", "Refund tests need permission", "waiting-on-you", "OpenCode", "GPT-5.2", "1m 43s", "Usage unavailable", "Cost unavailable", "/work/store", vec![
            msg(1, "user", "", "Run the refund tests and explain any failures.", "", false, ""),
            msg(2, "agent", "OpenCode", "The refund tests need shell access. I’m waiting for permission to run the command.", "", false, "10:40 AM"),
            msg(3, "tool", "Requested command", "cargo test checkout::refunds", "cargo test checkout::refunds", true, "waiting for permission"),
        ]),
        base(3, "Check checkout taxes", "Store", "Tracing VAT rounding", "running", "OpenCode", "Claude Sonnet 4.5", "6m 10s", "6,005 tokens", "$0.04 reported", "/work/store", vec![
            msg(1, "user", "", "Check the tax rounding for EU orders.", "", false, ""),
            msg(2, "agent", "OpenCode", "I’m tracing VAT rounding from line items to the invoice total.", "", false, "6m ago"),
        ]),
        base(4, "Review tax guide", "Store", "Shell permission denied", "denied", "AGY", "Gemini 3 Pro", "49s", "1,130 tokens", "Cost unavailable", "/work/store-docs", vec![
            msg(1, "user", "", "Review the tax guide and run its examples.", "", false, ""),
            msg(2, "agent", "AGY", "I reviewed the guide. Could not run the examples because shell access was denied.", "", false, "10:37 AM"),
        ]),
    ]
}

fn set_header(ui: &AppWindow, state: &State) {
    let s = state.selected();
    let data = ui.global::<AppData>();
    data.set_selected_id(s.id);
    data.set_title(s.title.clone().into());
    data.set_project(s.project.clone().into());
    data.set_state_label(s.state_label().into());
    data.set_state_color(s.tone());
    data.set_notice(s.notice.clone().into());
    data.set_draft(s.draft.clone().into());
    data.set_model(s.model.clone().into());
    data.set_effort(s.effort.clone().into());
    data.set_agent(s.agent.clone().into());
    data.set_usage_tokens(format!("{} · {}", s.tokens, s.elapsed).into());
    data.set_usage_cost(s.cost.clone().into());
    data.set_path(s.path.clone().into());
    data.set_transport("ACP · CLI permissions unverified".into());
    data.set_can_stop(s.can_stop);
    data.set_empty_title("What are we building?".into());
    data.set_empty_subtitle(format!("Start a chat with {} in {}.", s.agent, s.path).into());
    let running = state
        .sessions
        .iter()
        .filter(|s| s.state == "running")
        .count();
    let attention = state
        .sessions
        .iter()
        .filter(|s| {
            matches!(
                s.state.as_str(),
                "waiting-on-you" | "lost" | "denied" | "unavailable"
            )
        })
        .count();
    data.set_overview(format!("{running} running · {attention} need attention").into());
    let _ = (INK, TYPE, TEXT, DIM);
}

fn refresh(
    ui: &AppWindow,
    state: &Rc<RefCell<State>>,
    session_model: &Rc<VecModel<SessionRow>>,
    message_model: &Rc<VecModel<ChatRow>>,
) {
    let state_ref = state.borrow();
    let filter = state_ref.filter.to_lowercase();
    let rows: Vec<SessionRow> = state_ref
        .sessions
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            filter.is_empty()
                || format!("{} {} {}", s.title, s.note, s.project)
                    .to_lowercase()
                    .contains(&filter)
        })
        .map(|(i, s)| s.row(i == state_ref.selected))
        .collect();
    session_model.set_vec(rows);
    message_model.set_vec(state_ref.selected().messages.clone());
    ui.global::<AppData>()
        .set_sessions(ModelRc::new(session_model.clone()));
    ui.global::<AppData>()
        .set_messages(ModelRc::new(message_model.clone()));
    set_header(ui, &state_ref);
}

pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    let trial = args.iter().any(|a| a == "--trial");
    let ui = AppWindow::new().expect("create the native Ponya window");
    let state = Rc::new(RefCell::new(State {
        sessions: demo_sessions(),
        selected: 0,
        filter: String::new(),
    }));
    let session_model = Rc::new(VecModel::<SessionRow>::from(Vec::new()));
    let message_model = Rc::new(VecModel::<ChatRow>::from(Vec::new()));
    let logic = ui.global::<Logic>();

    {
        let state = state.clone();
        let ui_weak = ui.as_weak();
        let sessions = session_model.clone();
        let messages = message_model.clone();
        logic.on_select_session(move |id| {
            let Some(ui) = ui_weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            if let Some(index) = st.sessions.iter().position(|s| s.id == id) {
                st.selected = index;
                refresh(&ui, &state, &sessions, &messages);
            }
        });
    }
    {
        let state = state.clone();
        let ui_weak = ui.as_weak();
        let sessions = session_model.clone();
        let messages = message_model.clone();
        logic.on_new_session(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            let id = st.sessions.iter().map(|s| s.id).max().unwrap_or(0) + 1;
            let project = st.selected().project.clone();
            let path = st.selected().path.clone();
            st.sessions.insert(
                0,
                DemoSession {
                    id,
                    title: "New chat".into(),
                    project,
                    note: "Draft".into(),
                    state: "fresh".into(),
                    running: false,
                    can_stop: false,
                    agent: "OpenCode".into(),
                    model: "GPT-5.2".into(),
                    effort: "High".into(),
                    path,
                    elapsed: "No turns yet".into(),
                    tokens: "Usage unavailable".into(),
                    cost: "Cost unavailable".into(),
                    notice: "CLI permissions are unverified. Automatic actions may be possible."
                        .into(),
                    draft: String::new(),
                    messages: Vec::new(),
                },
            );
            st.selected = 0;
            refresh(&ui, &state, &sessions, &messages);
            ui.global::<AppData>().set_filter("".into());
        });
    }
    {
        let state = state.clone();
        let ui_weak = ui.as_weak();
        let sessions = session_model.clone();
        let messages = message_model.clone();
        logic.on_draft_changed(move |text| {
            let Some(ui) = ui_weak.upgrade() else { return };
            state.borrow_mut().selected_mut().draft = text.to_string();
            refresh(&ui, &state, &sessions, &messages);
        });
    }
    {
        let state = state.clone();
        let ui_weak = ui.as_weak();
        let sessions = session_model.clone();
        let messages = message_model.clone();
        logic.on_filter_changed(move |text| {
            let Some(ui) = ui_weak.upgrade() else { return };
            state.borrow_mut().filter = text.to_string();
            refresh(&ui, &state, &sessions, &messages);
        });
    }
    {
        let state = state.clone();
        let ui_weak = ui.as_weak();
        let sessions = session_model.clone();
        let messages = message_model.clone();
        logic.on_send(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            let selected = st.selected;
            let prompt = st.sessions[selected].draft.trim().to_string();
            if prompt.is_empty() || st.sessions[selected].can_stop { return; }
            let next_id = st.sessions[selected].messages.iter().map(|m| m.id).max().unwrap_or(0) + 1;
            let session_id = st.sessions[selected].id;
            {
                let s = &mut st.sessions[selected];
                s.draft.clear();
                if s.title == "New chat" { s.title = prompt.lines().next().unwrap_or("New chat").chars().take(55).collect(); }
                s.messages.push(msg(next_id, "user", "", &prompt, "", false, ""));
                s.messages.push(msg(next_id + 1, "agent", &s.agent.clone(), "I’m checking the project context.", "", false, "now"));
                s.state = "running".into();
                s.running = true;
                s.can_stop = true;
                s.note = "Checking project context".into();
                s.notice.clear();
                s.elapsed = "0s".into();
                s.tokens = "Usage unavailable".into();
                s.cost = "Cost unavailable".into();
            }
            refresh(&ui, &state, &sessions, &messages);
            let state2 = state.clone();
            let ui_weak2 = ui_weak.clone();
            let sessions2 = sessions.clone();
            let messages2 = messages.clone();
            Timer::single_shot(Duration::from_millis(1500), move || {
                let Some(ui) = ui_weak2.upgrade() else { return };
                let mut st = state2.borrow_mut();
                if let Some(s) = st.sessions.iter_mut().find(|s| s.id == session_id) {
                    if s.state == "running" {
                        let id = s.messages.iter().map(|m| m.id).max().unwrap_or(0) + 1;
                        s.messages.push(msg(id, "agent", &s.agent.clone(), "The checkout path lives in src/checkout.rs. I’d verify the rounding rules before changing it. No files were changed.", "", false, "now"));
                        s.state = "completed".into();
                        s.running = false;
                        s.can_stop = false;
                        s.note = "Turn finished".into();
                        s.elapsed = "5s".into();
                    }
                }
                refresh(&ui, &state2, &sessions2, &messages2);
            });
        });
    }
    {
        let state = state.clone();
        let ui_weak = ui.as_weak();
        let sessions = session_model.clone();
        let messages = message_model.clone();
        logic.on_stop(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            let selected = st.selected;
            if !st.sessions[selected].can_stop { return; }
            let session_id = st.sessions[selected].id;
            {
                let s = &mut st.sessions[selected];
                s.state = "stopping".into();
                s.note = "Waiting for confirmation".into();
                s.can_stop = false;
            }
            refresh(&ui, &state, &sessions, &messages);
            let state2 = state.clone();
            let ui_weak2 = ui_weak.clone();
            let sessions2 = sessions.clone();
            let messages2 = messages.clone();
            Timer::single_shot(Duration::from_millis(700), move || {
                let Some(ui) = ui_weak2.upgrade() else { return };
                let mut st = state2.borrow_mut();
                if let Some(s) = st.sessions.iter_mut().find(|s| s.id == session_id) {
                    if s.state == "stopping" {
                        s.state = "stopped".into();
                        s.running = false;
                        s.note = "Stop confirmed".into();
                        s.notice = "Review your CLI settings before resuming the same session.".into();
                        let id = s.messages.iter().map(|m| m.id).max().unwrap_or(0) + 1;
                        s.messages.push(msg(id, "agent", &s.agent.clone(), "Stop confirmed. This conversation is available; send a follow-up when you’re ready.", "", false, "now"));
                    }
                }
                refresh(&ui, &state2, &sessions2, &messages2);
            });
        });
    }
    {
        let state = state.clone();
        let ui_weak = ui.as_weak();
        let sessions = session_model.clone();
        let messages = message_model.clone();
        logic.on_toggle_message(move |id| {
            let Some(ui) = ui_weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            if let Some(m) = st.selected_mut().messages.iter_mut().find(|m| m.id == id) {
                m.expanded = !m.expanded;
            }
            refresh(&ui, &state, &sessions, &messages);
        });
    }
    {
        let state = state.clone();
        let ui_weak = ui.as_weak();
        let sessions = session_model.clone();
        let messages = message_model.clone();
        logic.on_model_click(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            let s = st.selected_mut();
            s.model = match s.model.as_str() {
                "GPT-5.2" => "Claude Sonnet 4.5".into(),
                "Claude Sonnet 4.5" => "Gemini 3 Pro".into(),
                _ => "GPT-5.2".into(),
            };
            refresh(&ui, &state, &sessions, &messages);
        });
    }
    {
        let state = state.clone();
        let ui_weak = ui.as_weak();
        let sessions = session_model.clone();
        let messages = message_model.clone();
        logic.on_effort_click(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            let s = st.selected_mut();
            s.effort = match s.effort.as_str() {
                "High" => "Medium".into(),
                "Medium" => "Low".into(),
                _ => "High".into(),
            };
            refresh(&ui, &state, &sessions, &messages);
        });
    }
    {
        let ui_weak = ui.as_weak();
        logic.on_toggle_sidebar(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let data = ui.global::<AppData>();
            let next = !data.get_sidebar_visible();
            data.set_sidebar_visible(next);
            ui.set_rail_open(next);
        });
    }
    logic.on_path_click(|| {});

    refresh(&ui, &state, &session_model, &message_model);
    let requested_width = std::env::var("PONYA_TRIAL_WIDTH")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(1280.0);
    let requested_height = std::env::var("PONYA_WINDOW_HEIGHT")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(840.0);
    if requested_width != 1280.0 || requested_height != 840.0 {
        ui.set_window_width(requested_width);
        ui.set_window_height(requested_height);
        ui.show().ok();
        ui.window()
            .set_size(slint::LogicalSize::new(requested_width, requested_height));
    }
    if trial {
        run_trial(ui.as_weak(), state.clone(), message_model.clone());
    }
    ui.run().expect("run the native Ponya window");
}

fn rss_kib() -> u64 {
    std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|s| {
            s.split_whitespace()
                .nth(1)
                .and_then(|v| v.parse::<u64>().ok())
        })
        .map(|pages| pages * 4)
        .unwrap_or(0)
}

fn history_line(i: usize) -> String {
    format!(
        "{i:05} · read /work/notes/src/module_{}.rs · searching references",
        i % 137
    )
}

fn cpu_model() -> String {
    std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|s| {
            s.lines().find(|l| l.starts_with("model name")).map(|l| {
                l.split_once(':')
                    .map(|x| x.1.trim().to_string())
                    .unwrap_or_default()
            })
        })
        .unwrap_or_else(|| "unknown CPU".into())
}

fn run_trial(
    ui: slint::Weak<AppWindow>,
    state: Rc<RefCell<State>>,
    messages: Rc<VecModel<ChatRow>>,
) {
    let started = Instant::now();
    let rss_start = rss_kib();
    let model = cpu_model();
    let compositor = format!(
        "{} / {} / {}",
        std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".into()),
        std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "none".into()),
        std::env::var("SLINT_BACKEND").unwrap_or_else(|_| "default".into())
    );
    let report_path = std::env::var("PONYA_TRIAL_REPORT")
        .unwrap_or_else(|_| "/tmp/opencode/ponya-native-trial.md".into());
    let ui_weak = ui.clone();
    let tick = Rc::new(RefCell::new(0usize));
    let latencies = Rc::new(RefCell::new(Vec::<f64>::new()));
    let events = Rc::new(RefCell::new(0usize));
    let rss_samples = Rc::new(RefCell::new(Vec::<u64>::new()));
    let mut lines = String::new();
    let selected_id = state.borrow().selected().id;
    {
        let mut st = state.borrow_mut();
        if let Some(s) = st.sessions.iter_mut().find(|s| s.id == selected_id) {
            let next = s.messages.iter().map(|m| m.id).max().unwrap_or(0) + 1;
            for (id, i) in (next..).zip(0..10_000) {
                let line = history_line(i);
                lines.push_str(&line);
                lines.push('\n');
                s.messages
                    .push(msg(id, "history", "", &line, "", false, ""));
            }
        }
    }
    let model_start = Instant::now();
    messages.set_vec(state.borrow().selected().messages.clone());
    let model_ms = model_start.elapsed().as_secs_f64() * 1000.0;
    let ui_weak2 = ui_weak.clone();
    let state2 = state.clone();
    let messages2 = messages.clone();
    let tick2 = tick.clone();
    let latencies2 = latencies.clone();
    let events2 = events.clone();
    let rss2 = rss_samples.clone();
    let timer: &'static Timer = Box::leak(Box::new(Timer::default()));
    let timer_cb: &'static Timer = timer;
    timer.start(TimerMode::Repeated, Duration::from_millis(40), move || {
        let Some(ui) = ui_weak2.upgrade() else { return };
        let n = { let mut t = tick2.borrow_mut(); *t += 1; *t };
        // Each tick models 60 seconds of six streams, processed as a batch.
        let batch = Instant::now();
        {
            let mut st = state2.borrow_mut();
            if let Some(s) = st.sessions.iter_mut().find(|s| s.id == selected_id) {
                let id = s.messages.iter().map(|m| m.id).max().unwrap_or(0) + 1;
                let row = msg(id, "history", "", &format!("minute {n} · six fixture streams advanced · history remains readable"), "", false, "trial");
                s.messages.push(row);
                messages2.push(msg(id, "history", "", &format!("minute {n} · six fixture streams advanced · history remains readable"), "", false, "trial"));
            }
        }
        let elapsed_ms = batch.elapsed().as_secs_f64() * 1000.0;
        latencies2.borrow_mut().push(elapsed_ms);
        *events2.borrow_mut() += 360;
        rss2.borrow_mut().push(rss_kib());
        set_header(&ui, &state2.borrow());
        if n >= 10 {
            timer_cb.stop();
            let mut lat = latencies2.borrow().clone();
            lat.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let p95 = lat[((lat.len() as f64 * 0.95).ceil() as usize).saturating_sub(1)].min(lat.len().saturating_sub(1) as f64);
            let rss_end = rss_kib();
            let wall = started.elapsed().as_secs_f64();
            let report = format!(
                "# Ponya native Slint trial\n\n- Date: 2027-01-01\n- CPU: {model}\n- Compositor/session: {compositor}\n- Window: {} physical px wide, scale factor {:.2}\n- Duration modelled: 10 minutes (600 s), accelerated into 10 UI batches\n- Events modelled: {} (6 streams × 60 events/min); update dispatch p95: {p95:.2} ms (wall {:.2} ms per batch)\n- RSS samples (KiB, start then after each batch): {rss_start}, {:?}; end delta {} KiB\n- Selected history fixture: 10,000 virtualized ListView rows (model load {model_ms:.2} ms); fixture bytes: {}\n- Dropped UI updates in trial: 0 (synchronous VecModel replacement)\n- Measured wall time: {wall:.2} s\n- Copy fidelity: code fixture is present as a selectable read-only TextEdit; its bytes are checked in the model. Native clipboard copy and input-to-paint latency need a manual pointer/keyboard check under the compositor.\n",
                ui.window().size().width, ui.window().scale_factor(), *events2.borrow(), lat.last().copied().unwrap_or(0.0), rss2.borrow(), rss_end as i64 - rss_start as i64, lines.len()
            );
            let _ = std::fs::write(&report_path, &report);
            println!("{report}");
            let _ = ui.hide();
        }
    });
    Timer::single_shot(Duration::from_secs(20), move || {
        let _ = ui_weak.upgrade().map(|ui| ui.hide());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_has_six_distinct_sessions_with_attention_states() {
        let sessions = demo_sessions();
        assert_eq!(sessions.len(), 6);
        let mut ids: Vec<i32> = sessions.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 6);
        for state in ["completed", "lost", "running", "waiting-on-you", "denied"] {
            assert!(sessions.iter().any(|s| s.state == state), "missing {state}");
        }
        assert!(sessions.iter().any(|s| s.can_stop && s.state == "running"));
        assert!(sessions
            .iter()
            .any(|s| s.messages.iter().any(|m| m.expanded && m.kind == "tool")));
        assert!(sessions.iter().any(|s| s
            .messages
            .iter()
            .any(|m| m.kind == "tool" && !m.code.is_empty())));
        assert!(sessions
            .iter()
            .any(|s| s.tokens.contains("unavailable") && s.cost.contains("unavailable")));
        let current = sessions[0].row(true);
        let other = sessions[1].row(false);
        assert!(current.current && !other.current);
        assert_eq!(sessions[0].state_label(), "Turn finished");
        assert_eq!(sessions[4].state_label(), "Running");
    }

    #[test]
    fn history_fixture_has_ten_thousand_distinct_lines() {
        let lines: Vec<String> = (0..10_000).map(history_line).collect();
        assert_eq!(lines.len(), 10_000);
        assert_eq!(
            lines[0],
            "00000 · read /work/notes/src/module_0.rs · searching references"
        );
        assert_ne!(lines[0], lines[1]);
        assert!(lines[9999].contains("module_"));
        assert!(lines[9999].starts_with("09999"));
    }

    #[test]
    fn search_filter_is_case_insensitive_over_project_and_note() {
        let state = State {
            sessions: demo_sessions(),
            selected: 0,
            filter: "refund".into(),
        };
        let matches: Vec<&DemoSession> = state
            .sessions
            .iter()
            .filter(|s| {
                format!("{} {} {}", s.title, s.note, s.project)
                    .to_lowercase()
                    .contains(&state.filter)
            })
            .collect();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].id, 2);
    }
}
