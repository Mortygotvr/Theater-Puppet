// Grease Pencil: a hand-drawn look, like Blender's Grease Pencil / Line Art.
// Flat fills with one hard shadow tone, the materials' gloss and paper grain; ink lines found in
// the picture (silhouettes, hair over the face, folds) whose width wanders
// and which are redrawn a few times a second ("boil", like animation on
// twos and threes).

const ID = "pencil";
const NAME = "Grease Pencil";

const SHADER = `
uniform float threshold;
uniform float shade_amount;
uniform float grain;
uniform float boil;
uniform float gloss;
uniform float gloss_hard;
uniform float relief;
uniform float4 relief_ink;

float hash(float2 p)
{
	return frac(sin(dot(p, float2(12.9898, 78.233))) * 43758.5453);
}

// The material's normal map: how the surface leans there, along its texture
// (its one level: read without the pixel's gradients, so only where drawn)
float2 lean(float2 uv)
{
	return (normal_tex.SampleLevel(normal_sampler, uv, 0.0).xy * 2.0 - 1.0) * normal_scale;
}

float4 style(Surface s, float4 c)
{
	// Flat fill: lit or shaded, nothing between
	float ndl = dot(s.normal, s.light) * 0.5 + 0.5;
	float lit = step(threshold, ndl);
	float3 shade = lerp(c.rgb, s.shade, shade_amount);
	float3 col = lerp(shade, c.rgb, lit);

	// Gloss: Toon's (toon.rhai), under the grain. The material's highlight (GGX, as Blender's), tinted by its
	// metalness; none on a fully rough one (Detoonify makes VRoid's rough).
	// Varnish (roughness near 0) shows the studio's lights as sharp spots
	float3 h = normalize(s.light + s.view);
	float ndh = saturate(dot(s.normal, h));
	float r = clamp(s.roughness, 0.04, 1.0);
	float blend = saturate(gloss_hard * 4.0);
	// (Drawn hard, varnish's is a spot to see, not a pinpoint)
	float wide = max(r, 0.4 * blend);
	float a2 = wide * wide * wide * wide;
	float dd = ndh * ndh * (a2 - 1.0) + 1.0;
	float spec = a2 / (3.14159265 * dd * dd) * saturate(dot(s.normal, s.light)) * 0.25;
	// Hard: the same highlight cut where it's at a third of its own middle, in
	// one flat tone, as anime draws it. Its edge narrows as gloss_hard goes
	// up, to a pixel's width
	float peak = 0.25 / (3.14159265 * a2);
	float share = spec / peak;
	float cut = max(lerp(0.33, 0.01, gloss_hard), fwidth(share));
	spec = lerp(spec, smoothstep(0.34 - cut, 0.34 + cut, share) * min(peak, 4.0), blend);
	float3 f0 = lerp(float3(0.04, 0.04, 0.04), c.rgb, s.metallic);
	float smooth = saturate((1.0 - r) / 0.6);
	// The sun's highlight (a Blender sun's strength), and the surroundings
	// reflected: a studio's, bright above and dark below, blurred by
	// roughness, more at grazing angles (Fresnel): the sheen glass, varnish
	// and metal show in Blender
	float3 rv = reflect(-s.view, s.normal);
	float3 sky = studio(rv, s.light, s.light_color, r);
	float ndv = saturate(dot(s.normal, s.view));
	float graze = pow(1.0 - ndv, 5.0);
	// Hard: no haze around the highlight, the light from above and the edges'
	// sheen as flat shapes
	float above = max(lerp(0.4, 0.01, gloss_hard), fwidth(rv.y));
	float flat_sky = 0.25 + smoothstep(0.88 - above, 0.88 + above, rv.y) * 2.0 / (1.0 + r * 6.0);
	sky = lerp(sky, float3(flat_sky, flat_sky, flat_sky), blend);
	float rim_cut = max(lerp(0.3, 0.01, gloss_hard), fwidth(graze));
	graze = lerp(graze, smoothstep(0.3 - rim_cut, 0.3 + rim_cut, graze) * 0.5, blend);
	float3 fresnel = f0 + (max(float3(1.0 - r, 1.0 - r, 1.0 - r), f0) - f0) * graze;
	float3 shine = (f0 * spec * 3.0 * s.light_color + fresnel * sky) * gloss * smooth;
	// Brighter than the screen shows: towards white, every channel together
	// (each stopping at its own place drew a yellow ring around gold's)
	float before = max(max(col.r, max(col.g, col.b)), 1.0);
	col = col + shine;
	float top = max(col.r, max(col.g, col.b));
	if (top > before) {
		float over = 1.0 - before / top;
		col = lerp(col * (before / top), float3(before, before, before), over);
	}

	// Relief: what the normal map carves (letters, ornaments), drawn: an ink
	// line where the surface turns, a light and a dark side to each groove.
	// (The ink pass knows the mesh only, and a flat fill hides the rest)
	float2 place = float2(abs(uv_place.x) > 1e-6 ? uv_place.x : 1.0, abs(uv_place.y) > 1e-6 ? uv_place.y : 1.0);
	float2 at = (s.uv - uv_place.zw) / place;
	float2 right = ddx(at);
	float2 down = ddy(at);
	float2 far_r = right * 9.0;
	float2 far_d = down * 9.0;
	// The map around the pixel, read only where the relief is drawn (a material
	// with a normal map, relief on: elsewhere none of it shows, and 0 stands in)
	float drawn = saturate(use_normal) * saturate(relief * 2.0);
	float2 c0 = float2(0.0, 0.0);
	float2 l0 = c0, r0 = c0, u0 = c0, d0 = c0, lu = c0, ru = c0, ld = c0, rd = c0;
	float2 ar0 = c0, ar1 = c0, ar2 = c0, ar3 = c0, ar4 = c0, ar5 = c0, ar6 = c0, ar7 = c0;
	if (drawn > 0.0) {
		c0 = lean(at);
		l0 = lean(at - right);
		r0 = lean(at + right);
		u0 = lean(at - down);
		d0 = lean(at + down);
		lu = lean(at - right - down);
		ru = lean(at + right - down);
		ld = lean(at - right + down);
		rd = lean(at + right + down);
		ar0 = lean(at - far_r);
		ar1 = lean(at + far_r);
		ar2 = lean(at - far_d);
		ar3 = lean(at + far_d);
		ar4 = lean(at + (far_r + far_d) * 0.6);
		ar5 = lean(at - (far_r + far_d) * 0.6);
		ar6 = lean(at + (far_r - far_d) * 0.6);
		ar7 = lean(at - (far_r - far_d) * 0.6);
	}
	float2 turn_x = (ru + r0 * 2.0 + rd - lu - l0 * 2.0 - ld) * 0.25;
	float2 turn_y = (ld + d0 * 2.0 + rd - lu - u0 * 2.0 - ru) * 0.25;
	float turn = sqrt(dot(turn_x, turn_x) + dot(turn_y, turn_y));
	float2 mean = (c0 * 2.0 + l0 + r0 + u0 + d0 + (lu + ru + ld + rd) * 0.5) / 8.0;
	// Against what's around it: a broad curve in the map isn't carving
	float2 around = ar0 + ar1 + ar2 + ar3;
	around += ar4 + ar5 + ar6 + ar7;
	mean -= around / 8.0;
	// Which way it leans in the picture (right, down), and the light's way there
	float2 along_u = float2(right.x, down.x);
	float2 along_v = float2(right.y, down.y);
	float2 leans = (along_u * mean.x - along_v * mean.y) * rsqrt(max(max(dot(along_u, along_u), dot(along_v, along_v)), 1e-20));
	float3 across = normalize(cross(float3(0.0, 1.0, 0.0), s.view) + float3(1e-5, 0.0, 0.0));
	float2 from = float2(dot(s.light, across), -dot(s.light, cross(s.view, across))) + float2(-0.05, -0.1);
	float facing = dot(leans, from) * rsqrt(max(dot(from, from), 1e-6));
	// The higher, the fainter the detail it still draws
	float faint = lerp(0.3, 0.06, relief);
	col = lerp(col, col * 0.55, smoothstep(faint, faint * 1.3, -facing) * drawn);
	col = lerp(col, lerp(col, float3(1.0, 1.0, 1.0), 0.45), smoothstep(faint, faint * 1.3, facing) * drawn);
	col = lerp(col, relief_ink.rgb, smoothstep(faint * 2.0, faint * 3.0, turn) * drawn * relief_ink.a);

	// Paper grain, redrawn with the lines
	float seed = floor(s.time * boil);
	float n = hash(floor(s.screen / 2.0) + seed * 13.17);
	col = col * (1.0 - grain * 0.25 * n);
	return float4(col, c.a);
}
`;

