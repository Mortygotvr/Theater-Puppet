// A 2D avatar's life: the standard script for avatars made by Theater Origami's
// Make 2D Avatar (and any other: each part works only when the avatar has
// what it needs, so a GLB without it simply doesn't do that part).
//
//  1. The drawing bends round the head as it turns: shape keys
//     headTurnLeft / headTurnRight / headTurnUp / headTurnDown, drawn for a
//     turn of FULL_TURN degrees.
//  2. The drawn mouth and eyes follow the face: tiles mouth_closed,
//     mouth_half, mouth_open, mouth_o, mouth_smile, mouth_frown;
//     eye_L_open / _half / _closed / _happy (and eye_R_…, or eyes_… for both
//     eyes drawn on one layer). Missing ones fall back to the nearest.
//  3. The irises (bones iris_L, iris_R) follow the gaze.
//  4. Talking makes it hop a little, squashing as it lands (its Hips bone).
//  5. Surprise (the eyes wide) stretches it and makes it jump.
//  6. A smile shows its blush: a material called BLUSH.
//  7. A cartoon mark for the mood, on a material called MARK: tiles
//     mark_angry and mark_angry2 (it pulses between them), mark_sweat,
//     mark_heart. Calm: no mark.
//  8. HOLD: the drawing changes only so many times a second (12 is "on
//     twos", 8 "on threes"); 0 changes every frame.
//
// Change the numbers below and save: it reloads while the avatar runs.

const FULL_TURN = 30.0;   // degrees the bend shapes are drawn for
const BOUNCE = 0.025;     // metres it hops while talking
const SQUASH = 0.06;      // how much it squashes and stretches (0 none)
const BREATH = 0.003;     // metres the shoulders rise breathing (0 none)
const GAZE = 0.09;        // how far the irises move, of the distance between them
const HOLD = 0;           // drawings a second: 12 on twos, 8 on threes, 0 smooth
const BLUSH = "blush";
const MARK = "mark";

fn init() {
    this.talk = 0.0;
    this.hop = 0.0;
    this.hop_speed = 0.0;
    this.surprise = 0.0;
    this.mood = "";
    this.mood_for = 0.0;
}

// The first of `names` the avatar has as a tile ("" none)
fn first_tile(a, names) {
    for n in names {
        if a.has_tile(n) { return n; }
    }
    ""
}

fn show_first(a, names) {
    let t = first_tile(a, names);
    if t != "" { a.tile(t); }
}

