# To test

What's built but not yet tried live, newest first. Tick it (or tell Claude
what went wrong) and it comes off the list.

## 🎯 Each Character its own target in Theater Scene (with Scene's build of the same day)
- [ ] A Puppet with a Character drawn in it: a redeem's Target list shows
      the Character under its Puppet (↳ name) while it's drawn.
- [ ] A throw aimed at the Character lands on it, and the hit names the
      Character (not the Puppet). Its Part list works (head, hands…).
- [ ] A throw aimed at the Puppet lands on the Puppet's own avatar only;
      the Character's pixels aren't part of the Puppet's mask any more.
- [ ] An impact reaction's Puppet animation on a Character plays on that
      Character, not on every Puppet.
- [ ] A 🎭 Puppet redeem with the Character's name as Puppet source drives
      that Character (animation, shape key, GLB…).
- [ ] The Character going offline: its target goes from the list and
      nothing is left hitting where it stood.

## ⚡ Lighter Puppet (the GPU skins the avatars, each pixel worked out once)
- [ ] Nothing looks different, close up too: hair over the face, layered
      clothes, lashes and other cut-out parts, the glass dome, where two
      parts touch. (Each pixel's nearest surface is found first now, then
      only that one is coloured.)
- [ ] Every "Use the picture as" look (mirror, light, cel, flat, cartoon,
      rim, streaks) looks as before.
- [ ] Pencil's Relief (normal maps drawn in ink), 8-Bit's big pixels and
      Toon's outline look as before.
- [ ] A Character or an Also draw GLB fading out and in: it dissolves as before.
- [ ] The desk, the gamepad and the jar's parts sit where they belong and
      move with the hands. (A model's bones go to the GPU once for all its
      parts now.)
- [ ] TAA, and a Theater Scene filter on the Puppet, still work.
- [ ] theater_puppet.log has a "GPU of which" line: each pass's time. With
      the three Characters at supersampling 4: GPU about 4.5 ms a frame (it
      was about 10.5), render about 1.2 ms.
- [ ] The avatar, its Also draw GLBs and its Characters look and move as
      before: arms, fingers, hair swinging, the face's shape keys (blinks,
      mouth, ARKit), the outline, a liquid in a jar.
- [ ] Supersampling 4 with the Pencil style (or any style with ink lines):
      the lines are where they were and look as clean. Same with FXAA on.
- [ ] An Also draw GLB hidden then shown again: it's there and moving, its
      hair settling from rest.
- [ ] A Character hidden then shown again, or coming back online: its face
      keys are right at once.
- [ ] theater_puppet.log's ⏱ lines: tick well under 1 ms, render a couple
      of ms at most, for the same scene that took 8 + 9 ms before.

## 🌍 Long distance: a friend's tracking moves a Puppet Character
Set up once: put `meeting-point/Code.gs` on Google Drive as described in
`meeting-point/README.md`, and copy its `/exec` link.
- [ ] Character → 🌍 Moved by a friend: paste the link. Reopen the
      properties and the notice names the meeting point's owner (its `OWNER`).
- [ ] "🌍 Make a join code" with the box unticked: it asks you to tick it.
      Ticked: a code like ABCD-1234 appears in "Now:" without reopening the
      window. No IP address is shown anywhere, in the properties or the Log.
- [ ] Change the link: the box unticks itself.
- [ ] The friend's PC, a Theater Puppet → 🌍 Send my tracking to a friend:
      same link, tick the box, type the code, Connect. Both sides say
      "✅ connected" within a few seconds.
- [ ] The Character follows the friend's face, head and hands. With Voice
      on "🌍 Their own microphone", its mouth follows their mic.
- [ ] "Only while its person is online": the Character is hidden while it
      waits for the code and shows once connected. The friend stops, and it
      hides again.
- [ ] The friend closes OBS: within 15 seconds the Character goes back to
      its animation and says it lost them.
- [ ] Directly (Tailscale or a forwarded port): set a port on the
      Character, make a code, and the friend types `<address>:<port> <code>`.
- [ ] Both PCs behind the same router also connect.
- [ ] Several streamers: two streamers each make a code on a Character; the
      friend connects with the first code, then types the second and
      connects again. Both Characters move. "Now" has a line per code (no
      address). "⏹ Stop sending (to all)" stops both.
- [ ] By Discord and a password (the meeting point redeployed with the new
      Code.gs first): both sides have 💬 Discord voice on with the call's
      channel id. On the Character: the friend's Discord user ID and a
      password. On the friend's Theater Puppet: only the same password (no
      streamer IDs). "Now" says it waits for them to join the call; once
      both are in, it connects by itself.
- [ ] Two streamers, each with a Character naming the same friend and the
      same password: the friend's one Puppet sends to both, nothing more to
      type. Its "Now" names each streamer.
- [ ] The friend leaves the call: it stops; they come back: it connects
      again, no code. The friend's OBS restarts: it connects again.
- [ ] A wrong password on one side: it never connects, and says "the same
      password on both sides?". ⏹ Stop, then "▶ Connect by itself again".
- [ ] The friend's pose (both sides on the new build): the Character's "Now"
      says "receiving: pose (their animations too), …". A redeem animation
      or emote played on the friend's avatar plays on the Character too, and
      it stands, leans and holds its hands as theirs does. Its hair and
      clothes still swing.
- [ ] The friend's Arms on the controller: the Character holds a controller,
      with the friend's own hand and controller settings (not the
      Character's), fingers on its buttons.

## 📏 Size
- [ ] Theater Puppet → 📏 Size at 50% and 200%: the avatar shrinks and grows
      in the picture with its feet staying on the same spot; its props and
      colliders go with it, its hands still land on its body.
- [ ] A Character in it doesn't change size when the Puppet's Size changes;
      its own 📏 Size grows or shrinks it from its feet, and its place stays.

