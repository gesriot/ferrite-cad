// SPDX-License-Identifier: MIT
// The palette specifies the levels shown in the window. On an sRGB-only
// surface the store encodes RGB, so undo that transfer before the store.
override srgb_target: bool = false;

fn display_colour(value: vec4<f32>) -> vec4<f32> {
    if (!srgb_target) {
        return value;
    }
    let rgb = clamp(value.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let linear = select(pow((rgb + 0.055) / 1.055, vec3<f32>(2.4)),
                        rgb / 12.92, rgb <= vec3<f32>(0.04045));
    return vec4<f32>(linear, value.a);
}
