//! Ponya desktop entry point. `--demo` uses the core with an in-process demo
//! adapter; `--demo-ui`/`--trial` keep the original Slint prototype trial.

slint::include_modules!();

mod controller;
mod demo;
mod prototype;

use controller::{Controller, ViewModel};
use ponya_core::adapter::Adapter;
use ponya_core::api::Error;
use ponya_core::{Core, SystemClock};
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

fn apply_view(
    ui: &AppWindow,
    view: &ViewModel,
    sessions: &Rc<VecModel<SessionRow>>,
    messages: &Rc<VecModel<ChatRow>>,
) {
    sessions.set_vec(view.sessions.clone());
    messages.set_vec(view.messages.clone());
    let data = ui.global::<AppData>();
    data.set_sessions(ModelRc::new(sessions.clone()));
    data.set_messages(ModelRc::new(messages.clone()));
    data.set_selected_id(view.selected_id);
    data.set_title(view.title.clone().into());
    data.set_project(view.project.clone().into());
    data.set_state_label(view.state_label.clone().into());
    data.set_state_color(view.state_color);
    data.set_notice(view.notice.clone().into());
    data.set_draft(view.draft.clone().into());
    data.set_model(view.model.clone().into());
    data.set_effort(view.effort.clone().into());
    data.set_agent(view.agent.clone().into());
    data.set_usage_tokens(view.usage_tokens.clone().into());
    data.set_usage_cost(view.usage_cost.clone().into());
    data.set_path(view.path.clone().into());
    data.set_can_stop(view.can_stop);
    data.set_new_output(view.new_output);
    data.set_can_reconcile(view.can_reconcile);
    data.set_privacy_open(view.privacy_open);
    data.set_privacy_title(view.privacy_title.clone().into());
    data.set_privacy_summary(view.privacy_summary.clone().into());
    data.set_privacy_can_confirm(view.privacy_can_confirm);
    data.set_overview(view.overview.clone().into());
    data.set_filter(view.filter.clone().into());
    data.set_empty_title(view.empty_title.clone().into());
    data.set_empty_subtitle(view.empty_subtitle.clone().into());
}