## 🎭 Puppet Character
- [ ] Add a 🎭 Puppet Character and pick a GLB and the Theater Puppet it's
      drawn in: it shows up in that Puppet's picture, under its styles and
      filters, and moves with its own animation and idle.
- [ ] Where (left/right, up/down, back/forward) and Turn move it.
- [ ] A colour redeem naming the Character recolours only it. An animation
      redeem plays on it alone.
- [ ] Two Characters in one Puppet, then one deleted: no crash, and the
      other stays.
- [ ] 🙂 Shape keys: after the GLB loads, the open properties fill with a
      slider per shape key. A slider moves that key live and it stays after
      OBS restarts. A held mouth key still opens further when its voice talks.

## 💬 Discord voice
- [ ] Configuration → 💬 Discord tab: tick On and paste the voice channel's
      id. "Now:" says it's listening, and the people in the call are listed
      with their user numbers.
- [ ] An avatar's 🎤 Voice: "💬 Discord: the user number below" and a
      friend's number (Copy User ID). The box under it says they're in the
      call. Their mouth moves only while they talk. With an Application Audio
      Capture of Discord as its "Audio source", it follows their voice with
      vowels.
- [ ] 🎤 Voice → "Lip sync type": VRM vowels on a VRoid model, ARKit
      vowels on an ARKit model (its mouth makes the vowels), "Open jaw
      only" just opens and shuts. "As the 🎤 Microphone tab" follows that
      tab's Vowel shapes.
- [ ] Two talk at once: both jaws flap (or stay open, as set). Nobody
      else's moves.
- [ ] The first word isn't missed: how quickly Discord says who started.
- [ ] A Character with a Discord voice and "only while online" hides when
      that friend leaves the call and comes back when they rejoin.

## Tracking Profiles dock
- [ ] Theater menu → Puppet's part → 🎭 Tracking Profiles: the dock opens,
      and keeps its place after OBS restarts.
- [ ] Save the tracking as "Desk", change inputs and "What tracks what" in
      ⚙ Puppet Configuration, save as "VR": one click goes from one to the
      other, the ✔ follows, the avatar too.
- [ ] A setting changed: "(changed)"; Save changes keeps it, Undo changes
      puts it back. Another profile clicked then: it asks first.
- [ ] iFacialMocap on in both profiles: the face doesn't drop out when
      changing.
- [ ] The phone's address changed: the same in every profile.
- [ ] Rename, delete (asks first), a name already taken (says so).

## iFacialMocap: the port alone
- [ ] VMagicMirror open, then OBS: iFacialMocap's tab says port 49983 is in
      use by another program (not "listening" and nothing). Close
      VMagicMirror fully: within a second it listens, the face moves.
- [ ] OBS first, then VMagicMirror: Puppet keeps the face.
- [ ] Changing the phone's address: no "another program has it" in the Log.

## iFacialMocap: what's wrong, and its log
- [ ] iFacialMocap tab, nothing typed as the address: "Now:" asks for the
      phone's address. Type it as `192.168.1.20:49983`: still connects.
- [ ] The app closed on the phone: "Now:" (and the Log) says the phone's
      address answered that iFacialMocap isn't listening. Open it: the Log
      says "✅ receiving the face from …".
- [ ] The PC's own address typed: says so. Phone covered: "doesn't see a face".
- [ ] Log: newest at the bottom, a line per change (not one per second);
      Clear empties it; "Open the full log file" opens theater_puppet.log.

## Spring bones per GLB
- [ ] 🪢 Spring bones (the avatar's box) lists only the kinds the avatar has
      (no avatar springs: says so).
- [ ] An Also draw GLB with springs: its box has "🪢 Its spring bones" with
      its own kinds' sliders; they change that GLB's springs only.

## Inputs sidelined by General; MeowFace removed
- [ ] With General → Expressions on MediaPipe only, iFacialMocap's tab says
      "receiving, but General gives Expressions… to MediaPipe".
- [ ] MeowFace is gone: no tab, not in General's lists; tracking settings
      that gave a part to it load with that part on Auto (the rest kept).

## GLBs with all-zero shape key data
- [ ] Desktop\Armature.glb (Theater Rig export) draws (it showed nothing:
      Puppet refused it). Set that Puppet's Zoom back to about 1.

## GLB prefab redeem (Scene → Puppet → Scene)
- [ ] Everywhere it says Impact now (no "Contact" left): Impact Audio,
      On Impact, impact frames; in Blender, markers named "impact".
- [ ] In Blender: an animated GLB, timeline markers named "impact" on the
      hit frames (old ones named "contact" still work), exported with Theater Rig enabled.
- [ ] Scene Studio: a 🎭 Puppet redeem → Action "📦 Spawn a GLB (prefab)":
      pick the GLB (📂); the Animation list shows its animations; the line
      under it says its length and how many impact frames it has.
- [ ] Place it (right/left, up, forward, size, turn); Test: it appears in
      the Puppet, plays once, fades out (0.3 s), is gone.
- [ ] Impact: Impact Audio (Audio & Screen Shake) plays at each
      impact frame; Screen Shake and Impact Reaction set "On Impact" fire
      at each one; "On Start" fires as it spawns.
- [ ] Save the redeem, reopen it: the Impact Audio is still there.
- [ ] Several at once (fire it quickly): each plays on its own.

## Also draw GLBs: their own animation
- [ ] A GLB with a shape key animation (Shape Key Flipbook, or any made in
      Blender) as an Also draw GLB: its box has "Animation (loops; this
      GLB's own)", listing its clips. Pick one: it loops on that GLB.
- [ ] A flipbook: one shape per frame, no blending, the loop seamless.
- [ ] The avatar's own animations start at once (they used to hold their
      first frame a moment when exported from frame 1).

