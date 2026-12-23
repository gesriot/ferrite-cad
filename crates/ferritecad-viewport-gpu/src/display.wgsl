// SPDX-License-Identifier: MIT
// Only for a presentation surface without an sRGB store. The render
// pass resolves first. Reading the sRGB result returns a linear colour.

@group(0) @binding(0) var resolved: texture_2d<f32>;

@vertex
fn triangle(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let corners = array(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    return vec4<f32>(corners[i], 0.0, 1.0);
}

@fragment
fn present(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let linear = textureLoad(resolved, vec2<i32>(p.xy), 0);
    let rgb = linear.rgb;
    let high = 1.055 * pow(rgb, vec3<f32>(1.0 / 2.4)) - 0.055;
    let srgb = select(high, 12.92 * rgb, rgb <= vec3<f32>(0.0031308));
    return vec4<f32>(srgb, linear.a);
}
