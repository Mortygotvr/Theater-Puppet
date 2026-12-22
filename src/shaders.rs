//! Puppet's own shaders, for the 🎨 Shaders tab of its Configuration window
//! (theater-scripts/puppet_configuration.rhai) and its source's properties:
//! the styles (styles.rs) and filters (filters.rs) found, where each comes
//! from (Puppet's, yours, Theater Scene's), the files that don't load and
//! why; one added from a file, a new one from a template, opening one to
//! edit, deleting one of yours, every file read again. Asked through
//! `theater_puppet_command` (remote.rs): `shaders`, `shader_add` {kind,
//! path}, `shader_new` {kind, name}, `shader_open` {file}, `shader_delete`
//! {file} (yours only, to the Recycle Bin), `shader_reload`; each answers the listing, with `error` ("" when done) and `file` (the one made).
//!
//! None of it needs Theater Scene: Puppet runs every .rhai itself. Scene's
//! filter folders are read too when Scene is installed (the same files work
//! in both).

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::{filters, styles};

/// Style or filter
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Style,
    Filter,
}

impl Kind {
    fn parse(s: &str) -> Option<Kind> {
        match s {
            "style" | "styles" => Some(Kind::Style),
            "filter" | "filters" => Some(Kind::Filter),
            _ => None,
        }
    }

    /// Where yours go (made if missing)
    pub fn folder(self) -> PathBuf {
        let dir = crate::config_dir().join(match self {
            Kind::Style => "styles",
            Kind::Filter => "filters",
        });
        let _ = std::fs::create_dir_all(&dir);
        dir
    }
}

/// Where a shader file comes from: "puppet" (shipped with it), "yours"
/// (plugin_config\theater-puppet) or "scene" (Theater Scene's folders)
fn origin(path: &Path) -> &'static str {
    if path.starts_with(crate::config_dir()) {
        "yours"
    } else if path.components().any(|c| c.as_os_str().eq_ignore_ascii_case("theater-scene")) {
        "scene"
    } else {
        "puppet"
    }
}

fn shown(path: &Path) -> String {
    path.display().to_string()
}

/// Every style and filter, the files that don't load, and the folders
pub fn listing() -> Value {
    let entry = |id: &str, name: &str, path: &Path| json!({ "id": id, "name": name, "file": shown(path), "from": origin(path) });
    let styles: Vec<Value> = styles::all().iter().map(|s| entry(&s.id, &s.name, &s.path)).collect();
    let filters: Vec<Value> = filters::all().iter().map(|f| entry(&f.id, &f.name, &f.path)).collect();
    let mut errors: Vec<Value> = Vec::new();
    for (kind, list) in [("style", styles::errors()), ("filter", filters::errors())] {
        for (path, error) in list {
            errors.push(json!({ "kind": kind, "file": shown(&path), "from": origin(&path), "error": error }));
        }
    }
    errors.sort_by(|a, b| a["file"].as_str().cmp(&b["file"].as_str()));
    let scene_folders: Vec<PathBuf> = filters::scene_folders().into_iter().filter(|d| d.is_dir()).collect();
    let scene_filters = filters.iter().filter(|f| f["from"] == "scene").count();
    json!({
        "ok": true,
        "error": "",
        "styles": styles,
        "filters": filters,
        "errors": errors,
        "yours": { "styles": shown(&crate::config_dir().join("styles")), "filters": shown(&crate::config_dir().join("filters")) },
        "scene_found": !scene_folders.is_empty(),
        "scene_folders": scene_folders.iter().map(|d| shown(d)).collect::<Vec<_>>(),
        "scene_filters": scene_filters,
    })
}

/// One of the tab's actions; the listing after it
pub fn act(action: &str, args: &Value) -> Value {
    let text = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let kind = Kind::parse(&text("kind"));
    let done: Result<Option<PathBuf>, String> = match action {
        "shaders" => Ok(None),
        "shader_reload" => {
            styles::rescan();
            filters::rescan();
            crate::log("[Puppet] 🔄 Styles and filters: every file read again");
            Ok(None)
        }
        "shader_new" => match kind {
            Some(kind) => new_shader(kind, &text("name")),
            None => Err("kind: \"style\" or \"filter\"".into()),
        },
        "shader_open" => {
            let file = PathBuf::from(text("file"));
            if known(&file) { open(&file).map(|()| None) } else { Err(format!("{} isn't one of Puppet's styles or filters", file.display())) }
        }
        "shader_delete" => delete(Path::new(&text("file"))).map(|()| None),
        "shader_add" => match kind {
            Some(kind) => add(kind, Path::new(&text("path"))).map(Some),
            None => Err("kind: \"style\" or \"filter\"".into()),
        },
        other => Err(format!("unknown action \"{other}\"")),
    };
    let mut out = listing();
    match done {
        Ok(file) => {
            if let Some(file) = file {
                out["file"] = json!(shown(&file));
            }
        }
        Err(e) => {
            out["ok"] = json!(false);
            out["error"] = json!(e);
        }
    }
    out
}