## Input from another computer (🌐 Network)
- [ ] Configuration → 🌐 Network: turn it on; it shows this computer's
      address and a pairing code. Allow OBS through the firewall if asked.
- [ ] On the Linux computer: `sudo usermod -aG input $USER` (log out and
      in), then run `theater-puppet-sender` (from
      sender/target/x86_64-unknown-linux-musl/release/) with the address
      and code. It lists the keyboard, mouse and controller it found.
- [ ] Keyboard & mouse / Controller on in Puppet, Arms set to one of them:
      the avatar types, mouses and holds the controller as you do on the
      Linux computer. Unplug/replug the controller: found again.
- [ ] Which face button is which on your controller (X/Y can be swapped by
      some Linux drivers): tell Claude if the wrong finger moves.

## Configuration window
- [ ] Keyboard & mouse (and Controller, General) tabs: the Puppet list starts on
      the Puppet on screen (marked "on screen"), so sliders move the avatar
      you see, live. Picking another one in the list sticks.

## Sky
- [ ] Puppet properties → Sky (was Reflection) → "Shows as": Light (the
      default now) lights the avatar with the picture's colours, with no
      gloss or mirror look. Mirror is the old reflection. Strength now goes
      up to 3 (Light is softer than Mirror).
- [ ] "Shows as" has five cartoon looks: Cartoon light, Flat colour,
      Cartoon mirror, Cartoon edges, Cartoon shine; each shows its own
      sliders only, and they show on matte materials too.

## Camera
- [ ] Zoom goes up to 50 and keeps zooming in close (it used to stop
      getting bigger past about 6–8 on wide avatars).
- [ ] Puppet properties → Turn: the camera goes around the avatar (0 front,
      180 behind). The avatar doesn't spin and its hair doesn't swing. The
      light goes around with the camera. Puppet Place filters still turn
      the body.
- [ ] Puppet properties → Camera: Perspective / Orthographic (no
      perspective). Switching keeps the avatar the same size.

## Materials as Blender has them, light, framing
- [ ] The big carved block: its carving (flowers, gears) shows now. Its normal
      map is a 16-bit PNG, which used to load flat.
- [ ] Varnish: smooth materials (roughness near 0, your pillar and block)
      show sharp reflections of a light box and a ceiling strip, even on flat
      faces, in Toon and Standard. More or less with Toon's "Gloss".
- [ ] Blender's Coat (Principled BSDF → Coat Weight / Roughness): set it
      above 0 on a material, export, and a clear varnish layer shows over it.
      Your pillar and block have Coat 0; their shine is their roughness.
- [ ] Your MortyAvatar: the head shows its face (emission), the pillar its
      wood grain and carving (normal maps), the plaque its text. (Checked by
      snapshot; look at it in your scene.)
- [ ] Style "Standard (as Blender)" (Puppet properties → Style): gloss from
      roughness / metalness like EEVEE; Sun strength, World light, Specular.
- [ ] Toon has gloss now too: Toon settings → "Gloss" (the materials' own
      shine; 0 none) and "Gloss edge" (soft as Blender .. hard as anime).
      Your plaque and varnished wood shine; VRoid avatars don't (rough).
- [ ] Grease Pencil has the same "Gloss" and "Gloss edge" (hard at first),
      under its paper grain.
- [ ] Grease Pencil draws normal maps: the jar's MORTY plate, grapes and
      gears in ink ("Relief", 0 none). After restarting OBS, carved things
      look carved in every style, not raised.
- [ ] Puppet Configuration → General: "Head up and down" damps the
      nod (0 stays level); turning and tilting are unchanged.
- [ ] Puppet properties → Light: "Its own light", around / height, colour,
      strength (Standard and Toon follow its colour).
- [ ] Zoom goes down to 0.05; a big prop beside a small avatar fits in view.
- [ ] A Puppet with no Avatar file, only Also draw GLBs: they draw.

## VR: how much of your movement the avatar copies
- [ ] ⚙ Puppet Configuration → VR telemetry (and SteamVR): "How much of your
      movement the avatar copies": Head turn, Head position, Hands, Hips,
      Feet (1 all, 0 none: the idle pose), and Smoothing on top.
- [ ] Hips at 0.3: leaning and stepping barely move the avatar's hips.
- [ ] Smoothing up: calmer, a little late; only the parts VR drives.
- [ ] They change live (no input restart, no hiccup).

## Also draw: what each GLB copies
- [ ] Puppet properties → each Also draw box: Copy movement / Copy rotation
      (from the armature or a bone), Copy shape keys. All on: as before.
- [ ] A part that mustn't move: all three off → it stays still.
- [ ] Copy rotation from a bone (e.g. Head), movement off: the GLB turns
      with that bone; from the armature: bone by bone as before.
- [ ] A GLB with expression keys the main avatar doesn't have (ARKit names
      or Fcl_…): they follow iFacialMocap / blinks / the microphone.
- [ ] Remove a middle GLB: the ones after it keep their copy settings.

## Theater Rig: Make Cloth Bones
- [ ] Reinstall the Rig zip. On an avatar with a skirt (not pants: a ring
      around both legs tears): Edit Mode, select the skirt's faces (or pick
      its material), Chains 8, Bones each 4, Kind Skirt → Make Cloth Bones.
      A ring of chains from the hips; Spring Preview swings it.
- [ ] A cape: a row of chains from the chest.
- [ ] Weight paint after: the waist stays on the hips, no seam between chains.
- [ ] Chains / Bones each changed, Make again (same name): replaced, nothing
      else touched. The ✕ removes it.

## Theater Rig: Spring preview
- [ ] Reinstall the Rig zip. After Rename Springs: Spring preview → Start.
      Move the armature (G), rotate it, pose the head, or play an animation:
      the hair / skirt swings, and the orange capsules (colliders) push it out.
