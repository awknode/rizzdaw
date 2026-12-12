// GPU visualizer renderer (R-UI-06). One quad covers the transport-bar
// visualizer; the fragment shader interpolates normalized display values and
// draws the oscilloscope line or spectrum line/fill with the rizz gradient.

struct Uniforms {
    // Drawing rect in points: x0, y0, x1, y1.
    rect: vec4<f32>,
    // Framebuffer width, height, pixels-per-point, mode (0=scope, 1=spectrum).
    screen: vec4<f32>,
    // Value count, opacity, two reserved lanes.
    control: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read> values: array<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var corner = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corner[vi];
    let r = u.rect * u.screen.z;
    let x = mix(floor(r.x), ceil(r.z), c.x);
    let y = mix(floor(r.y), ceil(r.w), c.y);
    var out: VsOut;
    out.pos = vec4<f32>(
        x / u.screen.x * 2.0 - 1.0,
        1.0 - y / u.screen.y * 2.0,
        0.0,
        1.0,
    );
    return out;
}

fn rizz_gradient(t: f32) -> vec3<f32> {
    let a = vec3<f32>(0.486, 0.361, 1.0); // #7C5CFF
    let b = vec3<f32>(1.0, 0.302, 0.553); // #FF4D8D
    return mix(a, b, clamp(t, 0.0, 1.0));
}

fn value_at(t: f32) -> f32 {
    let count = max(u32(u.control.x), 2u);
    let f = clamp(t, 0.0, 1.0) * f32(count - 1u);
    let i0 = min(u32(floor(f)), count - 1u);
    let i1 = min(i0 + 1u, count - 1u);
    let frac = f - floor(f);
    return mix(values[i0], values[i1], frac);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let r = u.rect * u.screen.z;
    let px = in.pos.xy;
    if (px.x < r.x || px.x > r.z || px.y < r.y || px.y > r.w) {
        discard;
    }
    let w = max(r.z - r.x, 1.0);
    let h = max(r.w - r.y, 1.0);
    let uvx = clamp((px.x - r.x) / w, 0.0, 1.0);
    let uvy = clamp((px.y - r.y) / h, 0.0, 1.0);
    let v = clamp(value_at(uvx), 0.0, 1.0);
    let line_y = 1.0 - v;
    let dy_px = abs(uvy - line_y) * h;

    // 1.2 physical-pixel core plus a narrow additive-looking glow.
    let core = 1.0 - smoothstep(0.8, 1.9, dy_px);
    let glow = (1.0 - smoothstep(0.0, 6.0, dy_px)) * 0.24;
    var coverage = max(core, glow);

    // Spectrum mode adds a translucent filled area below the magnitude line.
    if (u.screen.w > 0.5 && uvy > line_y) {
        let depth = clamp((uvy - line_y) / max(1.0 - line_y, 0.05), 0.0, 1.0);
        coverage = max(coverage, 0.20 * (1.0 - 0.45 * depth));
    }

    if (coverage <= 0.001) {
        discard;
    }
    let base = rizz_gradient(uvx);
    let brighten = mix(base, vec3<f32>(1.0), 0.28 * core);
    let alpha = coverage * clamp(u.control.y, 0.0, 1.0);
    // Premultiplied alpha, matching egui-wgpu blending.
    return vec4<f32>(brighten * alpha, alpha);
}