fn run_core(core: Core) -> Result<(), Error> {
    let controller = Rc::new(RefCell::new(Controller::new(core)?));
    let ui = AppWindow::new()
        .map_err(|_| Error::SetupFailed("could not create the native window".into()))?;
    let sessions = Rc::new(VecModel::<SessionRow>::from(Vec::new()));
    let messages = Rc::new(VecModel::<ChatRow>::from(Vec::new()));
    let refresh = {
        let controller = controller.clone();
        let weak = ui.as_weak();
        let sessions = sessions.clone();
        let messages = messages.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                let view = controller.borrow_mut().view();
                apply_view(&ui, &view, &sessions, &messages);
            }
        }
    };
    {
        let controller = controller.clone();
        let weak = ui.as_weak();
        let sessions = sessions.clone();
        let messages = messages.clone();
        ui.global::<Logic>().on_select_session(move |id| {
            let Some(ui) = weak.upgrade() else { return };
            controller.borrow_mut().select_session(id);
            let view = controller.borrow_mut().view();
            apply_view(&ui, &view, &sessions, &messages);
        });
    }
    {
        let controller = controller.clone();
        let weak = ui.as_weak();
        let sessions = sessions.clone();
        let messages = messages.clone();
        ui.global::<Logic>().on_new_session(move || {
            let Some(ui) = weak.upgrade() else { return };
            controller.borrow_mut().new_chat();
            let view = controller.borrow_mut().view();
            apply_view(&ui, &view, &sessions, &messages);
        });
    }
    {
        let controller = controller.clone();
        ui.global::<Logic>().on_draft_changed(move |text| {
            controller.borrow_mut().draft_changed(text.to_string());
        });
    }
    {
        let controller = controller.clone();
        let weak = ui.as_weak();
        let sessions = sessions.clone();
        let messages = messages.clone();
        ui.global::<Logic>().on_filter_changed(move |text| {
            let Some(ui) = weak.upgrade() else { return };
            controller.borrow_mut().filter_changed(text.to_string());
            let view = controller.borrow_mut().view();
            apply_view(&ui, &view, &sessions, &messages);
        });
    }
    {
        let controller = controller.clone();
        let weak = ui.as_weak();
        let sessions = sessions.clone();
        let messages = messages.clone();
        ui.global::<Logic>().on_send(move || {
            let _ = controller.borrow_mut().send();
            if let Some(ui) = weak.upgrade() {
                let view = controller.borrow_mut().view();
                apply_view(&ui, &view, &sessions, &messages);
            }
        });
    }
    {
        let controller = controller.clone();
        let weak = ui.as_weak();
        let sessions = sessions.clone();
        let messages = messages.clone();
        ui.global::<Logic>().on_stop(move || {
            let _ = controller.borrow_mut().stop();
            if let Some(ui) = weak.upgrade() {
                let view = controller.borrow_mut().view();
                apply_view(&ui, &view, &sessions, &messages);
            }
        });
    }
    {
        let controller = controller.clone();
        let weak = ui.as_weak();
        let sessions = sessions.clone();
        let messages = messages.clone();
        ui.global::<Logic>().on_toggle_message(move |id| {
            let Some(ui) = weak.upgrade() else { return };
            controller.borrow_mut().toggle_message(id);
            let view = controller.borrow_mut().view();
            apply_view(&ui, &view, &sessions, &messages);
        });
    }
    {
        let controller = controller.clone();
        let weak = ui.as_weak();
        let sessions = sessions.clone();
        let messages = messages.clone();
        ui.global::<Logic>().on_model_click(move || {
            let _ = controller.borrow_mut().cycle_model();
            if let Some(ui) = weak.upgrade() {
                let view = controller.borrow_mut().view();
                apply_view(&ui, &view, &sessions, &messages);
            }
        });
    }
    {
        let controller = controller.clone();
        let weak = ui.as_weak();
        let sessions = sessions.clone();
        let messages = messages.clone();
        ui.global::<Logic>().on_effort_click(move || {
            let _ = controller.borrow_mut().cycle_effort();
            if let Some(ui) = weak.upgrade() {
                let view = controller.borrow_mut().view();
                apply_view(&ui, &view, &sessions, &messages);
            }
        });
    }
    {
        let controller = controller.clone();
        let weak = ui.as_weak();
        let sessions = sessions.clone();
        let messages = messages.clone();
        ui.global::<Logic>().on_reconcile(move || {
            let _ = controller.borrow_mut().reconcile();
            if let Some(ui) = weak.upgrade() {
                let view = controller.borrow_mut().view();
                apply_view(&ui, &view, &sessions, &messages);
            }
        });
    }
    {
        let controller = controller.clone();
        let weak = ui.as_weak();
        let sessions = sessions.clone();
        let messages = messages.clone();
        ui.global::<Logic>().on_open_privacy(move || {
            let _ = controller.borrow_mut().open_privacy();
            if let Some(ui) = weak.upgrade() {
                let view = controller.borrow_mut().view();
                apply_view(&ui, &view, &sessions, &messages);
            }
        });
    }
    {
        let controller = controller.clone();
        let weak = ui.as_weak();
        let sessions = sessions.clone();
        let messages = messages.clone();
        ui.global::<Logic>().on_confirm_privacy(move || {
            let _ = controller.borrow_mut().confirm_privacy();
            if let Some(ui) = weak.upgrade() {
                let view = controller.borrow_mut().view();
                apply_view(&ui, &view, &sessions, &messages);
            }
        });
    }
    {
        let controller = controller.clone();
        let weak = ui.as_weak();
        let sessions = sessions.clone();
        let messages = messages.clone();
        ui.global::<Logic>().on_cancel_privacy(move || {
            controller.borrow_mut().cancel_privacy();
            if let Some(ui) = weak.upgrade() {
                let view = controller.borrow_mut().view();
                apply_view(&ui, &view, &sessions, &messages);
            }
        });
    }
    ui.global::<Logic>().on_path_click(|| {});
    {
        let controller = controller.clone();
        let weak = ui.as_weak();
        let sessions = sessions.clone();
        let messages = messages.clone();
        ui.global::<Logic>().on_jump_latest(move || {
            controller.borrow_mut().jump_to_latest();
            if let Some(ui) = weak.upgrade() {
                let view = controller.borrow_mut().view();
                apply_view(&ui, &view, &sessions, &messages);
            }
        });
    }
    ui.global::<Logic>().on_toggle_sidebar(|| {});
    refresh();
    let width = std::env::var("PONYA_WINDOW_WIDTH")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(1280.0);
    let height = std::env::var("PONYA_WINDOW_HEIGHT")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(840.0);
    if width != 1280.0 || height != 840.0 {
        ui.set_window_width(width);
        ui.set_window_height(height);
        ui.show().ok();
        ui.window().set_size(slint::LogicalSize::new(width, height));
    }
    // Poll committed projections on the UI thread. Only re-apply when something
    // visible changed so typing focus and selection stay where the user left them.
    let last_signature = Rc::new(RefCell::new(String::new()));
    let timer = Timer::default();
    {
        let weak = ui.as_weak();
        let controller = controller.clone();
        let sessions = sessions.clone();
        let messages = messages.clone();
        let last_signature = last_signature.clone();
        timer.start(TimerMode::Repeated, Duration::from_millis(180), move || {
            let Some(ui) = weak.upgrade() else { return };
            let view = controller.borrow_mut().view();
            let signature = view.signature();
            if *last_signature.borrow() != signature {
                apply_view(&ui, &view, &sessions, &messages);
                *last_signature.borrow_mut() = signature;
            }
        });
    }
    let _keep_timer = timer;
    ui.run()
        .map_err(|_| Error::SetupFailed("the native event loop ended with an error".into()))
}

