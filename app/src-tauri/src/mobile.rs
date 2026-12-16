//! Android glue: a tiny Kotlin plugin (SapakuPlugin.kt in gen/android) for things the
//! web view cannot do by itself, such as opening a received file in another app.

use serde::{Deserialize, Serialize};
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, Runtime, Wry};

pub struct Native(PluginHandle<Wry>);

pub fn init() -> TauriPlugin<Wry> {
    Builder::<Wry>::new("sapaku")
        .setup(|app, api| {
            let handle = api.register_android_plugin("site.temuhati.sapaku", "SapakuPlugin")?;
            app.manage(Native(handle));
            Ok(())
        })
        .build()
}

#[derive(Deserialize)]
struct DeviceName {
    name: Option<String>,
}

/// The phone's model name ("Samsung Galaxy A15"), used as the first display name.
pub fn device_name<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let n = app.try_state::<Native>()?;
    let r: DeviceName = n.0.run_mobile_plugin("deviceName", ()).ok()?;
    r.name.filter(|s| !s.trim().is_empty())
}

#[derive(Serialize)]
struct OpenArgs {
    path: String,
    share: bool,
}

pub fn open_file<R: Runtime>(app: &AppHandle<R>, path: String, share: bool) -> Result<(), String> {
    let n = app.try_state::<Native>().ok_or("Plugin Android belum siap")?;
    n.0.run_mobile_plugin::<serde_json::Value>("openFile", OpenArgs { path, share })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct ThemeArgs {
    dark: bool,
}

pub fn set_theme<R: Runtime>(app: &AppHandle<R>, dark: bool) {
    if let Some(n) = app.try_state::<Native>() {
        let _ = n.0.run_mobile_plugin::<serde_json::Value>("setTheme", ThemeArgs { dark });
    }
}

#[derive(Deserialize)]
struct Latest {
    version: Option<String>,
}

/// Newest released version whose APK is on the update server ("" if none). Blocks until
/// the Kotlin side answers, so call it off the main thread.
pub fn latest_version<R: Runtime>(app: &AppHandle<R>) -> Result<String, String> {
    let n = app.try_state::<Native>().ok_or("Plugin Android belum siap")?;
    let r: Latest = n.0.run_mobile_plugin("latestVersion", ()).map_err(|e| e.to_string())?;
    Ok(r.version.unwrap_or_default().trim().to_string())
}

#[derive(Serialize)]
struct UpdateArgs {
    version: String,
}

pub fn open_update_page<R: Runtime>(app: &AppHandle<R>, version: String) -> Result<(), String> {
    let n = app.try_state::<Native>().ok_or("Plugin Android belum siap")?;
    n.0.run_mobile_plugin::<serde_json::Value>("openUpdatePage", UpdateArgs { version })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Call a SapakuPlugin command that takes JSON args and returns JSON.
pub fn call<R: Runtime>(app: &AppHandle<R>, cmd: &str, args: serde_json::Value) -> Result<serde_json::Value, String> {
    let n = app.try_state::<Native>().ok_or("Plugin Android belum siap")?;
    n.0.run_mobile_plugin::<serde_json::Value>(cmd, args).map_err(|e| e.to_string())
}

/// Show a notification for a chat (skipped by Android while the app is on screen).
pub fn notify<R: Runtime>(app: &AppHandle<R>, key: &str, title: &str, body: &str, call_kind: bool) {
    let _ = call(app, "notify", serde_json::json!({ "key": key, "title": title, "body": body, "call": call_kind }));
}
