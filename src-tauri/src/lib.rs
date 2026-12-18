pub mod collector;
pub mod commands;
pub mod config;
pub mod focus;
pub mod installer;
pub mod packs;
pub mod state;
pub mod terminate;
pub mod tray;
pub mod updater;
pub mod windows;

use collector::event::AgentEvent;
use config::{config_path, positions_path, Config};
use packs::{load_pack, Manifest};
use state::store::{Change, Store};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{Emitter, EventTarget, Manager};
use tokio::sync::{mpsc, watch};
use windows::manager::Placement;
use windows::positions::Positions;

/// Host id for sessions observed on this machine.
pub const LOCAL_HOST: &str = "local";

pub struct App {
    pub config: Mutex<Config>,
    pub store: Mutex<Store>,
    pub positions: Mutex<Positions>,
    pub placement: Mutex<Placement>,
    /// agents whose sprite the user hid (keys); cleared when the agent goes away
    pub hidden: Mutex<std::collections::HashSet<String>>,
    /// the same set on disk, so dismissed sprites stay away after a restart
    pub dismissed: Mutex<windows::dismissed::Dismissed>,
    /// agents whose sprite is hidden because the session has been idle too long; they come back on activity
    pub idle_hidden: Mutex<std::collections::HashSet<String>>,
    pub wanderers: Mutex<windows::wander::Wanderers>,
    /// permission prompts held for the bubble, and how long to hold them
    pub parked: Arc<collector::hooks_server::Parked>,
    pub permission_wait: Arc<Mutex<Duration>>,
    /// None when no valid pack could be loaded: the app keeps running, sprites just don't render.
    pub manifest: Mutex<Option<Manifest>>,
    pub packs_root: PathBuf,
    pub host: String,
    pub poll_error: watch::Receiver<Option<String>>,
    pub server_error: watch::Sender<Option<String>>,
    pub pack_warning: watch::Sender<Option<String>>,
    /// where the self-update stands (the tray and the Settings window read it) and the update found, ready to install
    pub update: watch::Sender<updater::UpdateState>,
    pub pending_update: Mutex<Option<tauri_plugin_updater::Update>>,
}

impl App {
    /// First active warning (hooks server, poller, pack), for the tray tooltip.
    pub fn first_warning(&self) -> Option<String> {
        let server = self.server_error.borrow().clone();
        let poll = self.poll_error.borrow().clone();
        let pack = self.pack_warning.borrow().clone();
        server.or(poll).or(pack)
    }
}

/// Where packs live inside the bundle's resource dir; must match the target of the
/// `bundle.resources` map in tauri.conf.json (checked by a test).
pub const PACKS_RESOURCE_DIR: &str = "assets/packs";

fn packs_root(handle: &tauri::AppHandle) -> PathBuf {
    // debug builds read the repo's packs directly; release builds only use the bundled resources
    if cfg!(debug_assertions) {
        let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../assets/packs");
        if dev.is_dir() { return dev; }
    }
    match handle.path().resource_dir() {
        Ok(r) => r.join(PACKS_RESOURCE_DIR),
        Err(e) => { log::error!("no resource dir: {e}"); PathBuf::from(PACKS_RESOURCE_DIR) }
    }
}

/// Load the configured pack, falling back to `default`. Never panics: returns the manifest (if any),
/// the pack name actually in use, and a warning for the tray/settings when something went wrong.
pub fn load_initial_pack(root: &Path, pack: &str) -> (Option<Manifest>, String, Option<String>) {
    match load_pack(&root.join(pack)) {
        Ok(m) => (Some(m), pack.to_string(), None),
        Err(e) if pack != "default" => {
            log::warn!("pack {pack} invalid ({e}), falling back to default");
            match load_pack(&root.join("default")) {
                Ok(m) => (Some(m), "default".into(), Some(format!("pack {pack} is invalid, using default"))),
                Err(e2) => {
                    log::error!("default pack invalid too ({e2}); sprites disabled");
                    (None, pack.to_string(), Some(format!("no valid pack in {}", root.display())))
                }
            }
        }
        Err(e) => {
            log::error!("default pack invalid ({e}); sprites disabled");
            (None, pack.to_string(), Some(format!("default pack is invalid in {}", root.display())))
        }
    }
}

