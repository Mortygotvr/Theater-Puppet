// Theater Puppet's Configuration window: every tracking option in one place,
// a tab for each way of tracking. A Theater Scene Rhai window (KIND
// "window": its entry in the Theater menu opens it). It asks Puppet through its
// OBS procedures:
// - theater_puppet_tracking (src/tracking/dock.rs): the tracking settings
//   every Puppet follows (tracking.json), statuses, calibrations;
// - theater_puppet_command (src/remote.rs): one Puppet source's own
//   settings (Follow tracking, the controller's and the desk's place, hands,
//   models), for the tabs with a "Puppet" list; and Puppet's styles and
//   filters, for the 🎨 Shaders tab (src/shaders.rs).
const ID = "theater_puppet_configuration";
const NAME = "⚙ Puppet Configuration";
const KIND = "window";

fn init() {
    this.tab = "General";
    this.puppet = "";
    // Picked in the list (else: the Puppet on screen)
    this.picked = false;
    this.note = "";
    this.edits = #{};
    this.lists = #{ cameras: [], controllers: [], audio: [] };
    this.frames = 0;
    // The 🎨 Shaders tab: the name typed for a new one
    this.new_name = "";
    // The file asked about before it's deleted ("": none)
    this.deleting = "";
}

fn tabs() {
    [
        ["General", "🎯 General"], ["IFacialMocap", "📱 iFacialMocap"], ["MediaPipe", "📷 MediaPipe"], ["SteamVr", "🥽 SteamVR"],
        ["Telemetry", "📡 VR telemetry"], ["Leap", "🖐 Leap Motion"], ["Controller", "🎮 Controller"], ["Desk", "⌨ Keyboard & mouse"], ["Microphone", "🎤 Microphone"], ["Discord", "💬 Discord"], ["Network", "🌐 Network"],
        ["Animations", "🎬 Animations"], ["Shaders", "🎨 Shaders"],
    ]
}

fn tracking(args) {
    call_proc("theater_puppet_tracking", args)
}

