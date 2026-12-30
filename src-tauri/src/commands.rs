use crate::pipeline;
use crate::updater::{self, StateDto};
use serde::Serialize;
use tauri::{AppHandle, Manager};

#[derive(Serialize)]
pub struct PipelineModule {
    name: String,
    status: String,
    note: String,
}

#[tauri::command]
pub fn get_state(app: AppHandle) -> StateDto {
    updater::snapshot(&app)
}

#[tauri::command]
pub async fn set_channel(app: AppHandle, channel: String) -> Result<StateDto, String> {
    updater::set_channel(&app, &channel).await
}

#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> StateDto {
    updater::check(&app, true).await
}

#[tauri::command]
pub async fn apply_update(app: AppHandle) -> Result<StateDto, String> {
    updater::apply(&app).await
}

#[tauri::command]
pub fn dictation_snapshot(app: AppHandle) -> crate::dictation::Snapshot {
    app.state::<crate::dictation::Dictation>().snapshot(&app)
}

#[tauri::command]
pub fn dictation_save(
    app: AppHandle,
    settings: serde_json::Value,
) -> Result<crate::dictation::Snapshot, String> {
    crate::dictation::save_settings_patch(&app, &settings)
}

#[tauri::command]
pub fn dictation_set_key(app: AppHandle, provider: String, key: String) -> Result<String, String> {
    crate::dictation::set_key(&app, &provider, &key)
}

#[tauri::command]
pub fn dictation_clear_key(app: AppHandle, provider: String) -> Result<(), String> {
    crate::dictation::clear_key(&app, &provider)
}

#[tauri::command]
pub async fn dictation_test_connection(
    app: AppHandle,
    provider: String,
    kind: Option<String>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::dictation::test_connection(&app, &provider, kind.as_deref().unwrap_or("speech"))
    })
        .await
        .map_err(|err| err.to_string())?
}

#[tauri::command]
pub async fn dictation_list_models(
    app: AppHandle,
    provider: String,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || crate::dictation::list_models(&app, &provider))
        .await
        .map_err(|err| err.to_string())?
}

#[tauri::command]
pub fn dictation_request_access(app: AppHandle, kind: String) -> Result<String, String> {
    match kind.as_str() {
        "accessibility" => {
            let granted = crate::permissions::prompt_accessibility()?;
            Ok(if granted {
                crate::locale::text("Accessibility is granted.", "辅助功能已开启。").into()
            } else {
                crate::locale::text(
                    "Accessibility is not granted yet. Open Accessibility settings, enable newtype, then come back. After an update, remove the old newtype entry and add it again because this build is not Developer ID signed.",
                    "辅助功能还没开。请打开辅助功能设置，启用 newtype，然后回来。更新之后，先删掉旧的 newtype 条目再重新添加，因为这个构建没有开发者签名。",
                )
                .into()
            })
        }
        "microphone" => {
            #[cfg(target_os = "macos")]
            {
                crate::permissions::request_microphone_access(&app)
            }
            #[cfg(not(target_os = "macos"))]
            {
                crate::dictation::probe_microphone(&app, "")
            }
        }
        "input" => crate::permissions::request_input_monitoring(&app),
        other => Err(format!("Unknown permission \"{other}\".")),
    }
}

#[tauri::command]
pub fn dictation_open_privacy(kind: String) -> Result<(), String> {
    crate::permissions::open_privacy(&kind)
}

#[tauri::command]
pub fn dictation_capture_hotkey(app: AppHandle, mode: String) -> Result<(), String> {
    crate::dictation::begin_capture(&app, &mode)
}

#[tauri::command]
pub fn dictation_cancel_capture(app: AppHandle) {
    crate::dictation::cancel_capture(&app);
}

#[tauri::command]
pub fn dictation_capture_key(app: AppHandle, code: String, down: bool, alt: bool) {
    crate::dictation::capture_key(&app, &code, down, alt);
}

#[tauri::command]
pub fn dictation_set_hotkey(
    app: AppHandle,
    mode: String,
    hotkey: String,
) -> Result<crate::dictation::Snapshot, String> {
    crate::dictation::set_hotkey(&app, &mode, &hotkey)
}

#[tauri::command]
pub fn dictation_record_toggle(app: AppHandle) {
    crate::dictation::toggle(&app);
}

#[tauri::command]
pub fn dictation_cancel(app: AppHandle) {
    crate::dictation::cancel(&app);
}

#[tauri::command]
pub async fn dictation_history(
    app: AppHandle,
) -> Result<Vec<crate::pipeline::history::HistoryEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || crate::dictation::history(&app))
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn dictation_delete_history(app: AppHandle, id: String) -> Result<(), String> {
    crate::dictation::delete_history(&app, &id)
}

#[tauri::command]
pub fn dictation_copy_history(app: AppHandle, id: String) -> Result<(), String> {
    crate::dictation::copy_history(&app, &id)
}

#[tauri::command]
pub fn dictation_reinsert_history(app: AppHandle, id: String) -> Result<(), String> {
    crate::dictation::reinsert_history(&app, &id)
}