- [ ] "Sway the body": the hips turn back and forth by themselves.
- [ ] Change a chain's Stiffness / Gravity / Drag / Radius while it runs: it
      changes at once; Export, load in Puppet: it swings the same way there.
- [ ] Stop: every bone back as it was. Ctrl+Z or opening a file while it
      runs doesn't break anything.
- [ ] Springs panel → "Delete Unused Spring Chains": on Rosia it says none
      (every chain bends the hair; end bones kept). On a model with a chain
      weighted on nothing, it asks first, lists it, deletes it; Ctrl+Z
      brings it back.

## Scene: 🎬 Puppet animation with an impact reaction
- [ ] A throwable redeem aimed at the Puppet → 💥 IMPACT REACTIONS → tick
      "🎬 Puppet animation", pick "Knocked Out" (▾ lists the Puppets' clips),
      On Impact. Test: the pie hits, the avatar bounces AND plays it once.
- [ ] Same with On Start: it plays as the redeem fires.
- [ ] Aimed at something that isn't a Puppet (a webcam): it plays on every Puppet.
- [ ] A GLB prefab redeem with it On Impact: plays at the GLB's impact frame.

## Tracking per Puppet
- [ ] Two Puppet sources. ⚙ Puppet Configuration → General: pick one in
      "Puppet" at the top; What tracks what shows its own: give it Arms →
      Controller (or Expressions → Off). Only that Puppet changes. Pick the
      other: its parts are as they were.
- [ ] Save the scene collection, restart OBS: each keeps its own.
- [ ] MediaPipe on, one Puppet's face on iFacialMocap, the other's on
      MediaPipe: MediaPipe tracks the face for that one.

## Scene: colours (each slot, rainbow, transition)
- [ ] 🎭 Puppet redeem → 🎨 colour → "Each slot its own": the avatar's slots
      listed (a new list), each its own colour; ➕ Add slot takes any number
      (one this avatar lacks says so and is skipped). Several "random": each a
      different colour. Transition 2 s: the colours glide (red, green, blue
      moving), not jump. The timer: all back, gliding too.
- [ ] "🌈 Rainbow" (the redeem made for you: turning, 1 s in and out, 1 min):
      every slot its own hue, turning; it fades out at the end. Speed 0: still.
- [ ] "One slot" works as before; a viewer's "pink", "gold", "#33ccff",
      "random" in {1} too.

## Hair against the body, across GLBs
- [ ] Amouri (head in avatar.glb, body in basiccloth.glb, hair in
      Spikyhair.glb): move the arms through the hair / turn: the hair stays
      outside the arms, the chest, the shoulders (it went through them).
- [ ] The front bangs don't lean out more than before (the head's collider
      is the face's).
- [ ] The forearm too: the hair no longer passes through the lower arm
      (colliders now thicker at the shoulder, thinner at the wrist, sized
      from the outer part of the skin).
- [ ] Puppet properties → 🪢 Spring bones → "Show colliders": orange wire
      capsules over the picture, following the arms / head / chest as they
      move. Each should cover its limb about to the skin. Off: gone.
- [ ] With the setting on, OBS's log has no "tried to use over 512"
      warnings, and the frame time stays about the same.

## 🎥 Puppet Camera filter (every Puppet has one)
- [ ] Each Puppet source has "🎥 Puppet Camera" in its filters by itself (a
      new one too); remove it: it's back within a second.
- [ ] Its sliders: Zoom (x), Camera (as the source / perspective /
      orthographic), Centre, Turn around, Position (3), Spin. All at their
      start (1, as the source, 0…): nothing changes.
- [ ] Spin 45: the camera goes round the model (the model doesn't turn;
      the lit side changes as the camera goes round). Spin back to 0: the
      camera eases back to its original angle (Orbit kept), the shortest way,
      in one second however far round: several Puppets stopped at once settle
      together. Spin goes up to 360 (a turn a second) either way.
- [ ] A Studio pose with Spin 0 (from one spinning): the return starts as
      the pose starts (no second of slower turning first); a pose with a
      spin still speeds up smoothly.
      While spinning it never jumps back by itself. Negative: the other way.
- [ ] In Scene's Studio, the source's filter part shows its sliders; two poses
      with different Zoom / Turn / Position ease from one to the other.

## ⚙ Configuration → 🎬 Animations
- [ ] ➕ Add animation… → a Mixamo .dae downloaded With Skin: "Added …: its
      clip"; at once in every Puppet's Animation list and Scene's pickers.
- [ ] A .dae Without Skin: "Not added: … download it With Skin".
- [ ] A Theater Rig animation .glb: added the same way.
- [ ] ✕ on one: gone from the list and from the Puppets' animations.

## Colour gradients and the flowing rainbow
- [ ] The "🌗 Gradient" redeem (made for you: pink at the top, blue at the
      bottom, every slot, 1 s in and out, 1 min): each part (her red, the
      vest's grey, the iris) goes from pink to blue down the avatar; moving,
      the colours stay on the body. It fades out at the end.
- [ ] Gradient direction "Left → right (as seen)" and "Front → back"; Slots
      "2" only: the other slots untouched.
- [ ] 🌈 Rainbow, Flow "Down the part", turning: the hues run down each part.
- [ ] "⏹ Colours back to normal" (made for you): a rainbow or gradient on
      with Timer 0 goes (over 1 s), and every slot is its own colour again.
      The colour form warns when a rainbow/gradient has Timer 0.
- [ ] Normal is the properties' colours: give slots colours in the Puppet's
      properties, then a colour redeem: the properties don't change (open
      them: still yours). Its timer's end and "⏹ Colours back to normal"
      glide back to the properties' colours, not the GLB's own. (Colours
      earlier redeems wrote into the properties: set them back once.)
- [ ] Back to normal with a fade, on a slot used by several materials of
      different default colours (avatar + an Also draw GLB): each glides to
      its own colour and stays there; none switches at the end. Same when a
      colour comes in: no material jumps at the start.
- [ ] (The shader change only compiles in OBS: the avatar draws, no effect
      error in the log.)

## Theater Rig: colour slots on some colours, and Overlay
- [ ] Restart Blender. Colour slot box: Pick from Selected on her garment:
      its colours show as swatches with their share (her reds as one).
      Untick all but the red (or the grey top), a slot number, Make Colour
      Slot: in Blender only that part takes the slot's colour (the Multiply
      node "Theater colour slot"); the rest stays as painted.
