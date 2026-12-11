// Notchly DirectComposition premultiplied superellipse + Smooth-Union Liquid Side Bubble mask,
// ambient shadow, and zero-CPU-during-spring dual/triple-texture GPU UI composite.

struct MaskUniforms {
    // xy = pill center (px), zw = pill half-size (px)
    center_half: vec4f,
    // x = corner extent radius (px), y = superellipse exponent (2..3.6), z = flush_top (0 or 1), w = shadow opacity
    shape_params: vec4f,
    // x = shadow offset y (px), y = shadow blur sigma (px), z = collapsed_alpha (0..1), w = expanded_alpha (0..1)
    shadow_fade: vec4f,
    // xy = side bubble center (px), zw = side bubble half-size (px)
    bubble_center_half: vec4f,
    // x = bubble corner r (px), y = bubble exponent, z = smooth-union k (px), w = bubble_alpha (0..1)
    bubble_params: vec4f,
    // x = notch position (-1 = TopLeft, 0 = TopCenter, +1 = TopRight), y = canvas_width_px, zw = reserved
    corner_flags: vec4f,
};

@group(0) @binding(0) var<uniform> u: MaskUniforms;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var liquid_tex: texture_2d<f32>;
@group(0) @binding(3) var collapsed_ui_tex: texture_2d<f32>;
@group(0) @binding(4) var expanded_ui_tex: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs_full(@builtin(vertex_index) idx: u32) -> VsOut {
    let xy = vec2f(f32((idx << 1u) & 2u), f32(idx & 2u));
    var out: VsOut;
    out.pos = vec4f(xy * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2f(xy.x, 1.0 - xy.y);
    return out;
}

// Continuous superellipse (squircle) signed distance strictly safe against DX12 pow(0.0, n) NaN.
fn sd_superellipse_box(p: vec2f, center: vec2f, half: vec2f, r: f32, n: f32) -> f32 {
    let w = abs(p - center) - (half - vec2f(r));
    let g = max(w.x, w.y);
    if g <= 0.0 {
        return g - r;
    }
    let q = max(w, vec2f(0.0));
    if n <= 2.01 {
        return length(q) - r;
    }
    let qs = max(q, vec2f(1e-6));
    let l = pow(pow(qs.x, n) + pow(qs.y, n), 1.0 / n);
    let grad = pow(max(qs / l, vec2f(1e-6)), vec2f(n - 1.0));
    return (l - r) / max(length(grad), 1e-4);
}

// Polynomial smooth-min matching liquid-rust's liquid smooth-union SDF neck.
fn smin(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.01 {
        return min(a, b);
    }
    let h = max(k - abs(a - b), 0.0) / k;
    return min(a, b) - h * h * k * 0.25;
}

fn scene_sdf(p: vec2f) -> f32 {
    let ear_k = u.shape_params.z;
    let pos_mode = u.corner_flags.x;
    let canvas_w = u.corner_flags.y;
    let r = max(u.shape_params.x, 1.0);
    let n = max(u.shape_params.y, 2.0);
    var center = u.center_half.xy;
    var half = u.center_half.zw;
    if ear_k > 0.5 {
        // Extend top edge above y=0 so bottom corners stay rounded while top joins the bezel.
        center.y -= r * 0.5;
        half.y += r * 0.5;
        // For corner-anchored MacBook Notch, extend the flush side off-screen so only the inner
        // corner rounds and flares smoothly!
        if pos_mode < -0.5 {
            center.x -= r * 0.5;
            half.x += r * 0.5;
        } else if pos_mode > 0.5 {
            center.x += r * 0.5;
            half.x += r * 0.5;
        }
    }
    var d = sd_superellipse_box(p, center, half, r, n);
    if ear_k > 0.5 {
        // Bounded top bezel strip above y=0 smooth-unioned with the notch body:
        // creates true Apple MacBook Pro concave flared top ears (both sides at center,
        // right-only at TopLeft corner, left-only at TopRight corner) with zero stray shadow!
        let bar_half_h = ear_k * 1.6;
        let bar_center = vec2f(center.x, -bar_half_h);
        let bar_half = vec2f(half.x + ear_k * 1.4, bar_half_h);
        let d_bar = sd_superellipse_box(p, bar_center, bar_half, 0.0, 2.0);
        d = smin(d, d_bar, ear_k);
        d = max(d, -p.y);
        if pos_mode < -0.5 {
            d = max(d, -p.x);
        } else if pos_mode > 0.5 {
            d = max(d, p.x - canvas_w);
        }
    }

    if u.bubble_params.w > 0.01 {
        let br = max(u.bubble_params.x, 1.0);
        let bn = max(u.bubble_params.y, 2.0);
        let db = sd_superellipse_box(p, u.bubble_center_half.xy, u.bubble_center_half.zw, br, bn);
        d = smin(d, db, u.bubble_params.z);
    }
    return d;
}

fn srgb_to_linear_safe(c: vec3f) -> vec3f {
    return select(
        vec3f(0.0),
        pow(max(c, vec3f(1e-6)), vec3f(2.2)),
        c > vec3f(1e-5),
    );
}

fn erf_approx(x: f32) -> f32 {
    let c = clamp(x, -4.0, 4.0);
    return tanh(c * (1.1283792 + 0.1003 * c * c));
}

fn gaussian_outside(d: f32, sigma: f32) -> f32 {
    return 0.5 + 0.5 * erf_approx(d / (max(sigma, 1e-3) * 1.4142135));
}

fn blend_ui_layer(out_rgb: vec3f, out_a: f32, tex_sample: vec4f, opacity: f32, cov: f32) -> vec4f {
    let ui_a = clamp(tex_sample.a * opacity, 0.0, 1.0) * cov;
    if ui_a <= 0.001 {
        return vec4f(out_rgb, out_a);
    }
    let straight_srgb = clamp(tex_sample.rgb / max(tex_sample.a, 1e-4), vec3f(0.0), vec3f(1.0));
    let straight_lin = srgb_to_linear_safe(straight_srgb);
    let ui_rgb = straight_lin * ui_a;
    let rgb = ui_rgb + out_rgb * (1.0 - ui_a);
    let a = clamp(ui_a + out_a * (1.0 - ui_a), 0.0, 1.0);
    return vec4f(rgb, a);
}

@fragment
fn fs_composite(v: VsOut) -> @location(0) vec4f {
    let p = v.pos.xy;
    let shadow_opacity = u.shape_params.w;

    let d = scene_sdf(p);
    let cov = clamp(0.5 - d, 0.0, 1.0);

    var shadow_alpha = 0.0;
    if cov < 1.0 && shadow_opacity > 0.0 {
        let shadow_d = scene_sdf(p - vec2f(0.0, u.shadow_fade.x));
        shadow_alpha = shadow_opacity * (1.0 - gaussian_outside(shadow_d, u.shadow_fade.y));
        shadow_alpha = clamp(shadow_alpha, 0.0, 1.0) * (1.0 - cov);
        if shadow_alpha < 0.003 {
            shadow_alpha = 0.0;
        }
    }

    if cov <= 0.0 {
        return vec4f(0.0, 0.0, 0.0, shadow_alpha);
    }

    let glass_rgb = textureSampleLevel(liquid_tex, samp, v.uv, 0.0).rgb;
    var acc = vec4f(glass_rgb * cov, clamp(cov + shadow_alpha * (1.0 - cov), 0.0, 1.0));

    let col_op = u.shadow_fade.z;
    if col_op > 0.005 {
        let col_sample = textureSampleLevel(collapsed_ui_tex, samp, v.uv, 0.0);
        acc = blend_ui_layer(acc.rgb, acc.a, col_sample, col_op, cov);
    }

    let exp_op = u.shadow_fade.w;
    if exp_op > 0.005 {
        let slide_uv = vec2f(v.uv.x, clamp(v.uv.y + (1.0 - exp_op) * 0.014, 0.0, 1.0));
        let exp_sample = textureSampleLevel(expanded_ui_tex, samp, slide_uv, 0.0);
        acc = blend_ui_layer(acc.rgb, acc.a, exp_sample, exp_op, cov);
    }

    return acc;
}