/// A .rhai picked in the window, kept in your folder once it's checked: it
/// must load, and its ID mustn't be another's (yours of the same ID is
/// replaced: a newer version)
fn add(kind: Kind, from: &Path) -> Result<PathBuf, String> {
    if !from.extension().is_some_and(|x| x.eq_ignore_ascii_case("rhai")) {
        return Err(format!("{}: not a .rhai file", from.display()));
    }
    let what = if kind == Kind::Style { "style" } else { "filter" };
    let (id, name) = match kind {
        Kind::Style => styles::compile(from, 0).map(|s| (s.id, s.name)),
        Kind::Filter => filters::compile(from, 0).map(|f| (f.id, f.name)),
    }
    .map_err(|e| format!("{} doesn't load as a {what}: {e}", from.display()))?;
    let folder = kind.folder();
    let others: Vec<(String, String, PathBuf)> = match kind {
        Kind::Style => styles::all().iter().map(|s| (s.id.clone(), s.name.clone(), s.path.clone())).collect(),
        Kind::Filter => filters::all().iter().map(|f| (f.id.clone(), f.name.clone(), f.path.clone())).collect(),
    };
    let mine = |p: &Path| p.parent() == Some(folder.as_path());
    if let Some((_, other, path)) = others.iter().find(|(i, _, p)| *i == id && !mine(p)) {
        return Err(format!("its ID \"{id}\" is already \"{other}\" ({}): give it an ID of its own (`const ID = \"…\";`)", path.display()));
    }
    // Yours of the same ID: replaced; else the file's own name, or name_2…
    let file = match others.iter().find(|(i, _, p)| *i == id && mine(p)) {
        Some((_, _, path)) => path.clone(),
        None => {
            let stem = from.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| id.clone());
            std::iter::once(folder.join(format!("{stem}.rhai")))
                .chain((2..).map(|n| folder.join(format!("{stem}_{n}.rhai"))))
                .find(|p| !p.exists())
                .unwrap()
        }
    };
    if file != from {
        std::fs::copy(from, &file).map_err(|e| format!("{}: {e}", file.display()))?;
    }
    crate::log(&format!("[Puppet] ➕ Added {what} \"{name}\" ({id}) from {}: {}", from.display(), file.display()));
    rescan(kind);
    Ok(file)
}

/// One of your own styles or filters to the Recycle Bin (never Puppet's or
/// Scene's: those come back with every update)
fn delete(file: &Path) -> Result<(), String> {
    let yours = Kind::Style.folder() == file.parent().unwrap_or(file) || Kind::Filter.folder() == file.parent().unwrap_or(file);
    if !yours || !known(file) || !file.extension().is_some_and(|x| x.eq_ignore_ascii_case("rhai")) {
        return Err(format!("{} isn't one of your styles or filters", file.display()));
    }
    to_recycle_bin(file)?;
    crate::log(&format!("[Puppet] 🗑 {} moved to the Recycle Bin", file.display()));
    styles::rescan();
    filters::rescan();
    Ok(())
}

#[cfg(target_os = "windows")]
fn to_recycle_bin(file: &Path) -> Result<(), String> {
    #[repr(C)]
    struct FileOp {
        hwnd: *mut std::ffi::c_void,
        func: u32,
        from: *const u16,
        to: *const u16,
        flags: u16,
        aborted: i32,
        mappings: *mut std::ffi::c_void,
        title: *const u16,
    }
    unsafe extern "system" {
        fn SHFileOperationW(op: *mut FileOp) -> i32;
    }
    const FO_DELETE: u32 = 3;
    const FOF_SILENT: u16 = 0x4;
    const FOF_NOCONFIRMATION: u16 = 0x10;
    const FOF_ALLOWUNDO: u16 = 0x40;
    const FOF_NOERRORUI: u16 = 0x400;
    // A list of paths, each ended by a 0, the list by another
    let from: Vec<u16> = file.display().to_string().encode_utf16().chain([0, 0]).collect();
    let mut op = FileOp {
        hwnd: std::ptr::null_mut(),
        func: FO_DELETE,
        from: from.as_ptr(),
        to: std::ptr::null(),
        flags: FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI,
        aborted: 0,
        mappings: std::ptr::null_mut(),
        title: std::ptr::null(),
    };
    let r = unsafe { SHFileOperationW(&mut op) };
    if r != 0 || op.aborted != 0 || file.exists() {
        return Err(format!("{} couldn't be moved to the Recycle Bin (error {r})", file.display()));
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn to_recycle_bin(file: &Path) -> Result<(), String> {
    std::fs::remove_file(file).map_err(|e| format!("{}: {e}", file.display()))
}

/// A file the tab may open: a style or filter found, or one that didn't load
fn known(file: &Path) -> bool {
    styles::all().iter().any(|s| s.path == file)
        || filters::all().iter().any(|f| f.path == file)
        || styles::errors().iter().chain(filters::errors().iter()).any(|(p, _)| p == file)
}

/// "My Glow!" -> "my_glow"
fn id_of(name: &str) -> String {
    let mut id = String::new();
    for c in name.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c);
        } else if !id.ends_with('_') && !id.is_empty() {
            id.push('_');
        }
    }
    id.trim_end_matches('_').to_string()
}

