shader_type canvas_item;
render_mode unshaded;

// dotforge Polar Layer VFX — Godot 4 2.5D Split CanvasItem Shader
// Exact port of dotforge_core::vfx_graph equations:
//   - Polar coords (r, theta, u) with ellipse squash & tilt
//   - Asymmetric power taper W(u) = W_max * u^p_tail * (1-u)^p_head
//   - Temporal Age sweep: t_birth(u) = delay + u * swing_duration
//   - Pixel-Nyquist 2-octave anisotropic sumi-e brush streaks + negative-space groove cutout
//   - Crisp Gaussian cutting edge with ellipse gradient compensation (grad_r)
//   - Strict quantized palette stops + Bayer4x4 ordered dissolve (zero mixels / soft alpha mud)

uniform float time_norm : hint_range(0.0, 1.0) = 0.35;
uniform vec2 canvas_px = vec2(192.0, 112.0);
uniform vec2 center_px = vec2(96.0, 58.0);
uniform vec2 ellipse_scale = vec2(1.0, 0.42);
uniform float tilt_rad = -0.14;
uniform float start_angle = -0.75;
uniform float arc_sweep = 6.2831853;
uniform bool clockwise = true;

// Timing (normalized 0..1 loop)
uniform float delay = 0.08;
uniform float swing_duration = 0.36;
uniform float lifetime = 0.34;
uniform bool simultaneous = false;

// 2.5D Depth Sandwich: -1 = back (behind actor), 1 = front (in front of actor), 0 = both
uniform int depth_pass = 0;

// Arc geometry
uniform float radius_px = 60.0;
uniform float bulge_amp = 3.5;
uniform float w_max = 14.0;
uniform float p_tail = 2.6;
uniform float p_head = 0.95;
uniform float edge_sigma = 1.25;

// Anisotropic sumi-e brush streaks (2-octave Nyquist-safe defaults)
uniform float brush_freq_u = 1.45;
uniform float brush_freq_v = 4.8;
uniform float brush_threshold = 0.38;
uniform float streak_harmonics = 0.45;
uniform float groove_count = 2.0;
uniform float groove_duty = 0.16;

// Quantized indexed palette stops (6 stops: shadow -> mid -> hot -> white edge)
uniform vec4 col_shadow : source_color = vec4(0.122, 0.027, 0.075, 1.0);
uniform vec4 col_dark   : source_color = vec4(0.459, 0.071, 0.173, 1.0);
uniform vec4 col_mid    : source_color = vec4(0.863, 0.227, 0.231, 1.0);
uniform vec4 col_hot    : source_color = vec4(0.984, 0.620, 0.278, 1.0);
uniform vec4 col_gold   : source_color = vec4(1.000, 0.831, 0.431, 1.0);
uniform vec4 col_edge   : source_color = vec4(1.000, 0.992, 0.969, 1.0);

const float PI_VAL = 3.14159265;
const float TAU_VAL = 6.28318531;

float hash21(vec2 p) {
	p = fract(p * vec2(123.34, 456.21));
	p += dot(p, p + 45.32);
	return fract(p.x * p.y);
}

