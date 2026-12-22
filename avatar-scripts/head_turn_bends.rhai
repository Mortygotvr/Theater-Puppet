// Head turn bends: for avatars with head-angle shapes (flat 2D ones made of
// planes, or a 3D face with corrections). The drawing bends round the head as
// it turns, as a Live2D model's does: full at 30 degrees.
//
// Pick it in a Theater Puppet source's properties: "Avatar script", under the
// GLB. Save it and it reloads by itself. An avatar without these shapes is
// left as it is.
//
// What `a` tells and sets: see the top of Theater Puppet's src/avatar_script.rs.

// How far the head turns for the full bend (degrees)
const FULL = 30.0;

fn update(a) {
    if !a.has_shape("headTurnLeft") {
        return;
    }
    let yaw = a.head_yaw() / FULL;      // + her left
    let pitch = a.head_pitch() / FULL;  // + down
    a.shape("headTurnLeft", yaw);
    a.shape("headTurnRight", -yaw);
    a.shape("headTurnDown", pitch);
    a.shape("headTurnUp", -pitch);
}