pub fn run() {
    env_logger::init();
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let _guard = rt.enter();

    tauri::Builder::default()
        // must be the first plugin: a second launch just opens the settings of the running one
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::open_settings(app)))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .setup(move |app| {
            // tray pet: no Dock icon, no Cmd-Tab entry
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let handle = app.handle().clone();
            let mut cfg = Config::load(&config_path());
            let root = packs_root(&handle);
            let (manifest, pack, pack_warn) = load_initial_pack(&root, &cfg.pack);
            let manifest = manifest.map(|m| windows::manager::effective_manifest(&m, cfg.size, cfg.show_name));
            cfg.pack = pack;
            let _ = cfg.save(&config_path());
            // Sessions collected on this machine use a fixed host id: the OS hostname changes with the
            // network (Mac.lan vs name.local) and positions are keyed by host, so sprites would get lost.
            // Remote hosts (future multi-PC) carry their own id in the events they send.
            let host = LOCAL_HOST.to_string();

            let (tx, mut rx) = mpsc::channel::<AgentEvent>(256);
            let (err_tx, err_rx) = watch::channel(None);

            let dismissed = windows::dismissed::Dismissed::load(config::dismissed_path(), windows::dismissed::now_secs());
            let state = Arc::new(App {
                config: Mutex::new(cfg.clone()), store: Mutex::new(Store::new()),
                positions: Mutex::new(Positions::load(positions_path())),
                placement: Mutex::new(Placement::default()),
                hidden: Mutex::new(dismissed.keys()), dismissed: Mutex::new(dismissed), idle_hidden: Mutex::new(Default::default()),
                wanderers: Mutex::new(windows::wander::Wanderers::default()),
                parked: Arc::new(collector::hooks_server::Parked::default()),
                permission_wait: Arc::new(Mutex::new(Duration::from_secs(cfg.permission_wait_secs as u64))),
                manifest: Mutex::new(manifest), packs_root: root, host: host.clone(), poll_error: err_rx,
                server_error: watch::channel(None).0, pack_warning: watch::channel(pack_warn).0,
                update: watch::channel(updater::UpdateState::Idle).0, pending_update: Mutex::new(None),
            });
            app.manage(state.clone());

            tray::build(&handle)?;
            tray::refresh_warning(&handle, &state);

            let addr = cfg.bind_addr();
            let (h2, t2, tx2, st2) = (host.clone(), cfg.token.clone(), tx.clone(), state.clone());
            let (parked, wait) = (state.parked.clone(), state.permission_wait.clone());
            tauri::async_runtime::spawn(async move {
                match collector::hooks_server::serve(addr, h2, t2, tx2, parked, wait).await {
                    Ok(a) => log::info!("hooks server on {a}"),
                    Err(e) => {
                        log::error!("hooks server failed to bind {addr}: {e}");
                        let owner = if e.kind() == std::io::ErrorKind::AddrInUse { collector::port_owner::find_owner(addr.port()) } else { None };
                        st2.server_error.send_replace(Some(collector::port_owner::bind_failure_message(&addr.to_string(), &e.to_string(), owner)));
                    }
                }
            });
            collector::poller::spawn_poller(host.clone(), cfg.claude_path.clone(), tx.clone(), err_tx);

            // Keep our hooks registered: tops up an install from an older version at launch and restores
            // them when another tool rewrites settings.json (only if the user connected them).
            let (st4, sp) = (state.clone(), installer::default_settings_path());
            tauri::async_runtime::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_secs(30));
                loop {
                    tick.tick().await;
                    let cfg = st4.config.lock().unwrap().clone();
                    let current = std::fs::read_to_string(&sp).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
                    if installer::needs_repair(cfg.hooks_wanted, current.as_ref(), &cfg.hook_url()) {
                        match installer::install(&sp, &cfg.hook_url(), &cfg.token) {
                            Ok(()) => { log::info!("hooks were missing from settings.json: restored"); }
                            Err(e) => log::warn!("cannot restore hooks: {e}"),
                        }
                    }
                    if !cfg.hooks_wanted && current.is_some_and(|v| installer::is_installed(&v, &cfg.hook_url())) {
                        let mut c = st4.config.lock().unwrap();
                        c.hooks_wanted = true;
                        let _ = c.save(&config_path());
                    }
                }
            });

            // look for a new release shortly after launch and every few hours (not in dev builds)
            if !cfg!(debug_assertions) {
                let (h3, st3) = (handle.clone(), state.clone());
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(updater::FIRST_CHECK_AFTER).await;
                    let mut tick = tokio::time::interval(Duration::from_secs(60));
                    let mut last = None;
                    loop {
                        tick.tick().await;
                        let enabled = st3.config.lock().unwrap().auto_update;
                        if updater::check_due(enabled, last, Instant::now(), updater::CHECK_EVERY) {
                            last = Some(Instant::now());
                            updater::check(&h3, &st3).await;
                        }
                    }
                });
            }

            // event loop: apply events, mirror windows, sweep gone agents, reflect warnings in the tray
            let st = state.clone();
            let (mut poll_rx, mut server_rx, mut pack_rx) =
                (st.poll_error.clone(), st.server_error.subscribe(), st.pack_warning.subscribe());
            let mut update_rx = st.update.subscribe();
            let mut update_label = updater::tray_label(&update_rx.borrow());
            tauri::async_runtime::spawn(async move {
                let mut sweep = tokio::time::interval(Duration::from_secs(1));
                let mut ticks: u64 = 0;
                loop {
                    tokio::select! {
                        Some(ev) = rx.recv() => {
                            let changes = st.store.lock().unwrap().apply(&ev);
                            mirror(&handle, &st, changes);
                        }
                        _ = sweep.tick() => {
                            let changes = st.store.lock().unwrap().sweep(Instant::now());
                            mirror(&handle, &st, changes);
                            wander_tick(&handle, &st);
                            ticks += 1;
                            if ticks % 30 == 0 { refresh_idle_hidden(&handle, &st); }
                        }
                        Ok(()) = poll_rx.changed() => tray::refresh_warning(&handle, &st),
                        Ok(()) = server_rx.changed() => tray::refresh_warning(&handle, &st),
                        Ok(()) = pack_rx.changed() => tray::refresh_warning(&handle, &st),
                        // rebuilding the menu closes it if it is open: only do it when its update entry changes
                        Ok(()) = update_rx.changed() => {
                            let label = updater::tray_label(&update_rx.borrow_and_update());
                            if label != update_label { update_label = label; tray::refresh_menu(&handle, &st); }
                        }
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_manifest, commands::get_pack_url, commands::report_position, commands::list_agents,
            commands::get_status, commands::install_hooks, commands::uninstall_hooks, commands::list_pack_names,
            commands::set_pack, commands::get_config, commands::set_bubble, commands::set_size, commands::focus_terminal, commands::set_wander, commands::set_show_name, commands::answer_permission, commands::set_permission_wait, commands::hide_agent, commands::open_settings, commands::set_hide_idle_after, commands::idle_info, commands::show_agent, commands::list_hidden, commands::terminate_agent, commands::check_update, commands::install_update, commands::set_auto_update, commands::ui_log
        ])
        .build(tauri::generate_context!())
        .expect("error while building codepets")
        .run(|_app, event| {
            // keep running with no windows (tray app); an explicit app.exit(code) still quits
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() { api.prevent_exit(); }
            }
        });
}