fn demo_core() -> Result<Core, Error> {
    let root = std::env::temp_dir().join(format!("ponya-desktop-demo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let state = root.join("state");
    let store = root.join("store");
    let notes = root.join("notes");
    std::fs::create_dir_all(&store)
        .map_err(|_| Error::Store("could not create the demo workspace".into()))?;
    std::fs::create_dir_all(&notes)
        .map_err(|_| Error::Store("could not create the demo workspace".into()))?;
    let adapters: Vec<Arc<dyn Adapter>> =
        vec![demo::DemoAdapter::opencode(), demo::DemoAdapter::agy()];
    let core = Core::open_with_registry(
        &state,
        demo::demo_presets(),
        adapters,
        Arc::new(SystemClock),
    )?;
    core.save_project_sync(None, "Store".into(), store)?;
    core.save_project_sync(None, "Notes".into(), notes)?;
    Ok(core)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args
        .iter()
        .any(|arg| arg == "--demo-ui" || arg == "--trial")
    {
        prototype::run();
        return;
    }
    let core = if args.iter().any(|arg| arg == "--demo") {
        match demo_core() {
            Ok(core) => core,
            Err(error) => {
                eprintln!("Ponya could not open the demo workspace: {error}");
                std::process::exit(1);
            }
        }
    } else {
        let state_dir: PathBuf = match ponya_core::store::Store::default_state_dir() {
            Ok(path) => path,
            Err(error) => {
                eprintln!("Ponya cannot locate its state directory: {error}");
                std::process::exit(1);
            }
        };
        match Core::open_sync(&state_dir) {
            Ok(core) => core,
            Err(error) => {
                eprintln!("Ponya could not open its local workspace: {error}");
                std::process::exit(1);
            }
        }
    };
    if let Err(error) = run_core(core) {
        eprintln!("Ponya could not start: {error}");
        std::process::exit(1);
    }
}