- [ ] Change the node's colour (B) to try one: Export GLB → Puppet starts
      with that colour; a colour redeem on that slot changes only that part.
- [ ] Remove (next to Make Colour Slot), the part's texture chosen: gone,
      the garment as painted.
- [ ] All swatches ticked: the whole texture follows the slot, as before.
- [ ] Overlay box: Add Overlay… with a logo PNG: it shows over the texture
      with its own colours (no slot); ✕ takes it off.

## Tiles and the normal map
- [ ] Amouri (face atlas 2x2 "Emotion", a normal map on the face): in OBS,
      the face's bumps (nose, eyelids, lips) sit where they should, on
      Normal and on each tile (shy, gloom, salty), not shrunk to a quarter.
      (The shader change only compiles in OBS: watch the log for an effect
      error when it loads.)

## A GLB prefab following the avatar
- [ ] A prefab GLB with an armature named like the avatar's (a hat or wings
      skinned to Head / Spine2…, exported with Blender's glTF export): spawn
      it while you move: it stays on you, moving with you, and plays its own
      animation over that. Untick "🦴 Follow the avatar's armature": it's
      placed by the sliders, still.
- [ ] A prefab with no armature (a pie): placed by the sliders, as before.

## The avatar's Default animation
- [ ] Rig (reinstall the zip): "Default animation" above Export GLB: pick an
      action (breathing, a tail…). Export GLB: open the GLB in Windows 3D
      Viewer: it plays that animation.
- [ ] Puppet with the Animation setting on "(the avatar's default…)": the
      avatar loops it. "(the idle motion only)": back to the idle motion.
      A redeem animation plays over it, then it comes back.
- [ ] Scene: export a redeem playing that default: not listed as missing.