/// Mirror store changes into sprite windows and refresh the settings window.
fn mirror(handle: &tauri::AppHandle, st: &Arc<App>, changes: Vec<Change>) {
    if changes.is_empty() { return; }
    tray::refresh_menu(handle, st);
    for ch in &changes {
        if let Change::Removed(key) = ch {
            st.wanderers.lock().unwrap().remove(&windows::manager::label_for(key));
            st.dismissed.lock().unwrap().remove(key);
        }
    }
    mark_idle_hidden(st, &changes);
    let m = st.manifest.lock().unwrap().clone();
    windows::manager::apply_changes(handle, &changes, m.as_ref(), &st.positions, &st.placement, &st.hidden, &st.idle_hidden);
    notify_settings(handle, st);
}

/// True when this top-level agent has been idle for longer than the configured threshold.
fn idle_too_long(st: &App, v: &state::store::AgentView) -> bool {
    use windows::idle_hide::*;
    let hours = st.config.lock().unwrap().hide_idle_after_hours;
    if hours == 0 || v.parent.is_some() || v.visible != state::Visible::Idle { return false; }
    let registry = v.pid.and_then(|p| registry_idle_since_ms(&focus::sessions_dir(), p));
    too_idle(idle_secs(true, v.since_secs, registry, now_ms()), hours)
}