/// The ids in use, of styles or of filters
fn ids(kind: Kind) -> Vec<String> {
    match kind {
        Kind::Style => styles::all().iter().map(|s| s.id.clone()).collect(),
        Kind::Filter => filters::all().iter().map(|f| f.id.clone()).collect(),
    }
}

/// `base`, or base_2, base_3… if taken (by a loaded one or a file of yours)
fn free_id(kind: Kind, base: &str) -> String {
    let taken = ids(kind);
    let used = |id: &str| taken.iter().any(|t| t == id) || kind.folder().join(format!("{id}.rhai")).exists();
    if !used(base) {
        return base.to_string();
    }
    (2..).map(|n| format!("{base}_{n}")).find(|id| !used(id)).unwrap()
}

/// A Rhai string's inside: quotes and backslashes escaped
fn quoted(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn new_shader(kind: Kind, name: &str) -> Result<Option<PathBuf>, String> {
    let name = name.trim();
    let base = id_of(name);
    if base.is_empty() {
        return Err("give it a name (letters or numbers)".into());
    }
    let id = free_id(kind, &base);
    let file = kind.folder().join(format!("{id}.rhai"));
    let template = match kind {
        Kind::Style => STYLE_TEMPLATE,
        Kind::Filter => FILTER_TEMPLATE,
    };
    let body = template.replace("{NAME}", &quoted(name)).replace("{ID}", &id);
    std::fs::write(&file, body).map_err(|e| format!("{}: {e}", file.display()))?;
    crate::log(&format!("[Puppet] ✨ New {kind:?} \"{name}\": {}", file.display()));
    rescan(kind);
    let _ = open(&file);
    Ok(Some(file))
}

fn rescan(kind: Kind) {
    match kind {
        Kind::Style => styles::rescan(),
        Kind::Filter => filters::rescan(),
    }
}

/// A file in the program Windows opens it with (Notepad when .rhai has
/// none), a folder in Explorer
pub fn open(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        unsafe extern "system" {
            fn ShellExecuteW(hwnd: *mut std::ffi::c_void, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize;
        }
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let target = wide(&path.display().to_string());
        let shell = |op: &str, file: &[u16], params: Option<&[u16]>| unsafe {
            ShellExecuteW(std::ptr::null_mut(), wide(op).as_ptr(), file.as_ptr(), params.map_or(std::ptr::null(), |p| p.as_ptr()), std::ptr::null(), 1)
        };
        // Above 32: it opened
        if shell("open", &target, None) > 32 {
            return Ok(());
        }
        if path.is_file() {
            let quoted = wide(&format!("\"{}\"", path.display()));
            if shell("open", &wide("notepad.exe"), Some(&quoted)) > 32 {
                return Ok(());
            }
        }
        Err(format!("Windows couldn't open {}", path.display()))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new("xdg-open").arg(path).spawn().map(|_| ()).map_err(|e| format!("{}: {e}", path.display()))
    }
}

const STYLE_TEMPLATE: &str = r#"// {NAME}: a style of your own. A style shades the avatar in 3D, in the
// source's Style slots: `c` is the colour the slots above it made (the
// texture's, in the first). What a Surface has (normal, light, view, uv,
// time, screen…) is listed at the top of Theater Puppet's src/styles.rs.
//
// Save and it reloads at once. A mistake keeps the last good version
// running; the error is in Puppet Configuration → 🎨 Shaders and the log.

const ID = "{ID}";   // kept in scenes: don't change it once it's used
const NAME = "{NAME}";

const SHADER = `
uniform float amount;
uniform float4 tint;

float4 style(Surface s, float4 c)
{
	// Brighter towards the light, tinted
	float lit = saturate(dot(normalize(s.normal), normalize(s.light))) * 0.5 + 0.5;
	float3 col = lerp(c.rgb, c.rgb * tint.rgb * lit, amount);
	return float4(col, c.a);
}
`;

fn defaults() {
    #{ amount: 0.5, tint: 0xFFFFE0C0 }
}

fn properties() {
    [
        slider("amount", "Amount", 0.0, 1.0, 0.01),
        color("tint", "Tint"),
    ]
}

fn tick(dt) {
    let s = this.settings;
    #{ amount: s.amount, tint: color_vec(s.tint) }
}
"#;

const FILTER_TEMPLATE: &str = r#"// {NAME}: a filter of your own. A filter works on the whole avatar as one
// finished picture, in the source's Filter slots, top to bottom. It's
// Theater Scene's filter format: the same file works in Scene too.
// In Puppet a shader may also read `gbuf` (each pixel's normal in rgb, its
// distance in a) when it declares `uniform texture2d gbuf;`.
//
// Save and it reloads at once. A mistake keeps the last good version
// running; the error is in Puppet Configuration → 🎨 Shaders and the log.

const ID = "{ID}";   // kept in scenes: don't change it once it's used
const NAME = "{NAME}";
const BLEND = "premultiplied";

const SHADER = `
uniform float4x4 ViewProj;
uniform texture2d image;
uniform float amount;
uniform float4 tint;

sampler_state linear_clamp {
	Filter   = Linear;
	AddressU = Clamp;
	AddressV = Clamp;
};

struct VertData {
	float4 pos : POSITION;
	float2 uv  : TEXCOORD0;
};

VertData VSDefault(VertData v)
{
	VertData o;
	o.pos = mul(float4(v.pos.xyz, 1.0), ViewProj);
	o.uv = v.uv;
	return o;
}

float4 PSFilter(VertData v) : TARGET
{
	float4 c = image.Sample(linear_clamp, v.uv);
	// The picture is premultiplied: tint what's there, keep its alpha
	float3 col = lerp(c.rgb, c.rgb * tint.rgb, amount);
	return float4(col, c.a);
}

technique Draw
{
	pass
	{
		vertex_shader = VSDefault(v);
		pixel_shader  = PSFilter(v);
	}
}
`;

fn defaults() {
    #{ amount: 0.5, tint: 0xFFC0D8FF }
}

fn properties() {
    [
        slider("amount", "Amount", 0.0, 1.0, 0.01),
        color("tint", "Tint"),
    ]
}

fn tick(dt) {
    let s = this.settings;
    let t = s.tint;
    #{
        amount: s.amount,
        tint: [((t >> 16) & 255) / 255.0, ((t >> 8) & 255) / 255.0, (t & 255) / 255.0, 1.0],
    }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// The Configuration window's script (its 🎨 Shaders tab included) is valid Rhai
    #[test]
    fn the_configuration_window_parses() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("theater-scripts").join("puppet_configuration.rhai");
        let mut engine = rhai::Engine::new();
        engine.set_max_expr_depths(256, 256);
        engine.compile(std::fs::read_to_string(path).unwrap()).unwrap();
    }

    /// A file goes to the Recycle Bin and is gone from its folder
    #[test]
    fn a_file_goes_to_the_recycle_bin() {
        let file = std::env::temp_dir().join(format!("puppet_recycle_test_{}.rhai", std::process::id()));
        std::fs::write(&file, "// a test file of Theater Puppet's, safe to delete\n").unwrap();
        to_recycle_bin(&file).unwrap();
        assert!(!file.exists());
    }

    #[test]
    fn names_make_ids() {
        assert_eq!(id_of("My Glow!"), "my_glow");
        assert_eq!(id_of("  2-tone  shade "), "2_tone_shade");
        assert_eq!(id_of("!!!"), "");
    }

    /// Both templates load as they're written
    #[test]
    fn the_templates_compile() {
        let dir = std::env::temp_dir().join(format!("puppet_shader_templates_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let style = dir.join("t_style.rhai");
        std::fs::write(&style, STYLE_TEMPLATE.replace("{NAME}", &quoted("Test \"style\"")).replace("{ID}", "t_style")).unwrap();
        let s = styles::compile(&style, 1).unwrap();
        assert_eq!((s.id.as_str(), s.name.as_str()), ("t_style", "Test \"style\""));
        assert_eq!(s.props.len(), 2);
        let filter = dir.join("t_filter.rhai");
        std::fs::write(&filter, FILTER_TEMPLATE.replace("{NAME}", "Test filter").replace("{ID}", "t_filter")).unwrap();
        let f = filters::compile(&filter, 1).unwrap();
        assert_eq!((f.id.as_str(), f.premultiplied), ("t_filter", true));
        assert!(f.shader.contains("technique Draw"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