## Scene: a redeem exported is one file
- [ ] Export (.red) a prefab redeem whose reaction plays an Animation folder
      clip, with sounds and a custom script. On another PC (or after renaming
      your Animation folder's file away): Import it. It works as is: the GLB,
      sounds, script and the animation (now in the Puppet's Animation folder;
      a Puppet with none gets Theater's "animations" folder). The status line
      says where the animation went.
- [ ] A redeem playing a clip in no Animation folder and not the avatar's
      (a file you removed): Export says that animation is missing.

## Animations (any avatar, not through the avatar's GLB)
- [ ] Puppet source → 🎬 Pose and animation → Animation folder: a folder with
      Mixamo DAE ("With Skin") and Rig's animation GLBs. Their clips show in
      the Animation list and Scene's animation pickers; they play (try two avatars).
- [ ] A DAE downloaded Without Skin: the OBS log says to download it With Skin.
- [ ] Drop a new file in the folder while OBS runs, then "🔄 Reload GLBs"
      (top of the source's properties): it's in the list.
- [ ] Export the avatar again to the same file (no animation now): pick
      that file again in the source's properties (or Reload GLBs): the new
      one shows, its old animations gone from the lists. Nothing is polled:
      without one of those, OBS keeps the one it had.
- [ ] Rig (reinstall the zip), box "Animations" at the top, no avatar needed:
      Import Mixamo (FBX or DAE): its own skeleton next to the avatar, named
      after the file, playing in the timeline. Change it (add an "impact"
      marker), select it, Export Animation → its GLB in the folder you pick.
- [ ] Export Animation with the avatar's skeleton selected (an action made on
      it): works too. Export GLB of the avatar: no animation in it.
- [ ] Convert Mixamo to Animation GLB: a .glb next to each file; the scene
      unchanged (frame rate too).

## Theater Rig: Pick from Selected (colour slot, tiles)
- [ ] Edit Mode on the body, L on the hair (or a few of its faces), Pick:
      the hair's texture, not the skin's. Faces of two textures: the one with
      most faces, the other named in the message.
- [ ] Object Mode on a body with several textures: Pick shows a list with
      thumbnails; clicking one sets it.

## ⚙ Puppet Configuration window
- [ ] 🎭 Theater menu: Puppet's part (its icon) has "⚙ Puppet Configuration…";
      no "Tracking…" and no "🎬 Puppet Animations" any more.
- [ ] "⚙ Puppet Configuration…" opens a window (title bar, taskbar button);
      its ✕ hides it, the menu opens it again.
- [ ] Tabs: General, iFacialMocap, MediaPipe, SteamVR, VR telemetry,
      Leap Motion, Controller, Keyboard & mouse. Each one's switches, address
      (Enter or Apply), sliders and buttons work, and its "Now:" status updates.
- [ ] General / Controller / Keyboard & mouse: the Puppet list (with two
      Puppet sources) edits the one picked.
- [ ] Puppet properties no longer show the controller / keyboard & mouse
      options or "Follow tracking" (they're in the window).
- [ ] Typing in an address box: the keys go to the window.

## Keyboard & mouse (the avatar at a desk)
- [ ] Tracking window: turn on "Keyboard & mouse", set **Arms** to
      "Keyboard & mouse (at a desk)". The desk comes in front of the
      avatar, left hand by WASD, right hand on the mouse (zoom out to see).
- [ ] W A S D, Space, Shift, Ctrl: the right fingers press and the keys sink.
      Other keys (Area, the default): only a tap of the hand on that side,
      no key sinks.
- [ ] Moving the mouse moves the avatar's mouse and hand (now through a
      mouse hook: also in a game that holds the cursor); clicks bend the
      index / middle finger. Your own mouse doesn't feel any slower.
- [ ] Scene's Puppet redeem, Tile: pick Theater Puppet 3 (then 2) as the
      source: its own GLBs, tiles (pictures) and shape keys show, and firing
      it changes that Puppet's tile. A source name not found now says so
      instead of showing the first Puppet's lists.
- [ ] Havoc.glb, mesh s.465 (flat-shaded) and the tail: a style with an
      outline draws one whole contour around them, no broken pieces or gaps
      (the outline now pushes along normals averaged per point). Smooth
      meshes look as before.
- [ ] Havoc's hat (s.465) and tail: no flicker any more (faces doubled
      back to back: only the outside one is drawn). The inside of the hat
      and single sheets seen from behind are lit as that side, not dark.
      Silhouettes of smooth parts look as before.
- [ ] Tile redeem with several shape keys (Scene form: "➕ Shape key", each
      with its strength; an old redeem's single key shows as the first) and
      a Crossfade: the keys fade in with the texture, and out when it goes
      or its timer runs out. Tile to tile sharing a key: it glides from one
      strength to the other, no dip. Control Panel's form: "Blush,
      Fcl_MTH_A=0.5" in its key field.
- [ ] A GLB re-exported from Theater Rig under the same file name: its new
      tiles show in the redeem form (they kept the old file's before).
- [ ] A new Puppet source starts with the keyboard & mouse as tuned on
      Theater Puppet 3 (desk +0.38 / -0.01, hands, tilt -29°, curl -0.54).
- [ ] Closing OBS normally with lip sync on a microphone: no crash
      (theater_puppet.log: "lip sync: its microphone source removed, let go").
- [ ] On the mouse, the index and middle fingers sit about as low as the
      keyboard hand's (they were 10-15° higher). New slider "Mouse: index &
      middle fingers higher (-) or lower (+)" moves just those two, live.
- [ ] Each hand's own height and forward / back sliders; the tilt and
      finger curl sliders.
- [ ] Puppet properties → "Keyboard & mouse: hands": switching (both
      typing, the right hand goes to the mouse while you use it) and typing.
- [ ] "What the keys show": Exact (every key) and Motion only.
- [ ] Left-handed: the mouse on the left, the right hand on the arrows.
- [ ] Desk lower / higher and closer / farther sliders; your own desk GLB.
- [ ] Hands, wrist angles and finger bends look right (worked out, not seen).

## Theater Rig: colour slot kept
- [ ] Reinstall the zip. On a MToon VRM: Make Colour Slot *before*
      Detoonify, then Export: the GLB's texture is the grey one (it used to
      go back to the old one).

## One tile standard (sets)
- [ ] Theater Rig (reinstall the zip): Tile textures → **Convert VRM Tiles**
      on HavocFFT: the box lists the set `expressions` with its 8 tiles.
- [ ] Make Tiles with a **Set** name: the box lists that set; ✕ removes it.
- [ ] Export, load in Puppet: Control Panel log lists the tiles by set.
- [ ] Control Panel "Puppet: Tile Texture": a name; `next` with a set
      (goes through it in the sheet's order); `random` (never the same twice).
- [ ] Scene: the tile pictures are grouped by set, each with ▶ next and
      🎲 random buttons.
- [ ] An old grid redeem (material / columns / rows) still fires; the form
      says so, and picking a tile switches it.

## Tile pictures in Scene
- [ ] Scene Studio → a Puppet redeem → "🧩 Tile texture": under "Tile:", a
      picture of each tile (every material it changes, side by side: face +
      eyes); click one to pick it, the picked one is lit.
- [ ] "A cell of a grid": pick the material, columns, rows: a picture of
      each cell; click to pick it.
- [ ] A GLB from Make Tiles (Theater Rig) shows its tiles the same way.

## Theater Rig: Make Tiles
- [ ] Reinstall Theater Rig from `Documents\theater_rig-0.1.0.zip` (both computers).
- [ ] Panel → Tile textures: pick a sheet texture (Pick from Selected), set
      columns / rows, names (`Open, Closed, Star…`, across then down), Make
      Tiles. The report says which materials were "moved" (UVs on one cell)
      or "over the whole sheet" (they now show the default cell in Blender).
- [ ] Export, load in Puppet: the tiles show by name in the Control Panel /
      Scene tile list and switch the texture.
- [ ] A VRM with its own tile expressions plus tiles you made: both kept.

## Timers and a tile's shape key
- [ ] Reload `puppet.tcp` in the Control Panel (Modules) so the new fields show.
- [ ] Tile with "Shape key with it" (e.g. a blush key) and Timer 10: the tile
      and the key come on, and both go back after 10 s.
- [ ] The same tile fired again before the 10 s run out: the timer restarts,
      and at the end you're back to the tile you had *before the first one*.
- [ ] Timer on a colour: the slot goes back to its colour before (or its own).
- [ ] Timer on Show GLB / Show GLB of group: the GLBs go back as they were
      (with the fade you set).
- [ ] Timer on a shape key: it turns off. On an animation loop: the loop
      before comes back.
- [ ] The same in a Scene Puppet redeem (Timer slider, and "Shape key with
      it" on a tile).

## Reflection
- [ ] Puppet properties → Reflection: pick your 360 background, strength
      ~0.3, "360": the avatar picks up its colours, more at the edges.
- [ ] "360: turn" lines the reflection up with the room.
- [ ] A flat source (a game capture) with "Flat".
- [ ] A scene that contains the Puppet itself: no freeze (the Puppet is
      left out of its own reflection).
- [ ] Cost: OBS's GPU time with it on (it draws the source once more a frame).

## Microphone lipsync
- [ ] Your mic source → Filters → add "🎤 Puppet Lipsync" (after noise
      suppression). Talking opens the avatar's mouth; silence keeps it shut
      (raise the noise gate if keyboard / fan noise moves it).
- [ ] Vowels: A, I, U, E, O look different (the vowel detection is tuned on
      synthetic voices, not yours yet: say which vowels it mixes up).
- [ ] Intensity, smoothing.
- [ ] "Shape key for A…O": your own keys; empty uses Fcl_MTH_A… (or ARKit).
- [ ] With iFacialMocap on: Add / Replace the mouth / Only when no face.

## Controller (the avatar holds one)
- [ ] Tracking window: turn on "Controller", "read through" Auto, then set
      **Arms** to "Controller (held)". The avatar holds the built-in gamepad
      in front of its belly (zoom out the Puppet source to see the hands).
- [ ] Hands and fingers look right around it (palms, thumbs on top, index
      fingers on the triggers). Their angles were worked out, not seen: say
      what's off.
- [ ] Buttons: A/B/X/Y (right thumb reaches, the button sinks), triggers and
      bumpers (index fingers), sticks (they tilt, the thumbs ride), d-pad.
- [ ] Your controller through XInput, and through SDL (Steam's SDL3.dll).
      A PlayStation / Switch controller through SDL.
- [ ] While playing a game (OBS not in front): it still follows.
- [ ] Puppet properties → "Controller it holds": your own GLB (make it from
      `controller/make_gamepad.py`'s names: hand_left/right, stick_left/right…).
- [ ] Arms set back to something else: the controller fades out of the hands.

## iFacialMocap head position
- [ ] Tracking window: Head position → iFacialMocap. Lean left / right, up /
      down, toward / away from the phone: the avatar's head follows, the
      right way and by the right amount (if it's 100× too much or too
      little, or mirrored, tell Claude: the units and axes were read from a
      sample, not seen live).
- [ ] 🎯 Puppet Tracking dock → iFacialMocap → "Re-centre head": where you
      sit now becomes the rest.

## Add / remove GLBs
- [ ] Put 3 GLBs in one group: one shows at a time.
- [ ] "Remove" on a middle one: the ones after it move up, keeping their
      files, Show and group.
- [ ] A source that had Also draw 1–3 before keeps them.

## Fades
- [ ] Show / hide a GLB with Fade 0.5 s: it dissolves in / out (a fine
      grain, then gone), outlines and filters too.
- [ ] A group swap with a fade: one dissolves out while the other comes in.
- [ ] Animate shape key with "hide at the end" and a fade.
- [ ] A tile with Crossfade 0.3 s: the old tile melts into the new one;
      `off` melts back. Grid `next` crossfades each step.
- [ ] Does the dissolve grain look good enough on stream, or should it be a
      true transparency (more work)?

## Tile textures
- [ ] Theater Rig: export HavocFFT.vrm (or WendigoFFT / Wendussy) with
      Export GLB; the report says "8 tile texture expression(s) kept".
- [ ] Puppet with that GLB: Control Panel "Puppet: Tile Texture" with name
      `Gigashad` (or a Scene Puppet redeem, action "🧩 Tile texture"): the skin
      and eyes switch to that tile; `off` brings them back.
- [ ] A grid tile: material `Wolf3D_Eye`, 2 × 2, cell `next` cycles the eyes.
- [ ] Any grid size works (try 4 × 2 on `Wolf3D_Skin`).
- [ ] A GLB exported with an animation from Blender keeps it now (Theater
      Rig's export used to drop animations).
- [ ] On Linux: Blender → Preferences → Get Extensions → Install from Disk →
      `Documents\theater_rig-0.1.0.zip` (rebuilt with the tiles).

## GLB groups
- [ ] Puppet properties: under each "Also draw", **Show** and **Group**. Two
      GLBs with the same group name: ticking Show on one hides the other.
- [ ] Control Panel "Puppet: Show GLB of Group" and Scene's Puppet redeem
      "Show a GLB of a group": a name, `next` (cycles), `none` (hides the group).
- [ ] Shown / hidden GLBs come back the same after an OBS restart.

## Control Panel module and Scene's Puppet redeem
- [ ] Control Panel → Modules → Load Module…
      `C:\ProgramData\obs-studio\plugins\theater-puppet\data\control-panel\puppet.tcp`;
      the log lists your Puppet's GLBs, animations, colour slots.
- [ ] Scene Studio: a redeem of type "🎭 Puppet"; its lists fill in (Puppets,
      GLBs, shape keys); Test fires it.
- [ ] Shape key on: `Fcl_MTH_A` stays open until a second command turns it off.
- [ ] Shape key ping-pong: opens and closes until turned off.
- [ ] Animate shape key: up, down, ping-pong over the duration, then back to normal.
- [ ] Animate shape key with "show at start / hide at end" on an Also draw GLB.
- [ ] Show / hide / toggle a GLB.
- [ ] Set colour slot from Control Panel and from a redeem; `#{1}` with a
      viewer's colour; `reset`.
- [ ] Play animation once / loop / stop (needs a GLB with clips from Blender).

## Colours
- [ ] Puppet properties → Colours → "Recolour slot 0": the hair takes the
      colour; its shadow the same colour, darker (not greyer).
- [ ] Theater Rig's greyscale textures look right recoloured (shading kept).

## Also draw (extra GLBs)
- [ ] "Also draw 1" = `Documents\Puppet_test_box.glb`: a red box in the
      avatar's right hand, following it, under the same filters.
      (Delete the test file afterwards.)

## Animations (from Blender)
- [ ] A GLB with clips: the "Animation" setting loops one in place of the idle motion.
- [ ] A shape-key clip (a face animation) plays; the body's idle motion stays on.

## Place filter
- [ ] Add "🧍 Puppet Place" to the Puppet; its sliders show in Scene Studio's
      filter part; two poses with different turns ease from one to the other.

## Tracking
- [ ] VR telemetry fingers (UDP 7501): finger curls on the avatar.
- [ ] SteamVR (needs a headset SteamVR can stream to; the Frame + Arc B580 can't).
- [ ] Head turns, hand positions and finger curls go the right way (not yet
      checked by watching a person).

## Scene Studio gizmo
- [ ] Hover each handle: it lights up (thicker, lighter) and the cursor
      changes (move, resize, turn). Grab the thin red / green bars and the
      blue ring right on them: the right one moves, also with a fast drag.
- [ ] The red and green bars stop short of the blue ring; near their ends
      it's the ring you grab.
- [ ] Ctrl+Z undoes the last drag (one step per drag), Ctrl+Shift+Z (or
      Ctrl+Y) redoes it; the source moves in OBS too and gets selected.
- [ ] Typing a value in X / Y / W / H / Roll / Pitch / Yaw, or Reset: undone
      with Ctrl+Z. While typing in a field, Ctrl+Z is the field's own.

## Glass jar for the 2D liquid (Rig capture + Scene threshold)
- [ ] Blender (restart it first): select the jar, Theater Rig → Capture
      Image → Add Capture Plane; with the plane active, Save Capture Image →
      "Glass picture": a PNG of the jar as it looks (glass, see-through,
      forest reflections), its walls a bit more solid.
- [ ] Scene Studio: add the PNG as an image source above the liquid layer,
      🎯 Target, tick "Own mask threshold" (180). Pour the liquid redeem
      ("🥛 Disable Decay") into the opening: it goes inside and the walls
      hold it; the glass body and highlights don't stop it.
- [ ] Reopen OBS: the threshold is still 180 on that source.

## Water in a jar (Rig Make Water + Puppet)
- [ ] Blender (restart it): select the jar (Object Mode) → Theater Rig →
      Water → Make Water: a "Water" object fills its inside (its rounded
      square shape, its neck), inside the glass, blue see-through. The jar
      itself unchanged (the old run's water_empty key and the wave settings
      on its glass material are taken off).
- [ ] Animate its shape key water_empty from 1 to 0 (the fill), Export Prop
      with the jar (or as its own prop): in Puppet the liquid rises, its
      sides fitting the jar (also its neck), its surface waving.
- [ ] Not animated: full, waving. The waves stay inside the glass (up and
      down only). Wave height / length / speed: the dialog's settings.

## 🎤 Microphone in Puppet Configuration (no filter needed)
- [ ] ⚙ Puppet Configuration → 🎤 Microphone: tick it, pick your mic's
      source in the list (Mic/Aux, your capture device…). "Now:" says
      "hearing <source>: -xx dB, mouth yy% open" while you speak.
- [ ] Speak: the avatar's mouth opens with the vowels; quiet below the gate:
      shut. Intensity, gate, smoothing, vowels, "with a tracked face",
      VRM/ARKit shapes and the vowel keys all work as the filter's did.
- [ ] Mute the mic in OBS: the mouth closes. Untick: it stops.
- [ ] Restart OBS: it listens again by itself (the source picked kept).
- [ ] The old "🎤 Puppet Lipsync" filter (if still on a source) keeps
      working; its name now points to the Configuration tab.

## 2D in 3D: a bolt from the palm (engine only; the redeem comes later in Rhai)
- [ ] Puppet's log: "Registered theater_puppet_points / theater_puppet_depth".
- [ ] Studio → a ⚡ Lightning redeem → Strike Origin "🎭 A Puppet's point":
      pick the Puppet (or the first one) and the point (right palm…), a
      target, Test: the bolt starts at the palm and follows the hand as it
      moves (also with the Puppet source not ticked as a target). Saved and
      reopened: the point is kept.
- [ ] Curl the fingers in front of it / turn the back of the hand to the
      camera: they hide the start of the bolt; the body behind is covered by
      the bolt. depthBias (default 0.04 m) for how much nearer hides it.
- [x] Head as the origin: the bolt starts inside the head; the face hides it
      until it leaves the head's outline (fixed 2026-11-24: before, only the
      first segment was depth-tested, so it was drawn over the face).
- [x] The bolt comes out toward the viewer (its distance runs from the
      origin's to the front at the target): the face hides its start, but the
      body / arm behind it no longer hides the rest of the bolt.
- [ ] Other points: "left_palm", any bone ("Head", "LeftHandIndex4"…).
- [ ] Normal bolts (no origin) look exactly as before.

## Avatar reactions stack (Scene)
- [ ] Doom on the Puppet: the swirl alone (its squish and jolt were removed;
      add one with the redeem's reaction at start: both show together).
- [ ] Doom, then a throw with a bounce reaction on the same avatar during
      it: the swirl keeps going, the bounce runs with it (before: the
      bounce replaced the swirl).
- [ ] Two throws with the same reaction: still one reaction, the hits add
      up (bite marks) as before.
- [ ] A redeem with a single reaction from the editor looks as before.
- [ ] Doom's swirl on the full-screen Puppet twists around the avatar (not
      the middle of the screen), sized to it, and stays sharp. Swirl size is
      now relative to the avatar (Doom saved with 0.1: try ~0.85).
- [ ] Doom's swirl on a normal (small) avatar looks as before.
- [ ] The Morty hands' shadow is a darker tone of the hand, as the head's, not
      ink black (Grease Pencil and Toon). Recoloured black hair too.

## A clip played once outweighs the tracking
- [ ] Tracked (head, hands, face), a redeem plays "Knocked Out": the whole
      avatar follows the clip, whatever you do; it goes back to you smoothly.
- [ ] A clip that only moves an arm: the head and the other arm stay yours.
- [ ] Arms on the Controller: it's put away during a clip that moves both
      arms, and comes back after.