fn set_cfg(values) {
    tracking(#{ action: "set_config", values: values })
}

/// A choice among [value, label] pairs; the value picked
fn pick(ui, title, value, pairs) {
    let labels = [];
    let current = "";
    for p in pairs {
        labels.push(p[1]);
        if p[0] == value { current = p[1]; }
    }
    let chosen = ui.choice(title, current, labels);
    for p in pairs {
        if p[1] == chosen { return p[0]; }
    }
    value
}

/// A tracking setting's slider (`group`: its object, like "ifacialmocap", or "")
fn cfg_slider(ui, c, key, label, lo, hi) {
    let v = ui.slider(label, c[key], lo, hi);
    if v != c[key] {
        let m = #{};
        m[key] = v;
        set_cfg(m);
    }
}

fn cfg_check(ui, c, key, label) {
    let v = ui.checkbox(label, c[key]);
    if v != c[key] {
        let m = #{};
        m[key] = v;
        set_cfg(m);
    }
}

/// A VR input's feel (`group`: telemetry_feel or steamvr_feel): how much of
/// each part's movement the avatar copies, and its own smoothing
fn feel_sliders(ui, c, group) {
    ui.separator();
    ui.strong("How much of your movement the avatar copies");
    ui.small("1: all of it; 0: none (the idle pose). VR follows every lean and step: lower keeps the avatar calmer.");
    let f = c[group];
    for pair in [["head_turn", "Head turn"], ["head_move", "Head position"], ["hands", "Hands"], ["hips", "Hips"], ["feet", "Feet"], ["smoothing", "Smoothing (on top of General's)"]] {
        let v = ui.slider(pair[1], f[pair[0]], 0.0, 1.0);
        if v != f[pair[0]] {
            let inner = #{};
            inner[pair[0]] = v;
            let m = #{};
            m[group] = inner;
            set_cfg(m);
        }
    }
}

/// An input's on / off (its object's `enabled`, or the setting itself)
fn input_on(ui, c, key, label) {
    let obj = type_of(c[key]) == "map";
    let on = if obj { c[key].enabled } else { c[key] };
    let v = ui.checkbox(label, on);
    if v != on {
        let m = #{};
        m[key] = if obj { #{ enabled: v } } else { v };
        set_cfg(m);
    }
    v
}

/// One Puppet's own settings: a slider, a check, a choice
fn avatar_set(puppet, key, v) {
    let m = #{};
    m[key] = v;
    call_proc("theater_puppet_command", #{ action: "avatar_set", source: puppet, values: m })
}

fn av_slider(ui, puppet, a, key, label, lo, hi) {
    let v = ui.slider(label, a[key], lo, hi);
    if v != a[key] { avatar_set(puppet, key, v); }
}

fn av_check(ui, puppet, a, key, label) {
    let v = ui.checkbox(label, a[key]);
    if v != a[key] { avatar_set(puppet, key, v); }
}

fn av_pick(ui, puppet, a, key, label, pairs) {
    let v = pick(ui, label, a[key], pairs);
    if v != a[key] { avatar_set(puppet, key, v); }
}

fn status_line(ui, s, source) {
    ui.small(`Now: ${s.statuses[source]}`);
}

/// Windows Firewall, for the inputs that receive from the network: whether
/// OBS is let in, and a button that asks Windows to let it in
fn firewall_line(ui, s) {
    if !("firewall" in s) || s.firewall.state == "unsupported" { return; }
    let fw = s.firewall;
    ui.separator();
    if fw.state == "allowed" {
        ui.small(`🛡 ${fw.text}`);
    } else {
        ui.label(`🛡 ${fw.text}`);
    }
    ui.row();
    if fw.can_fix {
        if ui.button("🛡 Let OBS through Windows Firewall…") {
            tracking(#{ action: "firewall_allow" });
        }
    }
    if ui.button("Check again") {
        tracking(#{ action: "firewall_check" });
    }
    ui.end();
    if fw.can_fix {
        ui.small("Windows asks for permission (an administrator prompt). OBS is let in on home (Private) networks only.");
    }
    if "asked" in fw { ui.small(fw.asked); }
}

fn ui(ui) {
    this.frames += 1;
    // The cameras and controllers now and then (asking OBS takes a moment)
    let lists = this.frames % 20 == 1;
    let s = tracking(#{ action: "get", lists: lists });
    if type_of(s) != "map" || !("config" in s) {
        ui.label("Theater Puppet isn't loaded.");
        ui.repaint_after(2.0);
        return;
    }
    if lists {
        this.lists = #{ cameras: s.cameras, controllers: s.controllers, audio: s.audio_sources };
    }
    let c = s.config;

    // The tabs, in two rows
    let all = tabs();
    for r in [0, 1] {
        ui.row();
        let from = if r == 0 { 0 } else { 5 };
        let to = if r == 0 { 5 } else { all.len() };
        for i in from..to {
            if ui.selectable(all[i][1], this.tab == all[i][0]) {
                this.tab = all[i][0];
                this.note = "";
            }
        }
        ui.end();
    }
    ui.separator();

    // The Puppet sources, for the tabs that change one of them
    let puppets = [];
    let showing = [];
    let listed = call_proc("theater_puppet_command", #{ action: "list" });
    if type_of(listed) == "map" && "puppets" in listed {
        for p in listed.puppets {
            puppets.push(p.source);
            if "showing" in p && p.showing { showing.push(p.source); }
        }
    }
    // The one on screen, until one is picked in the list (the first on
    // screen; none on screen: the first)
    if !puppets.contains(this.puppet) { this.picked = false; }
    if !this.picked && puppets.len() > 0 {
        if !showing.contains(this.puppet) {
            this.puppet = if showing.len() > 0 { showing[0] } else { puppets[0] };
        }
    }
    let avatar = ();
    if ["General", "Controller", "Desk"].contains(this.tab) {
        if puppets.len() == 0 {
            ui.small("No Puppet source yet: add a 🎭 Theater Puppet source.");
        } else {
            if puppets.len() > 1 {
                let pairs = [];
                for p in puppets {
                    pairs.push([p, if showing.contains(p) { `${p} (on screen)` } else { p }]);
                }
                let chosen = pick(ui, "Puppet (the settings below are this one's)", this.puppet, pairs);
                if chosen != this.puppet {
                    this.puppet = chosen;
                    this.picked = true;
                }
            } else {
                ui.small(`Puppet: ${this.puppet}`);
            }
            let got = call_proc("theater_puppet_command", #{ action: "avatar", source: this.puppet });
            if type_of(got) == "map" && "settings" in got { avatar = got.settings; }
        }
    }

    switch this.tab {
        "Shaders" => {
            ui.strong("Puppet's shaders, written in Rhai");
            ui.small("Styles shade the avatar in 3D (a Puppet source's Style slots). Filters work on the finished picture (its Filter slots). Puppet runs them itself, so it doesn't need Theater Scene. When Theater Scene is installed, Puppet also loads Scene's filters: the same files work in both.");
            let r = call_proc("theater_puppet_command", #{ action: "shaders" });
            if type_of(r) != "map" || !("styles" in r) {
                ui.small("Theater Puppet isn't loaded.");
            } else {
                let act = ();
                ui.row();
                this.new_name = ui.text_box(this.new_name, "New one's name, like Soft glow");
                if ui.button("✨ New style") { act = #{ action: "shader_new", kind: "style", name: this.new_name }; }
                if ui.button("✨ New filter") { act = #{ action: "shader_new", kind: "filter", name: this.new_name }; }
                ui.end();
                ui.row();
                if ui.button("➕ Add style…") {
                    let p = pick_file("Add a style", "Rhai style (*.rhai) | *.rhai");
                    if p != "" { act = #{ action: "shader_add", kind: "style", path: p }; }
                }
                if ui.button("➕ Add filter…") {
                    let p = pick_file("Add a filter", "Rhai filter (*.rhai) | *.rhai");
                    if p != "" { act = #{ action: "shader_add", kind: "filter", path: p }; }
                }
                if ui.button("🔄 Reload all") { act = #{ action: "shader_reload" }; }
                ui.end();
                ui.small("Added or made here, a style or filter is in every Puppet's Style or Filter lists (its properties). Edited and saved, it reloads at once.");
                if this.note != "" { ui.small(this.note); }

                if r.errors.len() > 0 {
                    ui.separator();
                    ui.colored("⚠️ Not loaded. Fix and save: it reloads, and the last good version keeps running meanwhile.", 0xFFEF4444);
                    for e in r.errors {
                        ui.row();
                        if ui.button("✏") { act = #{ action: "shader_open", file: e.file }; }
                        if e.from == "yours" && ui.button("🗑") { act = #{ action: "shader_delete", file: e.file }; }
                        ui.colored(`${e.file}: ${e.error}`, 0xFFEF4444);
                        ui.end();
                    }
                }
                for part in [["styles", "🖌 Styles"], ["filters", "🧪 Filters"]] {
                    ui.separator();
                    ui.strong(part[1]);
                    for sh in r[part[0]] {
                        ui.row();
                        if sh.from == "yours" {
                            if ui.button("✏ Edit") { act = #{ action: "shader_open", file: sh.file }; }
                            if this.deleting == sh.file {
                                if ui.button("🗑 Yes, delete") { act = #{ action: "shader_delete", file: sh.file }; this.deleting = ""; }
                                if ui.button("Keep it") { this.deleting = ""; }
                            } else if ui.button("🗑") {
                                this.deleting = sh.file;
                            }
                        }
                        let from = switch sh.from { "yours" => "yours", "scene" => "Theater Scene's", _ => "Puppet's" };
                        ui.label(sh.name);
                        ui.small(`(${from})`);
                        ui.end();
                        if this.deleting == sh.file {
                            ui.small("Goes to the Recycle Bin. A Puppet using it shows the slot empty until you pick another.");
                        }
                    }
                }
                ui.separator();
                if r.scene_found {
                    let folders = "";
                    for d in r.scene_folders {
                        if folders != "" { folders += ", "; }
                        folders += d;
                    }
                    ui.small(`Theater Scene's filters: ${r.scene_filters} loaded, from ${folders}`);
                } else {
                    ui.small("Theater Scene isn't installed here: Puppet uses its own shaders and yours. With Scene, its filters are listed here too.");
                }

                if type_of(act) == "map" {
                    let got = call_proc("theater_puppet_command", act);
                    this.note = if type_of(got) != "map" {
                        "Theater Puppet isn't loaded."
                    } else if got.error != "" {
                        `⚠️ ${got.error}`
                    } else if "file" in got && act.action == "shader_add" {
                        `Added: ${got.file}`
                    } else if "file" in got {
                        `Made ${got.file} (open in your editor)`
                    } else if act.action == "shader_reload" {
                        "Every style and filter read again."
                    } else if act.action == "shader_delete" {
                        "Moved to the Recycle Bin."
                    } else {
                        ""
                    };
                    if act.action == "shader_new" && type_of(got) == "map" && got.error == "" { this.new_name = ""; }
                }
            }
            ui.repaint_after(1.0);
        },
        "Animations" => {
            ui.strong("Animations every Puppet plays");
            ui.small("Mixamo's .dae (downloaded \"With Skin\") or Theater Rig's animation .glb: added here, they're in each Puppet's Animation list and in Scene's redeems, on every avatar.");
            if ui.button("➕ Add animation…") {
                let p = pick_file("Add an animation", "Animations (*.dae, *.glb) | *.dae *.glb");
                if p != "" {
                    let r = call_proc("theater_puppet_command", #{ action: "anim_add", path: p });
                    this.note = if type_of(r) != "map" {
                        "Theater Puppet isn't loaded."
                    } else if "ok" in r && r.ok {
                        let names = "";
                        for c in r.clips {
                            if names != "" { names += ", "; }
                            names += c.name;
                        }
                        `Added ${r.file}: ${names}`
                    } else {
                        `Not added: ${r.error}`
                    };
                }
            }
            if this.note != "" { ui.small(this.note); }
            ui.separator();
            let lib = call_proc("theater_puppet_command", #{ action: "anim_library" });
            if type_of(lib) != "map" || !("files" in lib) {
                ui.small("Theater Puppet isn't loaded.");
            } else if lib.files.len() == 0 {
                ui.small("None yet: ➕ Add animation…");
            } else {
                for f in lib.files {
                    ui.row();
                    if ui.button("✕") {
                        call_proc("theater_puppet_command", #{ action: "anim_remove", file: f.file });
                        this.note = `Removed ${f.file}`;
                    }
                    if f.error != "" {
                        ui.colored(`${f.file}: ${f.error}`, 0xFFEF4444);
                    } else {
                        let names = "";
                        for c in f.clips {
                            if names != "" { names += ", "; }
                            names += `${c.name} (${round(c.seconds * 10.0) / 10.0} s)`;
                        }
                        ui.label(`${f.file}: ${names}`);
                    }
                    ui.end();
                }
                ui.small(`Kept in ${lib.folder}`);
            }
        },
        "General" => {
            if type_of(avatar) == "map" {
                av_check(ui, this.puppet, avatar, "tracked", "This Puppet follows tracking");
                ui.separator();
            }
            ui.strong("What tracks what");
            ui.small("For each part of the avatar, the input that drives it. Auto: whichever of its inputs sent last.");
            // The Puppet picked above: its own (a part never set there shows what
            // it went by until now, every Puppet's, and takes the pick)
            let own = type_of(avatar) == "map";
            for p in s.parts {
                let pairs = [["auto", "Auto"]];
                for i in p.inputs { pairs.push(i); }
                pairs.push(["off", "Off"]);
                if own {
                    let k = `assign.${p.key}`;
                    let now = if k in avatar && avatar[k] != "" { avatar[k] } else { p.pick };
                    let v = pick(ui, p.name, now, pairs);
                    if v != now { avatar_set(this.puppet, k, v); }
                } else {
                    let v = pick(ui, p.name, p.pick, pairs);
                    if v != p.pick {
                        tracking(#{ action: "assign", part: p.key, pick: v });
                    }
                }
            }
            ui.separator();
            ui.strong("How it feels");
            cfg_check(ui, c, "mirror", "Mirror (your left moves the avatar's right)");
            cfg_slider(ui, c, "head_strength", "Head turn strength", 0.0, 1.5);
            // (Not there: the plugin is older than this window)
            if "head_nod" in c {
                cfg_slider(ui, c, "head_nod", "Head up and down (1 all of it, 0 stays level)", 0.0, 1.0);
            }
            cfg_slider(ui, c, "spine_lean", "Lean with the spine and hips before the legs bend", 0.0, 1.0);
            cfg_slider(ui, c, "torso_follow", "Torso turns with the head", 0.0, 1.0);
            cfg_slider(ui, c, "smoothing", "Smoothing (0 raw, 1 smooth but a little late)", 0.0, 1.0);
            cfg_slider(ui, c, "user_height", "Your height (metres)", 1.0, 2.2);
        },
        "IFacialMocap" => {
            input_on(ui, c, "ifacialmocap", "iFacialMocap (iPhone)");
            status_line(ui, s, "IFacialMocap");
            firewall_line(ui, s);
            this.phone_address(ui, c, "ifacialmocap");
            if ui.button("Re-centre head") {
                tracking(#{ action: "ifacialmocap_recentre" });
            }
            ui.small("Sit as you normally do, then click. Head position: set it to iFacialMocap in General.");
            // (Not there: the plugin is older than this window)
            if "ifacialmocap_remove_smile" in c {
                cfg_slider(ui, c, "ifacialmocap_remove_smile", "Remove smile (0 as the phone sees it, 1 no smile)", 0.0, 1.0);
                ui.small("The avatar smiles when you don't: relax your face and raise it until the smile goes. A big smile still shows.");
            }
            this.ifacialmocap_log(ui, s);
        },
        "MediaPipe" => {
            input_on(ui, c, "mediapipe", "MediaPipe (webcam: body and face)");
            status_line(ui, s, "MediaPipe");
            let pairs = [["", "(none)"]];
            for cam in this.lists.cameras { pairs.push([cam[1], cam[0]]); }
            let cam = pick(ui, "Camera", c.camera, pairs);
            if cam != c.camera { set_cfg(#{ camera: cam }); }
            ui.row();
            if ui.button("Re-centre head") { tracking(#{ action: "mediapipe_recentre" }); }
            if ui.button("Restart") { tracking(#{ action: "mediapipe_restart" }); }
            ui.end();
            ui.small("Re-centre: sit as you normally do, then click.");
        },
        "SteamVr" => {
            input_on(ui, c, "steamvr", "SteamVR (headset, controllers, trackers)");
            status_line(ui, s, "SteamVr");
            feel_sliders(ui, c, "steamvr_feel");
        },
        "Telemetry" => {
            input_on(ui, c, "telemetry", "VR telemetry (head, hands, fingers and eyes from the headset, no SteamVR here)");
            status_line(ui, s, "Telemetry");
            this.phone_address(ui, c, "telemetry");
            ui.small("The address: the Steam Frame's, with Theater Frame on it (or the PC's that runs VRtoUnity: no eyes from there).");
            cfg_slider(ui, c, "telemetry_scale", "Scale (reach)", 0.5, 3.0);
            cfg_slider(ui, c, "telemetry_brows", "Eyebrows (from your eyes)", 0.0, 1.5);
            ui.label("Eyes, fitted to you (Theater Frame):");
            cfg_slider(ui, c, "telemetry_iris_above", "Iris shown above, open (pixels): more = less open", 10.0, 45.0);
            cfg_slider(ui, c, "telemetry_iris_below", "Iris shown below, open (pixels): more = squints sooner", 5.0, 25.0);
            cfg_slider(ui, c, "telemetry_gaze_up", "Gaze up (+) or down (-), degrees", -30.0, 30.0);
            cfg_slider(ui, c, "telemetry_gaze_right", "Gaze right (+) or left (-), degrees", -30.0, 30.0);
            cfg_slider(ui, c, "telemetry_gaze_strength", "Gaze strength", 0.5, 3.0);
            ui.label(`T-pose: ${s.telemetry_calibration}`);
            ui.row();
            if ui.button("Calibrate (press both triggers)") { tracking(#{ action: "telemetry_calibrate", now: false }); }
            if ui.button("Now") { tracking(#{ action: "telemetry_calibrate", now: true }); }
            if ui.button("Reset") { tracking(#{ action: "telemetry_reset" }); }
            ui.end();
            ui.small("Stand in a T-pose, arms out, palms down, looking ahead.");
            feel_sliders(ui, c, "telemetry_feel");
        },
        "Leap" => {
            input_on(ui, c, "leap", "Leap Motion (hands)");
            status_line(ui, s, "Leap");
            cfg_check(ui, c, "leap_on_head", "The Leap is on the headset, not on the desk");
            cfg_slider(ui, c, "leap_height", "Hands higher (+) or lower (-), metres", -0.6, 0.6);
            cfg_slider(ui, c, "leap_forward", "Hands forward (+) or back (-), metres", -0.6, 0.6);
            ui.row();
            if ui.button("Centre on my hands now") {
                let r = tracking(#{ action: "leap_centre" });
                this.note = if r.done { "Centred: hands where they are now rest in front of the avatar." } else { "No hands seen: hold them over the Leap, then click." };
            }
            if ui.button("Reset") {
                set_cfg(#{ leap_height: 0.0, leap_forward: 0.0 });
                this.note = "";
            }
            ui.end();
            if this.note != "" { ui.small(this.note); }
        },
        "Controller" => {
            input_on(ui, c, "controller", "Controller (the avatar holds one and presses its buttons)");
            status_line(ui, s, "Controller");
            ui.small("Set Arms to \"Controller (held)\" in General.");
            let backend = pick(ui, "Read through", c.controller.backend, [["auto", "Auto (XInput, else SDL)"], ["xinput", "XInput (Xbox controllers, Steam Input)"], ["sdl", "SDL (any controller: PlayStation, Switch Pro…)"]]);
            if backend != c.controller.backend { set_cfg(#{ controller: #{ backend: backend } }); }
            let pairs = [["", "The first one found"]];
            for d in this.lists.controllers { pairs.push([d[1], d[0]]); }
            let device = pick(ui, "Which one", c.controller.device, pairs);
            if device != c.controller.device { set_cfg(#{ controller: #{ device: device } }); }
            if type_of(avatar) == "map" {
                ui.separator();
                ui.strong(`On ${this.puppet}`);
                av_slider(ui, this.puppet, avatar, "controller_up", "Height (0 = the lowest), metres", 0.0, 0.4);
                av_slider(ui, this.puppet, avatar, "controller_forward", "Closer (-) or farther (+), metres", -0.2, 0.3);
                av_slider(ui, this.puppet, avatar, "controller_hand_up", "Hands lower (-) or higher (+), metres", -0.1, 0.15);
                av_slider(ui, this.puppet, avatar, "controller_hand_apart", "Hands closer (-) or wider (+), metres each", -0.05, 0.15);
                av_slider(ui, this.puppet, avatar, "controller_hand_roll", "Hands rotation (degrees)", -90.0, 90.0);
                av_slider(ui, this.puppet, avatar, "controller_hand_forward", "Hands back (-) or forward (+), metres", -0.1, 0.1);
                av_slider(ui, this.puppet, avatar, "controller_thumb_lift", "Thumbs lower (-) or higher (+)", -0.6, 0.6);
                this.model_path(ui, avatar, "controller_model", "Controller GLB (empty: the built-in one)");
            }
        },
        "Desk" => {
            input_on(ui, c, "desk", "Keyboard & mouse (the avatar at a desk, typing and mousing)");
            status_line(ui, s, "Desk");
            ui.small("Set Arms to \"Keyboard & mouse (at a desk)\" in General.");
            if type_of(avatar) == "map" {
                ui.separator();
                ui.strong(`On ${this.puppet}`);
                av_pick(ui, this.puppet, avatar, "desk_hands", "Hands", [["gaming", "One on the keys, the other on the mouse (gaming)"], ["switching", "Both typing; one goes to the mouse while it's used"], ["typing", "Both on the keys (typing only)"]]);
                av_pick(ui, this.puppet, avatar, "desk_keys", "What the keys show", [["area", "Area: WASD, Space, Shift, Ctrl exactly; others only tap (typing can't be read)"], ["exact", "Exact: every key (viewers could read your typing)"], ["motion", "Motion only: fingers tap, no keys shown"]]);
                av_check(ui, this.puppet, avatar, "desk_left_handed", "Left-handed (the mouse on the left)");
                av_slider(ui, this.puppet, avatar, "desk_up", "Keyboard & mouse lower (-) or higher (+), metres", -0.25, 0.6);
                av_slider(ui, this.puppet, avatar, "desk_forward", "Keyboard & mouse closer (-) or farther (+), metres", -0.2, 0.3);
                av_slider(ui, this.puppet, avatar, "desk_left_hand_up", "Left hand lower (-) or higher (+), metres", -0.1, 0.15);
                av_slider(ui, this.puppet, avatar, "desk_left_hand_forward", "Left hand back (-) or forward (+), metres", -0.1, 0.1);
                av_slider(ui, this.puppet, avatar, "desk_right_hand_up", "Right hand lower (-) or higher (+), metres", -0.1, 0.15);
                av_slider(ui, this.puppet, avatar, "desk_right_hand_forward", "Right hand back (-) or forward (+), metres", -0.1, 0.1);
                av_slider(ui, this.puppet, avatar, "desk_hand_tilt", "Hands tilted back (-) or forward (+), degrees", -45.0, 45.0);
                av_slider(ui, this.puppet, avatar, "desk_curl", "Fingers straighter (-) or more curled (+)", -0.6, 0.8);
                av_slider(ui, this.puppet, avatar, "desk_mouse_fingers", "Mouse: index & middle fingers higher (-) or lower (+), degrees", -45.0, 60.0);
                this.model_path(ui, avatar, "desk_model", "Keyboard & mouse GLB (empty: the built-in one)");
            }
        },
        "Microphone" => {
            input_on(ui, c, "microphone", "Microphone (the mouth opens as you speak)");
            ui.small(`Now: ${s.microphone_status}`);
            let m = c.microphone;
            // Its source: one of OBS's sources with sound
            let pairs = [["", "(choose the microphone's source)"]];
            for a in this.lists.audio { pairs.push([a, a]); }
            if m.source != "" && !this.lists.audio.contains(m.source) { pairs.push([m.source, `${m.source} (not in OBS now)`]); }
            let v = pick(ui, "Source", m.source, pairs);
            if v != m.source { set_cfg(#{ microphone: #{ source: v } }); }
            ui.small("Its sound after its own filters (noise suppression first is best). The source needs nothing on it.");
            ui.separator();
            for t in [["intensity", "Intensity (how wide the mouth opens)", 0.0, 3.0], ["gate_db", "Noise gate (dB): quieter than this, the mouth stays shut", -80.0, -10.0], ["smoothing", "Smoothing (0 jumpy, 1 soft)", 0.0, 1.0]] {
                let v = ui.slider(t[1], m[t[0]], t[2], t[3]);
                if v != m[t[0]] {
                    let inner = #{};
                    inner[t[0]] = v;
                    set_cfg(#{ microphone: inner });
                }
            }
            let vw = ui.checkbox("Vowels (A, I, U, E, O shapes; off: it only opens)", m.vowels);
            if vw != m.vowels { set_cfg(#{ microphone: #{ vowels: vw } }); }
            let md = pick(ui, "With a tracked face (iFacialMocap…)", m.mode, [["add", "Add (the more open of the two)"], ["replace", "Replace the mouth (the face keeps eyes, brows…)"], ["fallback", "Only when no face is tracked"]]);
            if md != m.mode { set_cfg(#{ microphone: #{ mode: md } }); }
            let sh = pick(ui, "Vowel shapes", m.shapes, [["vrm", "VRM (Fcl_MTH_A, I, U, E, O, or the keys below)"], ["arkit", "ARKit (jawOpen, mouthFunnel, mouthPucker…)"]]);
            if sh != m.shapes { set_cfg(#{ microphone: #{ shapes: sh } }); }
            if m.shapes == "vrm" {
                ui.small("Each vowel's shape key (empty: Fcl_MTH_A, I, U, E, O)");
                let vowels = ["A", "I", "U", "E", "O"];
                for i in 0..5 {
                    ui.row();
                    ui.label(vowels[i]);
                    let k = `mic_key_${i}`;
                    let shown = if k in this.edits { this.edits[k] } else { m.keys[i] };
                    let typed = ui.text_box(shown, `Fcl_MTH_${vowels[i]}`);
                    if ui.button("Apply") || ui.entered() {
                        let keys = m.keys;
                        let t = typed;
                        t.trim();
                        keys[i] = t;
                        set_cfg(#{ microphone: #{ keys: keys } });
                        this.edits.remove(k);
                    } else if typed != m.keys[i] {
                        this.edits[k] = typed;
                    }
                    ui.end();
                }
            }
            ui.small("Every Theater Puppet hears it (each source's 🎤 Voice can pick another). (The older \"Puppet Lipsync\" audio filter still works; use one or the other.)");
        },
        "Discord" => {
            // 💬 Discord: who in a call talks; each avatar set to one of them
            // (its source's 🎤 Voice: their Discord user number)
            let d = c.discord;
            let don = ui.checkbox("On: avatars set to a person in a Discord call move as they talk", d.enabled);
            if don != d.enabled { set_cfg(#{ discord: #{ enabled: don } }); }
            ui.small(`Now: ${s.discord_status}`);
            ui.small(`Audio: ${s.discord_sound_status}`);
            ui.separator();
            ui.strong("The voice channel (the room)");
            ui.row();
            ui.label("Voice channel id(s)");
            let shown = if "discord_channels" in this.edits { this.edits.discord_channels } else { d.channels };
            let typed = ui.text_box(shown, "123456789012345678, …");
            if ui.button("Apply") || ui.entered() {
                let t = typed;
                t.trim();
                set_cfg(#{ discord: #{ channels: t } });
                this.edits.remove("discord_channels");
            } else if typed != d.channels {
                this.edits.discord_channels = typed;
            }
            ui.end();
            ui.small("In Discord: Settings → Advanced → Developer Mode on, then right-click the voice channel → Copy Channel ID. Several: commas between. The Discord app must be running on this PC.");
            ui.separator();
            ui.strong("Audio source");
            let pairs = [["", "(none)"]];
            for a in this.lists.audio { pairs.push([a, a]); }
            if d.source != "" && !this.lists.audio.contains(d.source) { pairs.push([d.source, `${d.source} (not in OBS now)`]); }
            let v = pick(ui, "Audio source", d.source, pairs);
            if v != d.source { set_cfg(#{ discord: #{ source: v } }); }
            ui.separator();
            let tg = pick(ui, "Several talking at once", d.together, [["flap", "Each jaw flaps open and shut"], ["hold", "Each jaw held open"]]);
            if tg != d.together { set_cfg(#{ discord: #{ together: tg } }); }
            ui.separator();
            ui.strong("Who's who");
            ui.small("Each avatar (a Theater Puppet or a Puppet Character): its source properties → 🎤 Voice → \"💬 Discord: the user number below\", and the person's Discord user number (in Discord: right-click them → Copy User ID).");
            if s.discord_people.len() > 0 {
                ui.small("In the call now:");
                for p in s.discord_people {
                    ui.small(`   ${p[1]}: ${p[0]}`);
                }
            }
        },
        "Network" => {
            input_on(ui, c, "network", "Input from another computer (its keyboard, mouse and controller)");
            ui.small(`Now: ${s.network_status}`);
            firewall_line(ui, s);
            ui.small("For OBS on one computer and your game on another: Theater Puppet Sender, on the game's computer, sends its keyboard, mouse and controller here. While it sends, they drive the avatar instead of this computer's.");
            if c.network.enabled {
                ui.separator();
                let here = if s.network_addresses.len() > 0 { s.network_addresses[0] } else { "(this computer's address)" };
                ui.strong(`This computer: ${here}    Pairing code: ${c.network.code}`);
                ui.row();
                ui.label("Port");
                let shown = if "network_port" in this.edits { this.edits.network_port } else { `${c.network.port}` };
                let typed = ui.text_box(shown, "47620");
                if ui.button("Apply") || ui.entered() {
                    let t = typed;
                    t.trim();
                    let p = 0;
                    try { p = parse_int(t); } catch { p = 0; }
                    if p > 0 && p < 65536 { set_cfg(#{ network: #{ port: p } }); }
                    this.edits.remove("network_port");
                } else if typed != `${c.network.port}` {
                    this.edits.network_port = typed;
                }
                ui.end();
                if ui.button("New pairing code") {
                    tracking(#{ action: "network_new_code" });
                }
                ui.separator();
                ui.strong("On the other computer");
                ui.small(`Run theater-puppet-sender, then give it ${here} and the code (or: theater-puppet-sender ${here} ${c.network.code}).`);
                ui.small("Linux: it reads the input devices: add yourself to the input group once (sudo usermod -aG input $USER, then log out and in).");
                ui.small("Here: turn on Keyboard & mouse and/or Controller (their tabs), and set Arms to one of them in General. Windows may ask to let OBS through its firewall: allow it on your private network.");
            }
        },
    }

    // The statuses change by themselves
    ui.repaint_after(0.5);
}

/// A phone's (or headset's) address: typed, saved with Enter or Apply
/// (called as this.phone_address: what's typed stays in the dock's edits)
/// iFacialMocap's log: what happened lately (connecting, what's wrong),
/// the newest at the bottom
fn ifacialmocap_log(ui, s) {
    ui.separator();
    ui.strong("Log");
    let lines = if "ifacialmocap_log" in s { s.ifacialmocap_log } else { [] };
    if lines.is_empty() {
        ui.small("(nothing yet: turn iFacialMocap on above)");
    } else {
        let shown = 14;
        let from = if lines.len() > shown { lines.len() - shown } else { 0 };
        if from > 0 { ui.small(`… ${from} earlier lines in the log file`); }
        for i in from..lines.len() {
            ui.small(lines[i]);
        }
    }
    ui.row();
    if ui.button("Clear") {
        tracking(#{ action: "ifacialmocap_clear_log" });
    }
    if ui.button("Open the full log file") {
        tracking(#{ action: "open_log" });
    }
    ui.end();
    ui.small("Someone can't connect? Ask them for these lines (or the file: OBS's logs folder, theater_puppet.log).");
    ui.repaint_after(1.0);
}

fn phone_address(ui, c, key) {
    ui.row();
    let shown = if key in this.edits { this.edits[key] } else { c[key].ip };
    let typed = ui.text_box(shown, "its address: the app shows it");
    let entered = ui.entered();
    if ui.button("Apply") || entered {
        let m = #{};
        m[key] = #{ ip: typed };
        set_cfg(m);
        this.edits.remove(key);
    } else if typed != c[key].ip {
        this.edits[key] = typed;
    }
    ui.end();
}

/// A GLB's path on one Puppet: typed, saved with Enter or Apply
fn model_path(ui, a, key, label) {
    ui.label(label);
    ui.row();
    let shown = if key in this.edits { this.edits[key] } else { a[key] };
    let typed = ui.text_box(shown, "C:\\path\\to\\model.glb");
    let entered = ui.entered();
    if ui.button("Apply") || entered {
        avatar_set(this.puppet, key, typed);
        this.edits.remove(key);
    } else if typed != a[key] {
        this.edits[key] = typed;
    }
    ui.end();
}
