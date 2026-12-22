// --- backdrops --- //

// A box that shows what is drawn under it blurred. What is under it is halved until its blur is a few pixels wide,
// blurred across and then down, and laid back in the box at its own size. Concatenated after `shaders.wgsl`.

struct BackdropParams {
    // The part of the source read, in its texels.
    source: Bounds,
    // The size of what is drawn, in its texels.
    size: vec2<f32>,
    // Which way the blur goes: across or down.
    direction: vec2<f32>,
    bounds: Bounds,
    content_mask: Bounds,
    rounding: Bounds,
    corner_radii: vec4<f32>,
    rounding_radii: vec4<f32>,
    viewport_size: vec2<f32>,
    // The blur's standard deviation, in the texels it is drawn in.
    sigma: f32,
    saturation: f32,
    opacity: f32,
    pad_x: u32,
    pad_y: u32,
    pad_z: u32,
}

@group(0) @binding(0) var<uniform> backdrop: BackdropParams;
@group(0) @binding(1) var t_backdrop: texture_2d<f32>;
@group(0) @binding(2) var s_backdrop: sampler;

@vertex
fn vs_backdrop_whole(@builtin(vertex_index) vertex_id: u32) -> @builtin(position) vec4<f32> {
    let unit_vertex = vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u));
    return vec4<f32>(unit_vertex * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

// Halves the source, each pixel the mean of four.
@fragment
fn fs_backdrop_halve(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let least = backdrop.source.origin + 0.5;
    let most = backdrop.source.origin + backdrop.source.size - 0.5;
    let texel = clamp(backdrop.source.origin + position.xy * 2.0, least, max(least, most));
    return textureSampleLevel(t_backdrop, s_backdrop,
        texel / vec2<f32>(textureDimensions(t_backdrop)), 0.0);
}

// The blur reads past the box as if the box were mirrored there, as Chromium's does: nothing outside it shows in it.
@fragment
fn fs_backdrop_blur(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(backdrop.size);
    let center = vec2<i32>(position.xy);
    let step = vec2<i32>(backdrop.direction);
    let reach = i32(ceil(backdrop.sigma * 3.0));
    var color = vec4<f32>(0.0);
    var total = 0.0;
    for (var i = -reach; i <= reach; i++) {
        var texel = center + step * i;
        texel = select(texel, -1 - texel, texel < vec2<i32>(0));
        texel = select(texel, 2 * size - 1 - texel, texel >= size);
        texel = clamp(texel, vec2<i32>(0), size - 1);
        let weight = exp(-f32(i * i) / (2.0 * backdrop.sigma * backdrop.sigma));
        color += textureLoad(t_backdrop, texel, 0) * weight;
        total += weight;
    }
    return color / total;
}

@vertex
fn vs_backdrop(@builtin(vertex_index) vertex_id: u32) -> @builtin(position) vec4<f32> {
    let unit_vertex = vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u));
    let clipped = clip_to_mask(unit_vertex, backdrop.bounds, backdrop.content_mask);
    let position = clipped.position / backdrop.viewport_size;
    return vec4<f32>(position * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

fn backdrop_corners(radii: vec4<f32>) -> Corners {
    return Corners(radii.x, radii.y, radii.z, radii.w);
}

// Lays the blurred source back in the box, `source` being where what was blurred is in the window.
@fragment
fn fs_backdrop(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = clamp((position.xy - backdrop.source.origin) / backdrop.source.size * backdrop.size,
        vec2<f32>(0.5), max(vec2<f32>(0.5), backdrop.size - 0.5));
    let color = textureSampleLevel(t_backdrop, s_backdrop,
        texel / vec2<f32>(textureDimensions(t_backdrop)), 0.0);
    // `saturate()` as Filter Effects has it.
    let gray = vec3<f32>(dot(color.rgb, vec3<f32>(0.213, 0.715, 0.072)));
    let saturated = clamp(mix(gray, color.rgb, backdrop.saturation), vec3<f32>(0.0), vec3<f32>(1.0));
    let rounding = Rounding(backdrop.rounding, backdrop_corners(backdrop.rounding_radii));
    let alpha = saturate(0.5 - quad_sdf(position.xy, backdrop.bounds,
            backdrop_corners(backdrop.corner_radii)))
        * rounding_alpha(position.xy, rounding) * backdrop.opacity;
    // What a frame holds is premultiplied by its alpha, however what is drawn on it is blended.
    return vec4<f32>(saturated, color.a) * alpha;
}

// The frame as it was drawn, onto the window's own texture.
@fragment
fn fs_backdrop_present(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(t_backdrop, vec2<i32>(position.xy), 0);
}