/// Before windows are created or updated: a new agent that is already idle too long starts hidden (no
/// flash of old sprites at launch), and a hidden one that became active again is let back in.
fn mark_idle_hidden(st: &App, changes: &[Change]) {
    for ch in changes {
        match ch {
            Change::Added(v) if idle_too_long(st, v) => { st.idle_hidden.lock().unwrap().insert(v.key.clone()); }
            Change::Updated(v) if v.visible != state::Visible::Idle => { st.idle_hidden.lock().unwrap().remove(&v.key); }
            _ => {}
        }
    }
}

/// Every 30 s (and when the threshold changes): hide sprites that crossed the idle threshold, and bring
/// back those that no longer do (threshold raised or turned off).
pub fn refresh_idle_hidden(handle: &tauri::AppHandle, st: &Arc<App>) {
    let views = st.store.lock().unwrap().views(Instant::now());
    for v in views.iter().filter(|v| v.parent.is_none()) {
        let too = idle_too_long(st, v);
        let was = st.idle_hidden.lock().unwrap().contains(&v.key);
        if too && !was {
            st.idle_hidden.lock().unwrap().insert(v.key.clone());
            st.wanderers.lock().unwrap().remove(&windows::manager::label_for(&v.key));
            windows::manager::close_agent_windows(handle, &v.key, &st.placement);
        } else if !too && was {
            st.idle_hidden.lock().unwrap().remove(&v.key);
            if windows::manager::is_hidden(&st.hidden, v) { continue; }
            let Some(m) = st.manifest.lock().unwrap().clone() else { continue };
            for c in views.iter().filter(|c| c.key == v.key || c.parent.as_deref() == Some(v.key.as_str())) {
                if !windows::manager::is_hidden(&st.hidden, c) {
                    windows::manager::reveal(handle, c, &m, &st.positions, &st.placement);
                }
            }
        }
    }
}