float smooth_noise(vec2 p) {
	vec2 i = floor(p);
	vec2 f = fract(p);
	vec2 u = f * f * (3.0 - 2.0 * f);
	float a = hash21(i);
	float b = hash21(i + vec2(1.0, 0.0));
	float c = hash21(i + vec2(0.0, 1.0));
	float d = hash21(i + vec2(1.0, 1.0));
	return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

float bayer4(vec2 px) {
	int x = int(mod(floor(px.x), 4.0));
	int y = int(mod(floor(px.y), 4.0));
	int idx = y * 4 + x;
	int m[16] = int[16](
		0, 8, 2, 10,
		12, 4, 14, 6,
		3, 11, 1, 9,
		15, 7, 13, 5
	);
	return (float(m[idx]) + 0.5) / 16.0;
}

float asym_taper(float u) {
	float uc = clamp(u, 0.0, 1.0);
	if (uc <= 0.0 || uc >= 1.0) return 0.0;
	float pt = max(p_tail, 0.05);
	float ph = max(p_head, 0.05);
	float peak_u = clamp(pt / (pt + ph), 0.001, 0.999);
	float peak = pow(peak_u, pt) * pow(1.0 - peak_u, ph);
	return w_max * clamp((pow(uc, pt) * pow(1.0 - uc, ph)) / max(peak, 1e-6), 0.0, 1.0);
}

vec4 pick_stop(float v) {
	float t = clamp(v, 0.0, 1.0);
	if (t < 0.20) return col_shadow;
	if (t < 0.42) return col_dark;
	if (t < 0.64) return col_mid;
	if (t < 0.82) return col_hot;
	return col_gold;
}

void fragment() {
	// Snap to strict 1x integer pixel grid (zero mixels!)
	vec2 px = floor(UV * canvas_px) + vec2(0.5);
	vec2 d = px - center_px;

	float ct = cos(tilt_rad);
	float st = sin(tilt_rad);
	vec2 rot = vec2(d.x * ct + d.y * st, -d.x * st + d.y * ct);
	vec2 scale = max(ellipse_scale, vec2(0.15));
	vec2 loc = rot / scale;

	// Depth sandwich clip
	if (depth_pass < 0 && loc.y >= 0.0) discard;
	if (depth_pass > 0 && loc.y < 0.0) discard;

	float r = length(loc);
	float theta = atan(loc.y, loc.x);
	float d_ang = clockwise
		? mod(theta - start_angle, TAU_VAL)
		: mod(start_angle - theta, TAU_VAL);
	if (arc_sweep < TAU_VAL - 0.001 && d_ang > arc_sweep) discard;

	float u = clamp(d_ang / max(arc_sweep, 0.05), 0.0, 1.0);
	float t_birth = simultaneous ? delay : delay + u * swing_duration;
	float age = time_norm - t_birth;
	if (age < 0.0 || age > lifetime) discard;

	float lu = clamp(age / max(lifetime, 1e-4), 0.0, 1.0);
	float life_fade = pow(1.0 - lu, 1.35);
	float head_lead = simultaneous ? 1.0 : clamp(age / 0.065, 0.0, 1.0);
	float w_arc = asym_taper(u) * (0.28 + 0.72 * life_fade) * head_lead;
	if (w_arc < 0.5) discard;

	float r_out = radius_px + bulge_amp * sin(PI_VAL * u);
	float r_in = r_out - w_arc;
	float grad_r = max(length(vec2(scale.x * cos(theta), scale.y * sin(theta))), 0.25);

	// Razor Gaussian cutting edge on top
	float edge_d = abs(r - r_out) * grad_r;
	float edge_g = exp(-(edge_d * edge_d) / (2.0 * edge_sigma * edge_sigma));
	if (edge_g * pow(sin(PI_VAL * u), 0.35) * life_fade > 0.42) {
		COLOR = col_edge;
	} else if (r <= r_out && r >= r_in) {
		float v = clamp((r - r_in) / max(w_arc, 0.5), 0.0, 1.0);
		// Negative-space speed groove cutout (Subtract operator)
		float wob = (smooth_noise(vec2(u * 3.0 - age * 1.4, v * 2.0)) - 0.5) * 0.30;
		float g_ph = fract((v + wob) * max(groove_count, 1.0));
		if (groove_duty > 0.01 && g_ph < groove_duty && v > 0.14 && v < 0.80) {
			discard;
		}
		// 2-octave Nyquist-safe anisotropic brush streak + coherent ribbon harmonic
		float n0 = smooth_noise(vec2(u * brush_freq_u - age * 1.2, v * brush_freq_v));
		float n1 = smooth_noise(vec2(u * brush_freq_u * 2.05 - age * 1.7 + 3.1, v * brush_freq_v * 1.9 - 1.7));
		float ns = n0 * 0.68 + n1 * 0.32;
		float rib = 0.5 + 0.5 * sin(v * brush_freq_v * PI_VAL + (ns - 0.5) * 3.2 + u * 2.5);
		float val = mix(ns, rib, clamp(streak_harmonics, 0.0, 0.85));
		// Bayer4x4 ordered dissolve near end of lifetime
		if (lu > 0.52) {
			float dp = (lu - 0.52) / 0.48;
			if (bayer4(px) < dp + (1.0 - v) * 0.25) discard;
		}
		if (val < brush_threshold * 0.65) {
			COLOR = col_shadow;
		} else {
			COLOR = pick_stop(v * 0.78 + life_fade * 0.32 - (1.0 - u) * 0.12);
		}
	} else {
		discard;
	}
}
