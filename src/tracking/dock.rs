//! What the Puppet Tracking dock (theater-scripts/puppet_tracking_dock.rhai,
//! one of Theater Scene's Rhai docks) asks Puppet, through OBS's procedure
//! handler:
//!
//! `theater_puppet_tracking(in string args, out string json)`, `args` being
//! JSON with an `action`:
//! - `get` (or none): the state below;
//! - `set`: the settings given (`leap_height`, `leap_forward`, metres;
//!   `telemetry_scale`, `telemetry_brows`);
//! - `leap_centre`: the Leap's hands where they are now become hands resting
//!   in front of the avatar (sets `leap_height` and `leap_forward`);
//! - `telemetry_calibrate` (`now`: at once, else when both triggers are
//!   pressed), `telemetry_reset`: VR telemetry's T-pose calibration;
//! - `mediapipe_recentre`, `ifacialmocap_recentre`: where the head is now
//!   becomes the head at rest;
//! - `mediapipe_restart`: MediaPipe's helper started again.
//!
//! - `set_config` {values}: any tracking settings (config.rs's names, as
//!   tracking.json has them; an object, like `ifacialmocap`, keeps what
//!   `values` leaves out);
//! - `assign` {part, pick}: which input drives a part (`Arms`, `HeadTurn`…;
//!   `auto`, `off`, or an input: `IFacialMocap`, `Desk`…).
//!
//! - `profiles`: the tracking profiles alone (profiles.rs), `{"profiles":
//!   {names, active, changed, unsaved_puppets}, "error"}`; `profile_use`,
//!   `profile_save`, `profile_new`, `profile_delete` {name} and
//!   `profile_rename` {name, to} answer the same, `error` saying why not
//!   ("": done).
//!
//! It answers `{"leap", "leap_height", "leap_forward", "leap_status",
//! "leap_hands", "mediapipe", "mediapipe_status", "done", "config",
//! "statuses", "parts"}`, and with `lists: true` also `cameras` and
//! `controllers` ([name, id] each; asking OBS for cameras takes a moment).

use std::ffi::CStr;

use serde_json::{Value, json};

use super::{Source, config, leap, mediapipe, telemetry};
use crate::obs::{self, Ptr};
use crate::parts::{Calldata, get_string, set_string};

const DECL: &CStr = c"void theater_puppet_tracking(in string args, out string json)";

/// Registers the procedure. Call from obs_module_load.
pub fn register() {
    let api = obs::api();
    unsafe {
        let handler = (api.obs_get_proc_handler)();
        if !handler.is_null() {
            (api.proc_handler_add)(handler, DECL.as_ptr(), tracking_proc, std::ptr::null_mut());
        }
    }
}

unsafe extern "C" fn tracking_proc(_data: Ptr, cd: *mut Calldata) {
    let args = get_string(cd, c"args");
    let json = std::panic::catch_unwind(|| answer(&args)).unwrap_or_else(|_| "{}".into());
    set_string(cd, c"json", &json);
}