/// Once a second: let idle sprites stroll, and bring strolling ones home when they get busy.
fn wander_tick(handle: &tauri::AppHandle, st: &Arc<App>) {
    use windows::wander::{step_position, Decision, STROLL_STEP, STROLL_STEPS};
    let (enabled, min_idle) = { let c = st.config.lock().unwrap(); (c.wander, Duration::from_secs(c.wander_after_secs as u64)) };
    if !enabled { return; }
    let Some(m) = st.manifest.lock().unwrap().clone() else { return };
    let now = Instant::now();
    let views = st.store.lock().unwrap().views(now);
    let screen_w = handle.primary_monitor().ok().flatten()
        .map(|mon| (mon.size().width as f64 / mon.scale_factor()) as i32).unwrap_or(1440);
    let (sprite_w, _) = windows::manager::collapsed_size(&m);
    for v in views {
        if v.parent.is_some() { continue; } // subagent sprites stay by their parent
        let label = windows::manager::label_for(&v.key);
        let Some(w) = handle.get_webview_window(&label) else { continue };
        let open = st.placement.lock().unwrap().is_open(&label);
        let strollable = !open && matches!(v.visible, state::Visible::Idle | state::Visible::WaitingPeer);
        let idle_for = strollable.then(|| Duration::from_secs(v.since_secs));
        let Some(cur) = windows::manager::current_pos(&w) else { continue };
        let pos = windows::manager::collapsed_origin(open, cur, &m);
        let decision = st.wanderers.lock().unwrap().tick(&label, idle_for, min_idle, pos, screen_w, sprite_w as i32, now);
        let (from, to, away) = match decision {
            Decision::Nothing => continue,
            Decision::Stroll { from, to } => (from, to, true),
            Decision::GoHome { from, to } => (from, to, false),
        };
        st.wanderers.lock().unwrap().stroll_started(&label);
        let (st2, label2, m2, handle2) = (st.clone(), label.clone(), m.clone(), handle.clone());
        tauri::async_runtime::spawn(async move {
            let open_now = st2.placement.lock().unwrap().is_open(&label2);
            let (dx, dy) = if open_now { windows::manager::bubble_offset(&m2) } else { (0.0, 0.0) };
            for i in 1..=STROLL_STEPS {
                let p = step_position(from, to, i, STROLL_STEPS);
                let _ = w.set_position(tauri::LogicalPosition::new(p.x as f64 - dx, p.y as f64 - dy));
                tokio::time::sleep(STROLL_STEP).await;
            }
            st2.wanderers.lock().unwrap().stroll_finished(&label2, away, Instant::now());
            // labels are sanitized keys: find the real key through the store, then bring the children along
            let views = st2.store.lock().unwrap().views(Instant::now());
            if let Some(v) = views.iter().find(|v| windows::manager::label_for(&v.key) == label2) {
                windows::manager::reposition_children(&handle2, &v.key, &m2, &st2.placement);
            }
        });
    }
}

fn notify_settings(handle: &tauri::AppHandle, st: &Arc<App>) {
    if handle.get_webview_window("settings").is_some() {
        let views = st.store.lock().unwrap().views(Instant::now());
        let _ = handle.emit_to(EventTarget::webview_window("settings"), "agents", views);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test] fn bundle_resources_map_packs_to_packs_resource_dir() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let res = &conf["bundle"]["resources"];
        let target = res.get("../assets/packs/").and_then(|v| v.as_str())
            .expect("bundle.resources must map ../assets/packs/ (map form avoids the _up_ rewrite)");
        assert_eq!(target.trim_end_matches('/'), PACKS_RESOURCE_DIR);
        assert!(Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs/default/pack.json").is_file());
    }

    #[test] fn updater_is_configured_or_the_plugin_would_fail_at_startup() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["bundle"]["createUpdaterArtifacts"], true, "releases need the signed updater bundles");
        let u = &conf["plugins"]["updater"];
        assert!(u["pubkey"].as_str().is_some_and(|k| k.len() > 40), "minisign public key");
        let ends = u["endpoints"].as_array().expect("endpoints");
        assert!(!ends.is_empty() && ends.iter().all(|e| e.as_str().is_some_and(|e| e.starts_with("https://"))), "https endpoints only");
    }

    #[test] fn initial_pack_loads_default_from_repo() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs");
        let (m, pack, warn) = load_initial_pack(&root, "default");
        assert!(m.is_some()); assert_eq!(pack, "default"); assert!(warn.is_none());
        let (m, pack, warn) = load_initial_pack(&root, "does-not-exist");
        assert!(m.is_some()); assert_eq!(pack, "default"); assert!(warn.is_some());
    }

    #[test] fn initial_pack_missing_everything_does_not_panic() {
        let d = tempfile::tempdir().unwrap();
        let (m, _, warn) = load_initial_pack(d.path(), "default");
        assert!(m.is_none()); assert!(warn.is_some());
        let (m, pack, warn) = load_initial_pack(d.path(), "cat");
        assert!(m.is_none()); assert_eq!(pack, "cat"); assert!(warn.is_some());
    }
}
