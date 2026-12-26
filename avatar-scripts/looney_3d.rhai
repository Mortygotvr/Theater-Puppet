// Cartoon (Looney) movement for a 3D head: rubbery, snappy, never still.
// Works on any avatar with a Head bone; a head made as its own GLB follows
// it when that GLB has the avatar's skeleton (Puppet copies the bones by name).
//
//  1. Squash and stretch: the head stretches tall as the mouth opens (the
//     face tracking or the voice) and pops when it opens fast; it keeps its
//     volume (thinner as it gets taller).
//  2. Overshoot: the head turns a little past where you turn it and wobbles
//     back, with a lean (roll) that follows the swing.
//  3. The take: eyes going wide make the head jump up, stretch, and land
//     with a squash.
//  4. Talking bounces it.
//
// Change the numbers below and save: it reloads while the avatar runs.

const SQUASH = 0.16;      // how much it stretches (0 none, 0.3 very rubbery)
const POP = 5.0;          // the kick when the mouth opens fast
const OVERSHOOT = 0.7;    // how far past it swings (0 none, 1 a lot)
const WOBBLE = 70.0;      // the swing's stiffness (higher: quicker wobble)
const LEAN = 0.04;        // the lean with the swing (degrees per degree a second)
const TAKE = 0.06;        // metres the head jumps on a surprise
const BOUNCE = 0.012;     // metres it bounces while talking

fn init() {
    this.sy = 1.0;  this.vy = 0.0;     // stretch (1 = rest) and its speed
    this.yaw = 0.0; this.vyaw = 0.0;
    this.pitch = 0.0; this.vpitch = 0.0;
    this.roll = 0.0; this.vroll = 0.0;
    this.lift = 0.0; this.vlift = 0.0;
    this.open = 0.0; this.wide = 0.0;
    this.started = false;
}

// One step of a spring: [where, speed] pulled to `target`
fn spring(x, v, target, k, damp, dt) {
    let acc = (target - x) * k - v * damp;
    let v2 = v + acc * dt;
    [x + v2 * dt, v2]
}

fn update(a) {
    let dt = min(a.dt(), 0.05);
    if dt <= 0.0 { return; }
    let yaw = a.head_yaw();
    let pitch = a.head_pitch();
    let roll = a.head_roll();
    if !this.started {
        this.yaw = yaw; this.pitch = pitch; this.roll = roll;
        this.started = true;
    }

    let open = max(a.tracked("jawOpen"), a.mic());
    let wide = max(a.tracked("eyeWideLeft"), a.tracked("eyeWideRight"));

    // 3. The take: wide eyes, suddenly
    if wide - this.wide > 0.25 && this.lift < TAKE * 0.3 {
        this.vlift += TAKE * 14.0;
    }
    let l = spring(this.lift, this.vlift, 0.0, 55.0, 7.0, dt);
    this.lift = max(l[0], -TAKE * 0.3);
    this.vlift = l[1];

    // 1. Squash and stretch
    if open - this.open > 0.12 {
        this.vy += POP * SQUASH * (open - this.open) * 8.0;
    }
    let target = 1.0 + SQUASH * (open * 0.9 + wide * 0.5) + this.vlift * 0.6;
    let s = spring(this.sy, this.vy, target, 160.0, 9.0, dt);
    this.sy = clamp(s[0], 1.0 - SQUASH * 1.5, 1.0 + SQUASH * 2.5);
    this.vy = s[1];
    let side = 1.0 / this.sy.sqrt();
    a.scale("Head", side, this.sy, side);

    // 2. Overshoot: a springy copy of the head's turn, its difference added
    let y = spring(this.yaw, this.vyaw, yaw, WOBBLE, 6.0, dt);
    this.yaw = y[0]; this.vyaw = y[1];
    let p = spring(this.pitch, this.vpitch, pitch, WOBBLE, 6.0, dt);
    this.pitch = p[0]; this.vpitch = p[1];
    let r = spring(this.roll, this.vroll, roll - this.vyaw * LEAN, WOBBLE * 0.8, 5.0, dt);
    this.roll = r[0]; this.vroll = r[1];
    a.turn("Head", (this.yaw - yaw) * OVERSHOOT * 2.0, (this.pitch - pitch) * OVERSHOOT * 2.0, (this.roll - roll) * OVERSHOOT * 2.0);

    // 4. Bounce while talking, and the take's jump
    let bounce = if open > 0.15 { (a.time() * 9.0).sin().abs() * BOUNCE * open } else { 0.0 };
    a.move("Head", 0.0, this.lift + bounce, 0.0);

    this.open = open;
    this.wide = wide;
}
