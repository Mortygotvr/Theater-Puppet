# Theater Puppet: handoff

State of the work on 2026-11-16, for whoever continues it. Theater Puppet is
an OBS source (Rust, `theater-puppet.dll`) that draws a Theater Rig avatar
(GLB) and moves it from tracking inputs.

## The owner's rules

- **The look comes from filters on the whole rendered picture** (Theater
  Scene's Rhai filter format), not from per-model 3D shaders. Several GLBs
  will be layered and must share one look cheaply, and filters will be
  switched on the fly. The 3D "styles" stay in the code but are secondary;
  do not build new looks as shaders.
- **Read the code path before proposing a fix** for a bug. No speculative
  fixes.
- **OBS may be restarted at will** to deploy, without checking its status
  or asking first.
- Each Theater part (Control Panel, Theater, Reader) has an old standalone
  repo and a new OBS-plugin repo. Work on the plugin versions.
- Merge or push only when asked. Nothing here has been pushed.

## Where things are

| What | Where |
|---|---|
| This plugin | `C:\Users\death\repo\Theater-Puppet`, branch `main` |
| Blender add-on that makes the GLB | `C:\Users\death\repo\theater-rig` |
| Theater Scene (redeems, physics) | `C:\Users\death\repo\theater scene(rust)` |
| Test avatar | `C:\Users\death\OneDrive\Documents\Armature.glb` (VRoid shape keys, no ARKit names) |
| Installed plugin | `C:\ProgramData\obs-studio\plugins\theater-puppet` |
| Settings, models, MediaPipe's Python | `%APPDATA%\obs-studio\plugin_config\theater-puppet` |
| Log | `%APPDATA%\obs-studio\logs\theater_puppet.log` |

## Build, test, deploy

```powershell
cargo build --release
$env:THEATER_PUPPET_GLB = "C:\Users\death\OneDrive\Documents\Armature.glb"
cargo test --release --lib -- --test-threads=1     # the avatar tests need the variable

# Deploy: OBS must be closed. Its "confirm on exit" blocks a polite close,
# and a forced stop brings a "Crash Detected" dialog unless the marker goes.
Stop-Process -Name obs64 -Force
Remove-Item "$env:APPDATA\obs-studio\.sentinel\run_*" -Force
.\deploy.ps1
Start-Process "C:\Program Files\obs-studio\bin\64bit\obs64.exe" `
  -ArgumentList "--disable-shutdown-check" `
  -WorkingDirectory "C:\Program Files\obs-studio\bin\64bit"
```

To see what the avatar looks like without the screen: create an empty file
`snapshot.request` in the settings folder; `snapshot.png` and `parts.png`
appear there a moment later.

## How a frame is made

1. Idle pose (`motion.rs`): arms down from the T-pose, breathing, sway, blink.
2. Tracking (`tracking/`): each input writes face, body and hands into shared
   state, already in the avatar's space (metres, Y up, facing +Z, its left at +X).
3. "What tracks what" (`tracking/mod.rs`, `config.rs`): per part, the input
   the user picked, or on Auto whichever sent last. Each part fades and is smoothed.
4. IK (`ik.rs`): body follows the head, feet planted, two-bone arms and legs, fingers.
5. Spring bones (`springs.rs`): chains named `spring_<kind>_<n>_<i>`, capsules
   fitted to the skin mesh at load.
6. CPU skinning with shape keys (`pose.rs`).
7. Draw into a picture plus a hidden one of normals and depth (`render.rs`).
8. Rhai filters on that picture (`filters.rs`, `filters/*.rhai`).
9. Body-part map for Theater Scene (`parts.rs`).

## Tracking inputs

| Input | How | Tested live |
|---|---|---|
| iFacialMocap | UDP 49983 | Yes |
| Leap Motion | `LeapC.dll` from the Leap software | Yes |
| SteamVR | `openvr_api.dll` from SteamVR, background then overlay app, `IVRSystem_023`; fingers from `IVRInput_010` skeletons | **No**: the owner's Steam Frame can't stream to this PC (SteamVR's vrlink refuses Intel Arc GPUs, vendor 0x8086) |
| VR telemetry | The headset's own telemetry server, as the owner's Unity app AvatarStreaming reads it: poses UDP 7500 (roles 1 head … 7 chest), finger skeletons 7501; T-pose calibration and a reach scale in the dock | Yes (headset, controllers, calibration, scale); fingers not yet confirmed |
| MediaPipe | Python helper `mediapipe/puppet_mediapipe.py`, started by `tracking/mediapipe.rs` | Yes |

Not verified by anyone: whether head turns, hand positions and finger curls
go the right way. They were built from the documented axes and unit tests,
not from watching a person.

MediaPipe notes:
- It installs its own Python the first time (uv, Python 3.12, mediapipe,
  opencv) into the settings folder, about 400 MB. A `python` entry in
  `tracking.json` overrides it; that field is deliberately not in the window.
- The helper opens the camera with OpenCV, by the camera's position in OBS's
  device list. A camera in use by an OBS source may not open.
- A venv's `python.exe` is only a launcher: stopping the helper kills the
  whole process tree, and the helper exits when OBS's process is gone. Do not
  go back to watching stdin for that; on Windows it blocked the imports.

## Place and animations

- Each Puppet has Turn and Position (X/Y/Z, metres) settings. On top of
  them, the **"🧍 Puppet Place" filter** (`src/place.rs`) adds its own Turn
  and Position. It's a filter on purpose: Theater Scene's Studio shows a
  source's filters' sliders in its filter part, and its poses save and ease
  them, so the avatar turns and moves with poses without Scene knowing about
  Puppet. It passes the picture through untouched.
- **Animations come only from Blender** (the owner's decision): clips baked
  on the avatar's own skeleton, exported in its GLB. Puppet plays them as
  they are (`src/animation.rs`): a looping one in place of the idle motion
  (the source's "Animation" setting) and one played once over it. Tracking
  goes over the looping one. **A clip played once outweighs the tracking**
  (the owner's decision) on what it moves (`animation::Moves`): the head, the
  body (hips, spine and legs together), each arm, each hand's fingers, the
  mouth, the eyes; the rest stays tracked. A bone Blender keyed but that never
  leaves its rest isn't moved. **Do not build Mixamo/FBX import or retargeting in
  Puppet**; if retargeting help is ever wanted, it belongs in Theater Rig.
  Shape key clips play too (matched by
  the key's name, for the looping one the stronger of clip and tracking wins); a face-only clip
  leaves the idle body motion on. With Blender's "NLA tracks" export, a
  clip is named after its NLA track, not its action.
- **Also draw 1, 2…** (source settings, as many as added with the "Add a
  GLB" button, up to 64; each has Remove): extra GLBs drawn in the same picture,
  so the filters cover them too. Each copies the avatar's pose by bone name
  and its shape keys by name (`Follower` in `motion.rs`), keeping its own
  bone lengths and running its own springs. Nothing more (the owner wants
  it simple: a full GLB that mimics the main model). On the GPU they are
  mesh layers 1, 2… (`Gpu::set_extras`). Test file: a skeleton with a box in
  the right hand, `THEATER_PUPPET_EXTRA_GLB`.
- **Show and groups**: each GLB slot (0 the avatar, 1, 2… Also draw) has a
  Show setting, each Also draw a Group name. Of a group, only one shows:
  showing one hides the others; with several set, the first wins
  (`remote::effective` / `remote::showing`). Saved in the source's settings,
  so they survive a restart. A Show change can fade (a command's `fade`):
  the GLB dissolves pixel by pixel (`glb_fade`, `faded_out` in
  `puppet.effect`; every pass, so depth, outlines and the parts map agree).
  Not alpha: a half-transparent opaque model shows its own insides. A layer's slot is kept apart (`layer_slot`): an
  Also draw whose file doesn't load has no layer.
- **Tile textures**: a texture holding a grid of tiles (eyes, mouths,
  faces), a material showing one of them. Theater Rig's Export copies the
  VRM expressions that move textures (VRM 0.x `_MainTex_ST` material values,
  VRM 1.0 texture transform binds) onto the armature as `theater_tiles`,
  in glTF's texture coordinates (v down; VRM 0.x's offset y becomes
  1 - scale y - offset y). Puppet reads them (`model::read_tiles`) and each
  material's own `KHR_texture_transform`, and shows a tile by rewriting the
  UVs of that material's meshes on the GPU (`Gpu::set_uvs`), so styles,
  filters and the parts map all see it. The `tile` command picks a named
  tile, or any cell of a grid of any size (the owner: the number of tiles
  is never fixed). One tile per material at a time. A tile change can
  crossfade: the shader samples the tile before too (`tile_map`,
  `tile_mix` in `puppet.effect`). Test avatar:
  `Documents\VRM\HavocFFT.vrm`.
- Colour slots: the source's "Colours" properties (Recolour slot N + its
  colour), on every GLB; a slot's shade is its colour as much darker as the
  material's own (`shade_ratio`).
- Animations: the loop is the source's "Animation (loops)" setting (the
  avatar's Default animation unless another is picked); clips played once
  come from redeems (Scene's 🎭 Puppet redeem, its 🎬 Puppet animation
  reaction). There's no animation dock any more. A test with a real clip runs
  when `THEATER_PUPPET_ANIMATED_GLB` points to an export with a "Wave" clip
  on RightArm.

## The controller it holds

- Input `Source::Controller` (`src/tracking/gamepad.rs`): XInput
  (xinput1_4.dll) or SDL3 (Puppet's own SDL3.dll in its data folder, else
  Steam's `Steam\SDL3.dll`), the user's choice in the Tracking window (Auto:
  XInput when it has a controller, else SDL). Reading doesn't take the
  controller from the game. Background events are on for SDL.
- When **Arms** are on it, the snapshot carries the controller's state; the
  rig (`src/controller.rs`) places the controller GLB in front of the belly
  (turned with the body), puts the wrists on its `hand_left`/`hand_right`
  markers, poses the fingers from the buttons, and moves its sticks,
  triggers, buttons. It's the last GPU layer, its fade the hold's weight, and
  left out of the parts map.
- The built-in model: `controller/gamepad.glb`, made by
  `controller/make_gamepad.py` (Blender), which documents the node names a
  user's own controller GLB needs (source setting "Controller it holds").

## The Configuration window

- `theater-scripts/puppet_configuration.rhai`, a Theater Scene Rhai script
  of KIND "window" (Scene's egui_docks: a window of its own, made hidden at
  startup, shown by its Theater menu entry, hidden by its ✕). A tab per
  tracking method plus General (what tracks what, how it feels).
- It asks `theater_puppet_tracking` (`get` with the whole config, statuses,
  parts; `set_config` merges values; `assign`; `lists: true` adds cameras
  and controllers) and `theater_puppet_command` (`avatar` / `avatar_set`:
  a source's AVATAR_SETTINGS in source.rs). Those per-avatar settings are no
  longer in the source's properties.
- Tracking profiles: `theater-scripts/puppet_profiles_dock.rhai` (KIND
  "dock") over `src/tracking/profiles.rs`, through the same procedure's
  `profiles` / `profile_…` actions. A profile is tracking.json without its
  SHARED settings (addresses, ports, pairing code, Python, height) plus each
  Puppet's AVATAR_SETTINGS by source name (not `animation_folder`); kept in
  plugin_config\theater-puppet\tracking_profiles.json, changed only when
  saved. A settings change restarts only the inputs it touches
  (`tracking::start_changed`).
- Puppet adds no menu item itself (the Tracking… window, OBS properties on
  a private source, is gone; `tracking/menu.rs` keeps only `function` and
  `cameras`). Theater Scene puts each script's entry in the part of the
  Theater menu of the plugin whose data folder it's in, with that plugin's
  `data\icon.png` (Puppet's: `assets/icon.png`, the installer's drawing).
  Puppet no longer ships Scene's Qt shim.

## At a desk (keyboard and mouse)

- Input `Source::Desk` (`src/tracking/desk.rs`): keys and mouse buttons
  polled with GetAsyncKeyState (as OBS reads hotkeys: nothing registered),
  mouse movement through a low-level mouse hook (WH_MOUSE_LL: each move's
  target minus the cursor now, so a game putting it back still counts).
  Not Raw Input: one target per process, and other plugins' egui/winit
  windows took it (the mouse never moved). The hook's thread waits with
  MsgWaitForMultipleObjects, answering each move at once (the system waits
  for it), and is per-monitor DPI-aware (the hook's pixels are physical).
  The first move is logged with both positions. Only the keys down now are
  kept, and a press count: never what was typed.
- Arms on it: the prop is the desk GLB instead of the controller (the
  source loads whichever the Arms setting asks for, each frame:
  `load_prop`). `Prop` holds a `desk::Layout` when its GLB has a `keyboard`
  node; `src/desk.rs` gives the wrists, fingers and the keys that sink.
  The desk is placed from the chest at rest (it doesn't lean with it).
- Source settings: hands (gaming / switching / typing), what the keys show
  (Area, the default: WASD, Space, Shift, Ctrl exactly, other keys only tap
  the hand on their side, a finger from the press count; Exact; Motion
  only), left-handed (keyboard and mouse mirrored), desk height and
  distance, its own GLB. Area doesn't map other keys to fingers or zones on
  purpose: any key-dependent motion could be decoded like T9.
- The built-in model: `controller/desk.glb`, made by
  `controller/make_desk.py`, which documents the node names.

## Reflection

- Source properties → Reflection: an OBS source (or scene) drawn each frame
  into `Gpu::env_rt` (`render_source`), sampled in `puppet.effect` after
  the style by the reflected view direction: 360 (equirectangular, a turn)
  or flat (a mirror ball facing the camera); some everywhere, more at
  grazing angles. A Puppet drawn while a reflection source is being drawn
  draws nothing (`IN_REFLECTION`), so a scene containing itself can't loop
  or deadlock. It's everywhere equally: materials' metallic / roughness
  aren't read yet (the next step if only some parts should shine).

## Microphone lipsync

- The "🎤 Puppet Lipsync" **audio filter** (`src/lipsync.rs`), put on the
  mic source: it reads the samples going through (`filter_audio`; the
  struct extends `SourceInfo` with `filter_video` / `filter_audio`, which
  follow `video_render` in libobs's `obs_source_info`), lets them through,
  and publishes a mouth: open (loudness over the noise gate, intensity),
  and vowel weights (A I U E O from the two formant peaks, Goertzel).
- The rig (`Rig::mic_mouth`) puts it on each vowel's shape key: the
  filter's own, else VRoid's `Fcl_MTH_<vowel>`, else ARKit mouth shapes.
  Modes with a tracked face: add (max), replace the mouth, only when untracked.

## Driven from outside: Control Panel and Scene

- **One procedure**, `theater_puppet_command(in string args, out string
  json)` (`src/remote.rs`): `list`, `animation`, `shape` (on / off /
  ping-pong, per GLB), `shape_anim` (range, up / down / ping-pong, duration,
  show the GLB at the start, hide it at the end), `glb` (show / hide /
  toggle; saved), `group` (show one GLB of a group, `next`, or `none`),
  `tile` (a named tile, or a cell of a grid: on / off / toggle; not saved),
  `color` (a slot on every GLB, saved in the source's settings).
  The module comment lists every field. Shape keys driven this way go over
  tracking and animations.
- **Timers**: every action but `shape_anim` takes `timer` (seconds). Before
  it acts, `ask` records how to undo it (`Undo::Args`, a command, or
  `Undo::Tiles`, the tiles that were there); `video_tick` calls `run_due`,
  which undoes what's due. A new command on the same thing (`Timer.target`)
  replaces the pending timer but keeps its undo, so it still goes back to how
  it was before the first. Glb / group undo restores the whole Show array
  (an internal `shown` action).
- **Tiles, one standard**: `theater_tiles` = {name: {set, order, binds}}
  (the old {name: binds} reads as set `expressions`). Theater Rig makes
  them (Make Tiles; Convert VRM Tiles, also done by Export). `tile` takes a
  name, or `next` / `random` in `set`; the grid form (material / columns /
  rows / cell) is kept only for old redeems.
- **Tile pictures**: `tile_previews` (`src/thumbs.rs`) cuts what each tile
  shows out of the texture (the material's mesh UV bounds, placed by the
  tile), every material side by side, as base64 PNGs. `GlbInfo.model` keeps
  the loaded model for it. Scene's form shows them as clickable pictures.
- **A tile's shape key**: `tile` takes `key` / `key_value`; the key is held
  while that tile shows and let go when it goes (`put_tiles`).
- **Theater Control Panel module**: `control-panel/puppet.tcp` ("TCP" is the
  Control Panel's module format, not the network protocol), deployed to
  `data\control-panel\`, loaded from the Panel's Modules tab. It calls the
  procedure through the Panel's `obs_call_proc` bridge.
- **Characters as targets**: the parts map's green channel says whose each
  pixel is (0 the avatar, k the k-th Character drawn, `Gpu::figure_ids`);
  `theater_puppet_figures` hands it to Scene, which shares a Puppet's scan
  out into one mask per Character (Scene's `puppet_parts::Figures`,
  `tracker::scan_rgba_split`). `theater_puppet_parts` / `part_at` and
  `theater_puppet_command` take a Character's name too ("" still means
  the Puppets only).
- **Theater Scene**: the "🎭 Puppet" redeem type (`Trust/src/puppet_redeem.rs`,
  branch `puppet-body-parts`), a form in the Studio's redeem editor; its text
  settings take the redeem's wildcards.

## OBS graphics lessons already paid for

- **Textures and dead code (D3D11).** OBS gives a shader's textures slots in
  the order they're declared (`textureID`, d3d11-shaderprocessor.cpp) and
  binds texture N to slot N; the compiler drops a texture whose value isn't
  used and numbers only the rest. A style that ignored roughness dropped the
  roughness map and shifted every texture after it: black materials, the
  normal map drawn as colour. Every texture the pixel shader declares must
  reach its output: `keep_maps` (a uniform never set, so 0) adds each map
  in. Snapshots (`snapshot.request`) and bisecting found it.

- Matrices must be transposed before `gs_effect_set_matrix4`.
- OBS clears effect parameters when a technique ends: set every parameter
  before every draw, and zero the numeric ones first, or the draw is skipped.
- Texture coordinate arrays must be width 2 or 4. `line` is reserved in HLSL.
- A whole-number attribute is interpolated across a triangle: the body-part
  map uses one-hot channels instead.

## Not merged

- Theater Scene, branch `puppet-body-parts`: aim redeems at Puppet's body
  parts, report the part hit; Rhai docks' `call_proc`, and other plugins'
  `data\theater-scripts` loaded. Puppet's "🎯 Puppet Tracking" dock
  (`theater-scripts/puppet_tracking_dock.rhai`, procedure
  `theater_puppet_tracking` in `src/tracking/dock.rs`) needs both.
- Theater Control Panel, branch `fix/reader-moderation-dedup`: the
  double-trigger fix. It is installed, but not merged.

## Discussed, not started

- **Project Babble** (the owner's next input, once the hardware arrives):
  mouth tracking from a camera on the face. Check its own docs then for
  what it sends and how (it's VRChat face-tracking oriented, OSC); it
  becomes one more `Source` for Expressions, the mouth's shapes most of
  all. The microphone lipsync stands in for it meanwhile.

- Switching filters on the fly: preload, crossfade, a `theater_puppet_set_look`
  proc, saved looks.
- Puppet reacting to hits (Scene already emits `theater_scene_impact`).
- "vrtounity": the owner's own tracking, wanted as another input for
  themselves. Never specified here: ask what it sends and how before
  building it. A new input is one file in `src/tracking/` that calls
  `set_face` / `set_body` / `set_hands`, plus an entry in `Source` and in
  each `Part::inputs()` it can drive.
- Moving MediaPipe's detection into Rust, which would also drop OpenCV and
  take frames from OBS's own camera source. Days of work.

## Known limits

- Only a spring chain's joints collide, not the stretch between them.
- MediaPipe's head position takes the face's first position as "at rest".
- SteamVR's forward and origin are set when it connects; toggling the input
  sets them again.
