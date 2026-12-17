mod activity;
mod commands;
mod db;
mod documents;
mod error;
mod llm;
mod mail;
mod models;
mod reports;
mod scheduler;
mod secrets;
mod templates;
mod xcli;

use db::Database;
use reports::ActiveGenerations;
use secrets::SecretStore;
use std::collections::HashSet;
use std::sync::Arc;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WindowEvent};
use tokio::sync::{Mutex, Notify};

pub struct AppState {
    pub db: Database,
    pub secrets: SecretStore,
    pub active_generations: ActiveGenerations,
    pub capture_lock: Arc<Mutex<()>>,
    pub scheduler_notify: Arc<Notify>,
}

fn show_main(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show_main(app)
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            let db = tauri::async_runtime::block_on(Database::open(app_data_dir))?;
            let secrets = SecretStore::system();
            tauri::async_runtime::block_on(secrets.migrate_plaintext(&db.pool))?;
            let active_generations = Arc::new(Mutex::new(HashSet::new()));
            let capture_lock = Arc::new(Mutex::new(()));
            let scheduler_notify = Arc::new(Notify::new());
            scheduler::start(
                db.pool.clone(),
                secrets.clone(),
                active_generations.clone(),
                capture_lock.clone(),
                scheduler_notify.clone(),
            );
            app.manage(AppState {
                db,
                secrets,
                active_generations,
                capture_lock,
                scheduler_notify,
            });

            let show = MenuItem::with_id(app, "show", "打开 萃纪 · Distill", true, None::<&str>)?;
            let quick_capture =
                MenuItem::with_id(app, "quick_capture", "快速记一笔", true, None::<&str>)?;
            let run_capture =
                MenuItem::with_id(app, "run_capture", "立即采集今日动态", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", "彻底退出", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quick_capture, &run_capture, &sep, &quit])?;
            let mut tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("萃纪 · Distill")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show_main(app),
                    "quick_capture" => {
                        show_main(app);
                        let _ = app.emit("tray:quick-capture", ());
                    }
                    "run_capture" => {
                        show_main(app);
                        let _ = app.emit("tray:run-capture", ());
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main(tray.app_handle());
                    }
                });
            if let Ok(tray_icon) = Image::from_bytes(include_bytes!("../icons/tray-icon.png")) {
                tray = tray.icon(tray_icon);
                #[cfg(target_os = "macos")]
                {
                    tray = tray.icon_as_template(true);
                }
            } else if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_work_logs,
            commands::list_work_log_projects,
            commands::list_work_logs_by_date,
            commands::get_month_work_log_dates,
            commands::get_month_work_log_activity,
            commands::get_work_report_summary,
            commands::create_work_log,
            commands::update_work_log,
            commands::delete_work_log,
            commands::chat_modify_work_log,
            commands::list_templates,
            commands::create_template,
            commands::update_template,
            commands::delete_template,
            commands::import_template_example,
            commands::optimize_template,
            commands::preview_template_sample,
            commands::list_reports,
            commands::list_sent_report_ids,
            commands::update_report,
            commands::delete_report,
            commands::optimize_report,
            commands::generate_report,
            commands::start_report_generation,
            commands::get_active_generation_task,
            commands::cancel_generation_task,
            commands::recover_generation_task,
            commands::list_active_generations,
            commands::export_report_docx,
            commands::list_report_email_deliveries,
            commands::send_report_email,
            commands::get_llm_setting,
            commands::list_llm_settings,
            commands::list_llm_feature_bindings,
            commands::update_llm_feature_binding,
            commands::reset_llm_feature_bindings,
            commands::apply_recommended_llm_bindings,
            commands::benchmark_and_recommend_llm_bindings,
            commands::list_provider_models,
            commands::test_xcli_connection,
            commands::create_llm_setting,
            commands::update_llm_setting,
            commands::apply_llm_setting,
            commands::delete_llm_setting,
            commands::get_email_setting,
            commands::update_email_setting,
            commands::send_email_test,
            commands::list_recipients,
            commands::create_recipient,
            commands::update_recipient,
            commands::delete_recipient,
            commands::list_report_schedules,
            commands::update_report_schedule,
            commands::list_activity_sources,
            commands::discover_activity_sources,
            commands::create_activity_source,
            commands::update_activity_source,
            commands::delete_activity_source,
            commands::get_daily_capture_settings,
            commands::update_daily_capture_settings,
            commands::list_daily_capture_runs,
            commands::list_activity_evidence,
            commands::run_daily_capture,
            commands::get_desktop_preferences,
            commands::set_launch_at_login,
            commands::get_startup_migration,
            commands::import_legacy_database,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Distill");
}