/// What the dock asked (`args`), done; the state after it, as JSON
pub fn answer(args: &str) -> String {
    let args: Value = serde_json::from_str(args).unwrap_or(json!({}));
    // The Tracking Profiles dock's
    if let Some(action) = args.get("action").and_then(|a| a.as_str()).filter(|a| a.starts_with("profile")) {
        let text = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("");
        let error = if action == "profiles" { String::new() } else { super::profiles::act(action, text("name"), text("to")).err().unwrap_or_default() };
        return json!({ "profiles": super::profiles::state(), "error": error }).to_string();
    }
    let number = |k: &str| args.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
    let done = match args.get("action").and_then(|a| a.as_str()).unwrap_or("get") {
        "set" => {
            let mut c = config::get();
            if let Some(v) = number("leap_height") {
                c.leap_height = v.clamp(-0.6, 0.6);
            }
            if let Some(v) = number("leap_forward") {
                c.leap_forward = v.clamp(-0.6, 0.6);
            }
            if let Some(v) = number("telemetry_scale") {
                c.telemetry_scale = v.clamp(0.2, 5.0);
            }
            if let Some(v) = number("telemetry_brows") {
                c.telemetry_brows = v.clamp(0.0, 1.5);
            }
            config::set(c);
            true
        }
        "leap_centre" => leap::centre(),
        // Windows Firewall: check again, or let OBS in (Windows' administrator prompt)
        "firewall_check" => {
            super::firewall::check_now();
            true
        }
        "firewall_allow" => super::firewall::allow(),
        "network_new_code" => {
            let mut c = config::get();
            c.network.code = super::network::new_code();
            config::set(c);
            true
        }
        "mediapipe_recentre" => {
            mediapipe::recentre();
            true
        }
        "ifacialmocap_recentre" => {
            super::ifacialmocap::recentre();
            true
        }
        "ifacialmocap_clear_log" => {
            super::ifacialmocap::clear_log();
            true
        }
        // The whole log file (every input's lines), in the user's text editor
        "open_log" => {
            let path = crate::log_path();
            cfg!(windows) && path.exists() && std::process::Command::new("notepad.exe").arg(&path).spawn().is_ok()
        }
        "telemetry_calibrate" => {
            telemetry::calibrate(args.get("now").and_then(|n| n.as_bool()).unwrap_or(false));
            true
        }
        "telemetry_reset" => {
            telemetry::reset_calibration();
            true
        }
        "mediapipe_restart" => {
            mediapipe::restart(&config::get());
            true
        }
        "set_config" => match args.get("values").and_then(|v| v.as_object()) {
            Some(values) => {
                let mut now = serde_json::to_value(config::get()).unwrap_or(json!({}));
                merge(&mut now, values);
                match serde_json::from_value::<config::Config>(now) {
                    Ok(mut c) => {
                        for phone in [&mut c.ifacialmocap, &mut c.telemetry] {
                            phone.ip = phone.ip.trim().to_string();
                        }
                        // Input from another computer: a pairing code once it's on
                        if c.network.enabled && c.network.code.trim().is_empty() {
                            c.network.code = super::network::new_code();
                        }
                        config::set(c);
                        true
                    }
                    Err(_) => false,
                }
            }
            None => false,
        },
        "assign" => {
            let text = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            match super::Part::ALL.into_iter().find(|p| format!("{p:?}") == text("part")) {
                Some(part) => {
                    let pick = match text("pick").as_str() {
                        "off" => super::Pick::Off,
                        v => Source::ALL.into_iter().find(|s| format!("{s:?}") == v).map(super::Pick::Only).unwrap_or(super::Pick::Auto),
                    };
                    let mut c = config::get();
                    c.assign.set(part, pick);
                    config::set(c);
                    true
                }
                None => false,
            }
        }
        _ => true,
    };
    let c = config::get();
    let statuses = super::statuses();
    // An input receiving what General gives to another: said at the end of its line
    let noted = |s: Source, text: String| match super::sidelined(s, &c.assign) {
        Some(note) if text.starts_with("receiving") => format!("{text}, {note}"),
        _ => text,
    };
    let status = |s: Source, on: bool| {
        if !on {
            return "off (turn it on in the Configuration window)".to_string();
        }
        noted(s, statuses.iter().find(|(src, _, _)| *src == s).map(|(_, _, t)| t.clone()).unwrap_or_else(|| "starting".into()))
    };
    let pick_value = |p: super::Pick| match p {
        super::Pick::Auto => "auto".to_string(),
        super::Pick::Off => "off".to_string(),
        super::Pick::Only(s) => format!("{s:?}"),
    };
    let parts: Vec<Value> = super::Part::ALL
        .into_iter()
        .map(|p| {
            json!({
                "key": format!("{p:?}"),
                "name": p.name(),
                "pick": pick_value(c.assign.get(p)),
                "inputs": p.inputs().iter().map(|s| json!([format!("{s:?}"), s.name()])).collect::<Vec<_>>(),
            })
        })
        .collect();
    let all_statuses: serde_json::Map<String, Value> = Source::ALL
        .into_iter()
        .map(|s| (format!("{s:?}"), json!(noted(s, statuses.iter().find(|(src, _, _)| *src == s).map(|(_, _, t)| t.clone()).unwrap_or_else(|| "off".into())))))
        .collect();
    let mut out = json!({
        "config": serde_json::to_value(&c).unwrap_or(json!({})),
        "statuses": all_statuses,
        "parts": parts,
        "leap": c.leap,
        "leap_height": c.leap_height,
        "leap_forward": c.leap_forward,
        "leap_status": status(Source::Leap, c.leap),
        "leap_hands": leap::hands_seen(),
        "telemetry": c.telemetry.enabled,
        "telemetry_status": status(Source::Telemetry, c.telemetry.enabled),
        "telemetry_calibration": telemetry::calibration_state(),
        "telemetry_scale": c.telemetry_scale,
        "telemetry_brows": c.telemetry_brows,
        "ifacialmocap": c.ifacialmocap.enabled,
        "ifacialmocap_status": status(Source::IFacialMocap, c.ifacialmocap.enabled),
        "ifacialmocap_log": super::ifacialmocap::log_lines(),
        "mediapipe": c.mediapipe,
        "mediapipe_status": status(Source::MediaPipe, c.mediapipe),
        "firewall": super::firewall::status(),
        "network_status": if c.network.enabled { super::network::status() } else { "off".to_string() },
        "network_addresses": super::network::addresses(),
        "microphone_status": crate::lipsync::status(),
        "discord_status": crate::discord::status(),
        "discord_sound_status": crate::lipsync::discord_status(),
        "discord_people": crate::discord::people().into_iter().map(|(id, n)| json!([id, n])).collect::<Vec<_>>(),
        "done": done,
    });
    if args.get("lists").and_then(|v| v.as_bool()).unwrap_or(false) {
        out["cameras"] = json!(super::menu::cameras().into_iter().map(|(n, id)| json!([n, id])).collect::<Vec<_>>());
        out["controllers"] = json!(super::gamepad::devices().into_iter().map(|(n, id)| json!([n, id])).collect::<Vec<_>>());
        out["audio_sources"] = json!(crate::lipsync::audio_sources());
    }
    out.to_string()
}

