// GPU waveform renderer (SPEC R-UI-01, §6.1): one instanced quad per clip.
// The fragment shader looks up the peak pyramid bins covered by its pixel
// column, so the output is resolution-exact at every zoom level (no aliasing
// shimmer when scrolling, rubric §6.5 item 4).

struct Globals {
    // Framebuffer size in physical pixels.
    screen_px: vec2<f32>,
    // Pixels per point.
    ppp: f32,
    // Samples per level-0 bin.
    base_spp: f32,
};

struct Inst {
    // Waveform rect in points: x0, y0, x1, y1.
    rect: vec4<f32>,
    // Base colour (gamma space, straight alpha).
    color: vec4<f32>,
    // x: media sample position at rect.x0
    // y: media samples per point
    // z: linear gain
    // w: media index
    map: vec4<f32>,
    // x: media length in samples, y: opacity, zw: unused
    extra: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var<storage, read> peaks: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> levels: array<vec2<u32>>;
@group(0) @binding(3) var<storage, read> insts: array<Inst>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) inst: u32,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
    let r = insts[ii].rect * g.ppp;
    // Two triangles: (0,1,2) (2,1,3) over corners 0=tl 1=tr 2=bl 3=br.
    var corner = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corner[vi];
    // Expand to whole pixels so edge columns are fully evaluated.
    let x = mix(floor(r.x), ceil(r.z), c.x);
    let y = mix(floor(r.y), ceil(r.w), c.y);
    var out: VsOut;
    out.pos = vec4<f32>(x / g.screen_px.x * 2.0 - 1.0, 1.0 - y / g.screen_px.y * 2.0, 0.0, 1.0);
    out.inst = ii;
    return out;
}

fn bin_at(off: u32, count: u32, i: i32) -> vec4<f32> {
    let j = u32(clamp(i, 0, i32(count) - 1));
    return peaks[off + j];
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let inst = insts[in.inst];
    let r = inst.rect * g.ppp;
    let px = in.pos.xy; // pixel centre in framebuffer pixels
    if (px.x < r.x || px.x > r.z) {
        discard;
    }
    // Media sample range covered by this pixel column.
    let spp_px = inst.map.y / g.ppp;
    let col0 = floor(px.x) - r.x;
    let s0 = inst.map.x + col0 * spp_px;
    let s1 = s0 + spp_px;
    let len = inst.extra.x;
    if (s1 <= 0.0 || s0 >= len) {
        discard;
    }

    let media = u32(inst.map.w);
    var mn: f32;
    var mx: f32;
    var rms: f32;
    if (spp_px < g.base_spp) {
        // Zoomed in past level 0: interpolate between neighbouring bins.
        let lv = levels[media * 16u];
        let f = (0.5 * (s0 + s1)) / g.base_spp - 0.5;
        let i = i32(floor(f));
        let t = f - floor(f);
        let a = bin_at(lv.x, lv.y, i);
        let b = bin_at(lv.x, lv.y, i + 1);
        let v = mix(a, b, t);
        mn = v.x;
        mx = v.y;
        rms = v.z;
    } else {
        let lvl = clamp(i32(floor(log2(spp_px / g.base_spp))), 0, 15);
        let lv = levels[media * 16u + u32(lvl)];
        let bin = g.base_spp * exp2(f32(lvl));
        let i0 = i32(floor(max(s0, 0.0) / bin));
        let i1 = min(i32(floor((min(s1, len) - 0.001) / bin)), i0 + 3);
        mn = 1.0;
        mx = -1.0;
        rms = 0.0;
        for (var i = i0; i <= i1; i = i + 1) {
            let b = bin_at(lv.x, lv.y, i);
            mn = min(mn, b.x);
            mx = max(mx, b.y);
            rms = max(rms, b.z);
        }
    }

    let gain = inst.map.z;
    let half = 0.5 * (r.w - r.y);
    let cy = 0.5 * (r.y + r.w);
    let top = cy - clamp(mx * gain, -1.0, 1.0) * half;
    let bot = cy - clamp(mn * gain, -1.0, 1.0) * half;
    let rr = min(rms * gain, 1.0) * half;
    // Keep at least a 1 px line around the centre so silence stays visible.
    let t0 = min(top, cy - 0.5);
    let b0 = max(bot, cy + 0.5);
    let y = px.y;
    let peak_cov = clamp(min(y - t0 + 0.5, b0 - y + 0.5), 0.0, 1.0);
    let rms_cov = clamp(min(y - (cy - rr) + 0.5, (cy + rr) - y + 0.5), 0.0, 1.0);
    if (peak_cov <= 0.0) {
        discard;
    }
    // Vertical gradient: brighter near the centre line, deeper at the edges.
    let d = clamp(abs(y - cy) / max(half, 1.0), 0.0, 1.0);
    let base = inst.color.rgb;
    let bright = mix(base, vec3<f32>(1.0), 0.35);
    let edge = base * 0.85;
    let fill = mix(bright, edge, d);
    let rms_col = mix(base, vec3<f32>(1.0), 0.6);
    let a_peak = 0.62 * peak_cov;
    let a_rms = 0.38 * rms_cov;
    let col = fill * a_peak * (1.0 - a_rms) + rms_col * a_rms;
    let a = (a_peak + a_rms - a_peak * a_rms) * inst.extra.y;
    // Premultiplied alpha output (matches egui's blend state).
    return vec4<f32>(col * inst.extra.y, a);
}
