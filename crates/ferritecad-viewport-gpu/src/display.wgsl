// SPDX-License-Identifier: MIT
// Only for a presentation surface without an sRGB store. Texture loads
// decode the sRGB samples. Average them in linear light before encoding.

@group(0) @binding(0) var single_sample: texture_2d<f32>;
@group(0) @binding(1) var four_samples: texture_multisampled_2d<f32>;

@vertex
fn triangle(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let corners = array(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    return vec4<f32>(corners[i], 0.0, 1.0);
}

fn encode(linear: vec4<f32>) -> vec4<f32> {
    let rgb = linear.rgb;
    let high = 1.055 * pow(rgb, vec3<f32>(1.0 / 2.4)) - 0.055;
    let srgb = select(high, 12.92 * rgb, rgb <= vec3<f32>(0.0031308));
    return vec4<f32>(srgb, linear.a);
}

@fragment
fn single(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    return encode(textureLoad(single_sample, vec2<i32>(p.xy), 0));
}

@fragment
fn resolve(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(p.xy);
    let sum = textureLoad(four_samples, pixel, 0) + textureLoad(four_samples, pixel, 1)
            + textureLoad(four_samples, pixel, 2) + textureLoad(four_samples, pixel, 3);
    return encode(sum * 0.25);
}