/// `values` into `into`: an object in both is merged (what `values` leaves out stays)
pub(super) fn merge(into: &mut Value, values: &serde_json::Map<String, Value>) {
    for (k, v) in values {
        match (into.get_mut(k), v) {
            (Some(Value::Object(old)), Value::Object(new)) => {
                let mut o = Value::Object(std::mem::take(old));
                merge(&mut o, new);
                into[k] = o;
            }
            _ => into[k] = v.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_docks_parse() {
        // Theater Scene runs them; a syntax error would only show in OBS
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("theater-scripts");
        let mut n = 0;
        for f in std::fs::read_dir(&dir).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "rhai")) {
            let src = std::fs::read_to_string(f.path()).unwrap();
            // Release builds' limits, as OBS runs them (debug builds allow less nesting)
            let mut engine = rhai::Engine::new();
            engine.set_max_expr_depths(64, 32);
            if let Err(e) = engine.compile(&src) {
                panic!("{}: {e}", f.path().display());
            }
            n += 1;
        }
        // (The Configuration window and the Tracking Profiles dock)
        assert!(n >= 2);
    }

    /// The tests that change the settings, one at a time
    static SETTINGS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Stands for Theater Scene's `ui`: presses `click`, types `typed` in the
    /// box whose hint starts with "VR", keeps every text drawn
    #[derive(Clone, Default)]
    struct FakeUi {
        click: String,
        typed: String,
        drawn: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    #[test]
    fn the_profiles_dock_saves_and_changes_profiles() {
        use rhai::{Dynamic, Engine, Map, Scope};
        let _one = SETTINGS.lock().unwrap_or_else(|e| e.into_inner());
        let before = config::get();
        let mut engine = Engine::new();
        engine.set_max_expr_depths(64, 32);
        engine.register_type::<FakeUi>();
        for name in ["button", "wide_button"] {
            engine.register_fn(name, |ui: &mut FakeUi, t: &str| {
                ui.drawn.lock().unwrap().push(t.into());
                ui.click == t
            });
        }
        for name in ["label", "small", "strong"] {
            engine.register_fn(name, |ui: &mut FakeUi, t: &str| ui.drawn.lock().unwrap().push(t.into()));
        }
        engine.register_fn("colored", |ui: &mut FakeUi, t: &str, _: i64| ui.drawn.lock().unwrap().push(t.into()));
        engine.register_fn("text_box", |_: &mut FakeUi, t: &str| t.to_string());
        engine.register_fn("text_box", |ui: &mut FakeUi, t: &str, _: &str| if ui.typed.is_empty() { t.to_string() } else { ui.typed.clone() });
        engine.register_fn("entered", |_: &mut FakeUi| false);
        engine.register_fn("section", |_: &mut FakeUi, _: &str| true);
        for name in ["row", "end", "separator"] {
            engine.register_fn(name, |_: &mut FakeUi| {});
        }
        engine.register_fn("repaint_after", |_: &mut FakeUi, _: f64| {});
        engine.register_fn("call_proc", |_: &str, args: Map| -> Dynamic { Engine::new().parse_json(answer(&rhai::format_map_as_json(&args)), true).unwrap().into() });
        let ast = engine.compile(std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("theater-scripts/puppet_profiles_dock.rhai")).unwrap()).unwrap();
        let mut this = Dynamic::from(Map::new());
        fn options(this: &mut Dynamic) -> rhai::CallFnOptions<'_> {
            rhai::CallFnOptions::new().eval_ast(false).bind_this_ptr(this)
        }
        let _ = engine.call_fn_with_options::<Dynamic>(options(&mut this), &mut Scope::new(), &ast, "init", ()).unwrap();
        // A click (and what's typed), then what the dock shows after it
        let mut press = |click: &str, typed: &str| -> String {
            let mut drawn = String::new();
            for (click, typed) in [(click, typed), ("", "")] {
                let ui = FakeUi { click: click.into(), typed: typed.into(), ..Default::default() };
                let _ = engine.call_fn_with_options::<Dynamic>(options(&mut this), &mut Scope::new(), &ast, "ui", (ui.clone(),)).unwrap();
                drawn = ui.drawn.lock().unwrap().join("|");
            }
            drawn
        };
        let smoothing = |v: f32| config::set(config::Config { smoothing: v, ..config::get() });

        assert!(press("", "").contains("No profile yet"));
        assert!(press("➕ Save as new", " ").contains("give it a name first"));
        smoothing(0.1);
        assert!(press("➕ Save as new", "Desk").contains("✔ Desk|"));
        smoothing(0.9);
        assert!(press("", "").contains("✔ Desk (changed)"));
        assert!(press("➕ Save as new", "VR").contains("Desk|✔ VR|"));
        // One click from one to the other
        press("Desk", "");
        assert_eq!(config::get().smoothing, 0.1);
        // Changed: undone, then asked about when leaving it
        smoothing(0.5);
        assert!(!press("↩ Undo changes", "").contains("(changed)"));
        assert_eq!(config::get().smoothing, 0.1);
        smoothing(0.4);
        assert!(press("VR", "").contains("\"Desk\" has unsaved changes."));
        assert_eq!(config::get().smoothing, 0.4, "nothing changes before the answer");
        press("Save them, then VR", "");
        assert_eq!(config::get().smoothing, 0.9);
        press("Desk", "");
        assert_eq!(config::get().smoothing, 0.4, "saved on leaving it");
        // Deleting asks first; the tracking stays
        assert!(press("🗑 Delete Desk", "").contains("Delete \"Desk\"?"));
        let after = press("Delete", "");
        assert!(!after.contains("Desk|") && after.contains("VR"), "{after}");
        assert_eq!(config::get().smoothing, 0.4);
        config::set(before);
    }

    #[test]
    fn the_configuration_window_changes_settings() {
        let _one = SETTINGS.lock().unwrap_or_else(|e| e.into_inner());
        // A nested one keeps what isn't given
        let mut v = json!({ "ifacialmocap": { "enabled": false, "ip": "1.2.3.4", "port": 49983 }, "mirror": false });
        merge(&mut v, json!({ "ifacialmocap": { "enabled": true }, "mirror": true }).as_object().unwrap());
        assert_eq!(v, json!({ "ifacialmocap": { "enabled": true, "ip": "1.2.3.4", "port": 49983 }, "mirror": true }));
        // Through the procedure: Arms on the desk, the iPhone's address trimmed
        let r: Value = serde_json::from_str(&answer(r#"{"action":"assign","part":"Arms","pick":"Desk"}"#)).unwrap();
        assert_eq!(r["done"], json!(true));
        assert_eq!(config::get().assign.arms, super::super::Pick::Only(Source::Desk));
        answer(r#"{"action":"set_config","values":{"ifacialmocap":{"ip":" 192.168.1.20 "}}}"#);
        assert_eq!(config::get().ifacialmocap.ip, "192.168.1.20");
        let parts = r["parts"].as_array().unwrap();
        assert!(parts.iter().any(|p| p["key"] == "Arms" && p["pick"] == "Desk"));
        assert!(r["statuses"].get("Desk").is_some());
    }
}