#[tauri::command]
pub fn dictation_clear_history(app: AppHandle) -> Result<(), String> {
    crate::dictation::clear_history(&app)
}

#[tauri::command]
pub async fn dictation_rerun_history(app: AppHandle, id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || crate::dictation::rerun_history(&app, &id))
        .await
        .map_err(|err| err.to_string())?
}

#[tauri::command]
pub fn dictation_correction(
    app: AppHandle,
    action: String,
    heard: String,
    corrected: String,
) -> Result<(), String> {
    crate::dictation::correction_action(&app, &action, &heard, &corrected)
}

#[tauri::command]
pub fn dictation_export_dictionary(app: AppHandle) -> Result<String, String> {
    crate::dictation::export_dictionary(&app)
}

#[tauri::command]
pub fn dictation_import_dictionary(
    app: AppHandle,
    body: String,
) -> Result<crate::dictation::Snapshot, String> {
    crate::dictation::import_dictionary(&app, &body)
}

#[tauri::command]
pub fn dictation_microphones() -> Result<Vec<String>, String> {
    crate::dictation::microphones()
}

#[tauri::command]
pub fn dictation_probe_microphone(app: AppHandle, device: String) -> Result<String, String> {
    crate::dictation::probe_microphone(&app, &device)
}

#[tauri::command]
pub fn dictation_compare_arm(app: AppHandle) -> Result<String, String> {
    crate::dictation::compare_arm(&app)
}

#[tauri::command]
pub fn dictation_compare_finish(app: AppHandle) -> Result<crate::pipeline::compare::CompareReport, String> {
    crate::dictation::compare_finish(&app)
}

#[tauri::command]
pub fn dictation_compare_last(app: AppHandle) -> Result<crate::pipeline::compare::CompareReport, String> {
    crate::dictation::compare_last(&app)
}

#[tauri::command]
pub async fn dictation_compare_save(app: AppHandle) -> Result<String, String> {
    let body = crate::dictation::last_compare_json(&app)?;
    tauri::async_runtime::spawn_blocking(move || save_compare_file(app, body))
        .await
        .map_err(|err| err.to_string())?
}

fn save_compare_file(app: AppHandle, body: String) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .add_filter("JSON", &["json"])
        .set_file_name("asr-compare.json")
        .blocking_save_file();
    let Some(picked) = picked else {
        return Err("Save was cancelled.".into());
    };
    let path = picked
        .into_path()
        .map_err(|err| format!("Could not use that file: {err}"))?;
    std::fs::write(&path, body).map_err(|err| format!("Could not write the comparison: {err}"))?;
    Ok(path.display().to_string())
}

#[tauri::command]
pub fn dictation_reset_models(app: AppHandle) -> Result<crate::dictation::Snapshot, String> {
    let mut settings = app
        .state::<crate::dictation::Dictation>()
        .snapshot(&app)
        .settings;
    crate::dictate_config::reset_models(&mut settings);
    crate::dictation::save_settings(&app, settings)
}

#[tauri::command]
pub fn local_download(app: AppHandle, ids: Vec<String>, confirm_network: bool) -> Result<(), String> {
    crate::dictation::local_download(&app, ids, confirm_network)
}

#[tauri::command]
pub fn local_cancel_download(app: AppHandle) {
    crate::dictation::local_cancel_download(&app);
}

#[tauri::command]
pub fn local_delete(app: AppHandle, id: String) -> Result<crate::dictation::Snapshot, String> {
    crate::dictation::local_delete(&app, &id)
}

#[tauri::command]
pub fn local_clear_redownload(
    app: AppHandle,
    id: String,
    confirm_network: bool,
) -> Result<(), String> {
    crate::dictation::local_clear_redownload(&app, &id, confirm_network)
}

#[tauri::command]
pub fn local_skip_download(app: AppHandle) -> Result<crate::dictation::Snapshot, String> {
    crate::dictation::local_skip_download(&app)
}

#[tauri::command]
pub fn local_set_mirror(app: AppHandle, mirror: String) -> Result<crate::dictation::Snapshot, String> {
    crate::dictation::local_set_mirror(&app, &mirror)
}

#[tauri::command]
pub fn local_use_model(
    app: AppHandle,
    role: String,
    id: String,
) -> Result<crate::dictation::Snapshot, String> {
    crate::dictation::local_use_model(&app, &role, &id)
}

#[tauri::command]
pub fn indicator_save_position(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("indicator")
        .ok_or_else(|| "indicator missing".to_string())?;
    let dir = app.path().app_config_dir().map_err(|err| err.to_string())?;
    crate::overlay::remember_indicator(&window, &dir)
}

#[tauri::command]
pub fn indicator_open_history(app: AppHandle, last: bool) {
    crate::tray::reveal_history(&app, last);
}

#[tauri::command]
pub fn pipeline_status() -> Vec<PipelineModule> {
    pipeline::inventory()
        .into_iter()
        .map(|module| PipelineModule {
            name: module.name.to_string(),
            status: module.status.to_string(),
            note: module.note.to_string(),
        })
        .collect()
}