fn defaults() {
    #{
        threshold: 0.5,
        shade_amount: 0.8,
        ink: 3.0,
        line_color: 0xFF2A2830,
        jitter: 0.5,
        boil: 8.0,
        silhouettes: 0.02,
        folds: 0.5,
        grain: 0.3,
        gloss: 1.0,
        gloss_hard: 1.0,
        relief: 0.6,
    }
}

fn properties() {
    [
        slider("threshold", "Light / shade split", 0.0, 1.0, 0.01),
        slider("shade_amount", "Shade colour", 0.0, 1.0, 0.01),
        slider("ink", "Line (pixels)", 0.0, 12.0, 0.5),
        color("line_color", "Line colour"),
        slider("jitter", "Line wobble", 0.0, 1.0, 0.01),
        slider("boil", "Redraws a second (0 = still)", 0.0, 24.0, 1.0),
        slider("silhouettes", "Edges: depth jump (lower = more)", 0.002, 0.2, 0.001),
        slider("folds", "Folds: surface turn (lower = more)", 0.05, 2.0, 0.01),
        slider("grain", "Paper grain", 0.0, 1.0, 0.01),
        slider("gloss", "Gloss (the materials' own shine: 0 none)", 0.0, 3.0, 0.05),
        slider("gloss_hard", "Gloss edge (soft as Blender .. hard as anime)", 0.0, 1.0, 0.01),
        slider("relief", "Relief (normal maps drawn in ink: 0 none)", 0.0, 1.0, 0.01),
    ]
}

fn tick(dt) {
    let s = this.settings;
    #{
        threshold: s.threshold,
        shade_amount: s.shade_amount,
        grain: s.grain,
        boil: s.boil,
        gloss: s.gloss,
        gloss_hard: s.gloss_hard,
        relief: s.relief,
        relief_ink: color_vec(s.line_color),
        lines: s.ink,
        lines_color: color_vec(s.line_color),
        lines_depth: s.silhouettes,
        lines_normal: s.folds,
        lines_jitter: s.jitter,
        lines_boil: s.boil,
    }
}
