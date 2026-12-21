// Theater Puppet's Tracking Profiles dock: a button per profile, one click
// to change the whole tracking setup (which inputs are on, what drives what,
// how it feels, each Puppet's own picks). Asks theater_puppet_tracking's
// profile_… actions (src/tracking/profiles.rs).
const ID = "theater_puppet_profiles";
const NAME = "🎭 Tracking Profiles";
const KIND = "dock";

fn init() {
    // What went wrong last ("": nothing)
    this.error = "";
    this.new_name = "";
    // Clicked while the active one has unsaved changes: waiting for an answer
    this.asked = "";
    // The active profile's name as edited, and whose it is
    this.rename = "";
    this.rename_of = "";
    this.deleting = false;
}

/// A profile_… action; true when done (else why not is kept, to show)
fn act(action, name, to) {
    let r = call_proc("theater_puppet_tracking", #{ action: action, name: name, to: to });
    this.asked = "";
    this.deleting = false;
    this.error = if type_of(r) != "map" { "Theater Puppet isn't loaded." } else { r.error };
    this.error == ""
}

fn ui(ui) {
    ui.repaint_after(1.0);
    let s = call_proc("theater_puppet_tracking", #{ action: "profiles" });
    if type_of(s) != "map" || !("profiles" in s) {
        ui.label("Theater Puppet isn't loaded.");
        return;
    }
    let p = s.profiles;

    if p.names.is_empty() {
        ui.small("No profile yet. Set your tracking up in ⚙ Puppet Configuration, then save it here under a name.");
    }
    for name in p.names {
        let label = if name != p.active { name } else if p.changed { `✔ ${name} (changed)` } else { `✔ ${name}` };
        if ui.wide_button(label) {
            if name == p.active {
                // Already on: nothing to do (Undo is its own button)
                this.asked = "";
            } else if p.changed {
                this.asked = name;
            } else {
                this.act("profile_use", name, "");
            }
        }
    }

    if this.asked != "" && p.names.contains(this.asked) && p.changed {
        ui.separator();
        ui.label(`"${p.active}" has unsaved changes.`);
        let to = this.asked;
        if ui.wide_button(`Save them, then ${to}`) {
            if this.act("profile_save", p.active, "") { this.act("profile_use", to, ""); }
        }
        if ui.wide_button(`Drop them, then ${to}`) {
            this.act("profile_use", to, "");
        }
        if ui.wide_button("Cancel") { this.asked = ""; }
    } else if p.changed {
        ui.row();
        if ui.button("💾 Save changes") { this.act("profile_save", p.active, ""); }
        if ui.button("↩ Undo changes") { this.act("profile_use", p.active, ""); }
        ui.end();
    } else if !p.unsaved_puppets.is_empty() {
        for name in p.unsaved_puppets {
            ui.small(`${name} isn't in "${p.active}" yet.`);
        }
        if ui.button("💾 Add to the profile") { this.act("profile_save", p.active, ""); }
    }

    if this.error != "" { ui.colored(this.error, 0xFFEF4444); }

    ui.separator();
    ui.small("Save the tracking as it is now:");
    ui.row();
    let add = ui.button("➕ Save as new");
    this.new_name = ui.text_box(this.new_name, "VR, Desk, Just chatting…");
    if ui.entered() { add = true; }
    ui.end();
    if add && this.act("profile_new", this.new_name, "") { this.new_name = ""; }

    if p.active != "" {
        if this.rename_of != p.active {
            this.rename_of = p.active;
            this.rename = p.active;
            this.deleting = false;
        }
        if ui.section("Rename or delete") {
            ui.row();
            let apply = ui.button("Rename");
            this.rename = ui.text_box(this.rename);
            if ui.entered() { apply = true; }
            ui.end();
            if apply { this.act("profile_rename", p.active, this.rename); }
            if !this.deleting {
                if ui.button(`🗑 Delete ${p.active}`) { this.deleting = true; }
            } else {
                ui.label(`Delete "${p.active}"? The tracking stays as it is now.`);
                ui.row();
                if ui.button("Delete") { this.act("profile_delete", p.active, ""); }
                if ui.button("Keep") { this.deleting = false; }
                ui.end();
            }
        }
        ui.end();
    }
}