fn update(a) {
    let dt = a.dt();

    // 1. Bends with the head
    if a.has_shape("headTurnLeft") {
        let yaw = a.head_yaw() / FULL_TURN;
        let pitch = a.head_pitch() / FULL_TURN;
        a.shape("headTurnLeft", yaw);
        a.shape("headTurnRight", -yaw);
        a.shape("headTurnDown", pitch);
        a.shape("headTurnUp", -pitch);
    }

    // 2. The drawn mouth: the voice (the Lipsync filter) or the tracked jaw
    let voice = max(a.mic(), a.tracked("jawOpen"));
    let smile = (a.tracked("mouthSmileLeft") + a.tracked("mouthSmileRight")) / 2.0;
    let frown = (a.tracked("mouthFrownLeft") + a.tracked("mouthFrownRight")) / 2.0;
    let round = max(a.tracked("mouthFunnel"), a.tracked("mouthPucker"));
    if a.has_tile("mouth_closed") || a.has_tile("mouth_open") {
        let want = if voice > 0.45 {
            if round > 0.5 { ["mouth_o", "mouth_open", "mouth_half"] } else { ["mouth_open", "mouth_half", "mouth_o"] }
        } else if voice > 0.15 {
            if round > 0.5 { ["mouth_o", "mouth_half", "mouth_open"] } else { ["mouth_half", "mouth_open", "mouth_o"] }
        } else if round > 0.5 {
            ["mouth_o", "mouth_closed"]
        } else if smile > 0.45 {
            ["mouth_smile", "mouth_closed"]
        } else if frown > 0.45 {
            ["mouth_frown", "mouth_closed"]
        } else {
            ["mouth_closed", "mouth_smile"]
        };
        show_first(a, want);
    }

    // The drawn eyes, each its own (a wink) or both on one layer
    let squint = (a.tracked("eyeSquintLeft") + a.tracked("eyeSquintRight")) / 2.0;
    for side in ["L", "R"] {
        let blink = if side == "L" { a.tracked("eyeBlinkLeft") } else { a.tracked("eyeBlinkRight") };
        let prefix = `eye_${side}_`;
        if !a.has_tile(prefix + "open") && !a.has_tile(prefix + "closed") { continue; }
        let want = if blink > 0.7 {
            if smile > 0.5 { [prefix + "happy", prefix + "closed"] } else { [prefix + "closed", prefix + "half"] }
        } else if blink > 0.35 || squint > 0.6 {
            [prefix + "half", prefix + "closed", prefix + "open"]
        } else {
            [prefix + "open"]
        };
        show_first(a, want);
    }
    if a.has_tile("eyes_open") || a.has_tile("eyes_closed") {
        let blink = (a.tracked("eyeBlinkLeft") + a.tracked("eyeBlinkRight")) / 2.0;
        let want = if blink > 0.7 { if smile > 0.5 { ["eyes_happy", "eyes_closed"] } else { ["eyes_closed", "eyes_half"] } }
                   else if blink > 0.35 { ["eyes_half", "eyes_closed", "eyes_open"] } else { ["eyes_open"] };
        show_first(a, want);
    }

    // 3. The irises follow the gaze (her left is +x, up is +y)
    if a.has_bone("iris_L") && a.has_bone("iris_R") {
        let reach = (a.bone_rest("iris_L") - a.bone_rest("iris_R")).length() * GAZE;
        let up = (a.tracked("eyeLookUpLeft") + a.tracked("eyeLookUpRight") - a.tracked("eyeLookDownLeft") - a.tracked("eyeLookDownRight")) / 2.0;
        let left_eye = a.tracked("eyeLookOutLeft") - a.tracked("eyeLookInLeft");
        let right_eye = a.tracked("eyeLookInRight") - a.tracked("eyeLookOutRight");
        a.move("iris_L", left_eye * reach, up * reach * 0.6, 0.0);
        a.move("iris_R", right_eye * reach, up * reach * 0.6, 0.0);
    }

    // 4. Talking: a hop is a spring pulled up by the voice: it overshoots and
    // settles like a drawn one
    this.talk = ease(this.talk, ramp(voice, 0.08, 0.5), 18.0, dt);
    let pull = (this.talk * BOUNCE - this.hop) * 300.0 - this.hop_speed * 16.0;
    this.hop_speed += pull * dt;
    this.hop += this.hop_speed * dt;

    // 5. Surprise
    let wide = (a.tracked("eyeWideLeft") + a.tracked("eyeWideRight")) / 2.0;
    this.surprise = ease(this.surprise, ramp(wide, 0.3, 0.8), 10.0, dt);

    if a.has_bone("Hips") {
        // Stretched going up and surprised, squashed coming down
        let stretch = clamp(this.hop_speed * 2.0, -1.0, 1.0) * SQUASH + this.surprise * SQUASH;
        let tall = 1.0 + stretch;
        // Sized from the hips: the feet stay on the ground
        let legs = 0.0;
        if a.has_bone("LeftFoot") { legs = a.bone_rest("Hips").y - a.bone_rest("LeftFoot").y; }
        let lift = this.hop + this.surprise * BOUNCE * 1.5 + legs * (tall - 1.0);
        a.move("Hips", 0.0, lift, 0.0);
        a.scale("Hips", 1.0 - stretch * 0.5, tall, 1.0);
    }
    if BREATH > 0.0 && a.has_bone("Spine2") {
        a.move("Spine2", 0.0, BREATH * (a.time() * 1.6).sin(), 0.0);
    }

    // 6. Blush
    if a.has_part(BLUSH) {
        a.show(BLUSH, ramp(smile, 0.35, 0.85));
    }

    // 7. The mood's mark, once the mood has lasted a moment (no flicker)
    if a.has_part(MARK) {
        let angry = (a.tracked("browDownLeft") + a.tracked("browDownRight")) / 2.0;
        let sad = min(frown, a.tracked("browInnerUp"));
        let wink = (a.tracked("eyeBlinkLeft") - a.tracked("eyeBlinkRight")).abs();
        let joy = min(smile, max(squint, wink));
        let mood = if angry > 0.6 { "angry" } else if sad > 0.6 { "sad" } else if joy > 0.6 { "joy" } else { "" };
        if mood == this.mood { this.mood_for += dt; } else { this.mood = mood; this.mood_for = 0.0; }
        let shown = if this.mood_for > 0.2 { this.mood } else { "" };
        let pulse = (a.time() * 4.0).floor().to_int() % 2 == 1;
        let want = switch shown {
            "angry" => if pulse { ["mark_angry2", "mark_angry"] } else { ["mark_angry"] },
            "sad" => ["mark_sweat"],
            "joy" => ["mark_heart"],
            _ => [],
        };
        let tile = first_tile(a, want);
        if tile == "" { a.show(MARK, false); } else { a.tile(tile); }
    }

    // 8. Held drawing
    if HOLD > 0 {
        a.hold(HOLD);
    }
}
