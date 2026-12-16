// 8-Bit: the avatar as an old game's sprite, on its body: big pixels cut
// along its bones and fixed on them (an arm's turn with the arm), few
// colours, light in steps. The colours are Theater Scene's "Theater 8-Bit"
// filter's (eight_bit.rhai there), which does a whole source, flat.

const ID = "eight_bit";
const NAME = "8-Bit";

const SHADER = `
uniform float palette;       // 0: its own colours, 1: 256, 2: NES, 3: Game Boy
uniform float dither;        // 0-1
uniform float light_steps;   // tones from shade to light
uniform float shade_amount;

// The closer to c of best (its colour, and its distance in w) and p
// (0-255). Green counts most, as the eye sees it
float4 nearer(float4 best, float3 c, float3 p) {
	float3 q = p / 255.0;
	float3 d = (c - q) * float3(0.55, 0.77, 0.33);
	float dist = dot(d, d);
	return dist < best.w ? float4(q, dist) : best;
}

// The NES's colours
float3 nes(float3 c) {
	float4 b = float4(0.0, 0.0, 0.0, 10.0);
	b = nearer(b, c, float3(124.0, 124.0, 124.0));
	b = nearer(b, c, float3(0.0, 0.0, 252.0));
	b = nearer(b, c, float3(0.0, 0.0, 188.0));
	b = nearer(b, c, float3(68.0, 40.0, 188.0));
	b = nearer(b, c, float3(148.0, 0.0, 132.0));
	b = nearer(b, c, float3(168.0, 0.0, 32.0));
	b = nearer(b, c, float3(168.0, 16.0, 0.0));
	b = nearer(b, c, float3(136.0, 20.0, 0.0));
	b = nearer(b, c, float3(80.0, 48.0, 0.0));
	b = nearer(b, c, float3(0.0, 120.0, 0.0));
	b = nearer(b, c, float3(0.0, 104.0, 0.0));
	b = nearer(b, c, float3(0.0, 88.0, 0.0));
	b = nearer(b, c, float3(0.0, 64.0, 88.0));
	b = nearer(b, c, float3(188.0, 188.0, 188.0));
	b = nearer(b, c, float3(0.0, 120.0, 248.0));
	b = nearer(b, c, float3(0.0, 88.0, 248.0));
	b = nearer(b, c, float3(104.0, 68.0, 252.0));
	b = nearer(b, c, float3(216.0, 0.0, 204.0));
	b = nearer(b, c, float3(228.0, 0.0, 88.0));
	b = nearer(b, c, float3(248.0, 56.0, 0.0));
	b = nearer(b, c, float3(228.0, 92.0, 16.0));
	b = nearer(b, c, float3(172.0, 124.0, 0.0));
	b = nearer(b, c, float3(0.0, 184.0, 0.0));
	b = nearer(b, c, float3(0.0, 168.0, 0.0));
	b = nearer(b, c, float3(0.0, 168.0, 68.0));
	b = nearer(b, c, float3(0.0, 136.0, 136.0));
	b = nearer(b, c, float3(248.0, 248.0, 248.0));
	b = nearer(b, c, float3(60.0, 188.0, 252.0));
	b = nearer(b, c, float3(104.0, 136.0, 252.0));
	b = nearer(b, c, float3(152.0, 120.0, 248.0));
	b = nearer(b, c, float3(248.0, 120.0, 248.0));
	b = nearer(b, c, float3(248.0, 88.0, 152.0));
	b = nearer(b, c, float3(248.0, 120.0, 88.0));
	b = nearer(b, c, float3(252.0, 160.0, 68.0));
	b = nearer(b, c, float3(248.0, 184.0, 0.0));
	b = nearer(b, c, float3(184.0, 248.0, 24.0));
	b = nearer(b, c, float3(88.0, 216.0, 84.0));
	b = nearer(b, c, float3(88.0, 248.0, 152.0));
	b = nearer(b, c, float3(0.0, 232.0, 216.0));
	b = nearer(b, c, float3(120.0, 120.0, 120.0));
	b = nearer(b, c, float3(252.0, 252.0, 252.0));
	b = nearer(b, c, float3(164.0, 228.0, 252.0));
	b = nearer(b, c, float3(184.0, 184.0, 248.0));
	b = nearer(b, c, float3(216.0, 184.0, 248.0));
	b = nearer(b, c, float3(248.0, 184.0, 248.0));
	b = nearer(b, c, float3(248.0, 164.0, 192.0));
	b = nearer(b, c, float3(240.0, 208.0, 176.0));
	b = nearer(b, c, float3(252.0, 224.0, 168.0));
	b = nearer(b, c, float3(248.0, 216.0, 120.0));
	b = nearer(b, c, float3(216.0, 248.0, 120.0));
	b = nearer(b, c, float3(184.0, 248.0, 184.0));
	b = nearer(b, c, float3(184.0, 248.0, 216.0));
	b = nearer(b, c, float3(0.0, 252.0, 252.0));
	b = nearer(b, c, float3(248.0, 216.0, 248.0));
	b = nearer(b, c, float3(0.0, 0.0, 0.0));
	return b.rgb;
}

float bayer2(float2 a) {
	a = floor(a);
	return frac(a.x * 0.5 + a.y * a.y * 0.75);
}

// The dither pattern at a big pixel: -0.5 to 0.5, over 4 x 4 of them
float bayer4(float2 a) {
	return bayer2(a * 0.5) * 0.25 + bayer2(a) - 0.46875;
}

// c in the palette (1: 256 colours, 2: NES, 3: Game Boy), d: its dither
float3 to_palette(float3 c, float d, float which) {
	c = saturate(c);
	if (which > 2.5) {
		float l = floor(saturate(dot(c, float3(0.299, 0.587, 0.114))) * 3.0 + 0.5 + d);
		if (l < 0.5) return float3(15.0, 56.0, 15.0) / 255.0;
		if (l < 1.5) return float3(48.0, 98.0, 48.0) / 255.0;
		if (l < 2.5) return float3(139.0, 172.0, 15.0) / 255.0;
		return float3(155.0, 188.0, 15.0) / 255.0;
	}
	if (which > 1.5)
		return nes(saturate(c + d * 0.2));
	// 8 bits a pixel: 3 red, 3 green, 2 blue
	float3 steps = float3(7.0, 7.0, 3.0);
	return saturate(floor(c * steps + 0.5 + d) / steps);
}

float4 style(Surface s, float4 c)
{
	// The light, in steps; the dither mixes one into the next
	float d = bayer4(s.cell) * dither;
	float lit = smoothstep(0.2, 0.8, dot(s.normal, s.light) * 0.5 + 0.5);
	float steps = max(light_steps - 1.0, 1.0);
	lit = saturate(floor(lit * steps + 0.5 + d) / steps);
	return float4(lerp(lerp(c.rgb, s.shade, shade_amount), c.rgb * s.light_color, lit), c.a);
}

// Last, so the sky and what the material gives off are in the palette too
float4 finish(Surface s, float4 c)
{
	if (palette > 0.5)
		c.rgb = to_palette(c.rgb, bayer4(s.cell) * dither, palette);
	return c;
}
`;

fn defaults() {
    #{ pixels: 1.5, palette: 1, dither: 0.25, light_steps: 3, shade_amount: 1.0, outline: 0.0, outline_color: 0xFF101018 }
}

fn properties() {
    [
        slider("pixels", "Pixel size (cm on the body)", 0.3, 10.0, 0.1),
        choice("palette", "Colours", [
            ["256 colours (8-bit)", "1"],
            ["NES", "2"],
            ["Game Boy (4 greens)", "3"],
            ["Its own colours (big pixels only)", "0"],
        ]),
        slider("dither", "Dither (mixes colours in a pattern)", 0.0, 1.0, 0.01),
        int_slider("light_steps", "Light steps", 2, 8, 1),
        slider("shade_amount", "Shade colour", 0.0, 1.0, 0.01),
        slider("outline", "Outline (mm)", 0.0, 20.0, 0.1),
        color("outline_color", "Outline colour"),
    ]
}

fn tick(dt) {
    let s = this.settings;
    #{
        pixels: s.pixels / 100.0,
        palette: s.palette,
        dither: s.dither,
        light_steps: s.light_steps,
        shade_amount: s.shade_amount,
        outline_width: s.outline / 1000.0,
        outline_color: color_vec(s.outline_color),
    }
}
