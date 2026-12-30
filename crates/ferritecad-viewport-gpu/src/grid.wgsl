// SPDX-License-Identifier: MIT
//
// A reference grid on the world's XY plane, drawn from nothing but a vertex
// number.
//
// There is no vertex buffer. Every line is derived from `vertex_index` and the
// spacing in the uniform below, so changing zoom changes one number rather
// than uploading geometry, and nothing about the model's buffers is touched to
// draw a backdrop. The lines are in world space and go through the same
// projection the model does: they move when the camera pans, foreshorten when
// it orbits, and stay on the plane rather than on the screen.

struct Grid {
    view_projection: mat4x4<f32>,
    // Between neighbouring lines, in the same millimetres as everything else.
    minor: f32,
    // Between the heavier ones. A whole multiple of `minor`, so a major line
    // is a minor line drawn more strongly rather than a line of its own.
    major: f32,
    // How far the grid runs from the origin along each axis.
    extent: f32,
    // Lines each side of the origin. The count is fixed, so what a zoom
    // changes is how much world the same lines cover.
    half_lines: u32,
    // Target XY, visible world height at the target, cosine with the floor normal.
    fade: vec4<f32>,
    // Centre and half extents of the soft patch in world XY.
    floor: vec4<f32>,
    // Positive for light, negative for dark, zero for plain inspection.
    theme: f32,
    bottom: f32,
    padding: vec2<f32>,
};

@group(0) @binding(0) var<uniform> grid: Grid;

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    // Where this line sits on the axis it crosses, which is what decides
    // whether it is an axis, a major line or a minor one.
    @location(0) coordinate: f32,
    // 0 for a line of constant x, 1 for a line of constant y.
    @location(1) along: f32,
    @location(2) world: vec2<f32>,
};

@vertex
fn vertex_main(@builtin(vertex_index) vertex: u32) -> VertexOut {
    let per_axis = 2u * grid.half_lines + 1u;
    let line = vertex / 2u;
    let far_end = (vertex % 2u) == 1u;

    var position = vec3<f32>(0.0, 0.0, 0.0);
    var coordinate = 0.0;
    var along = 0.0;
    if (line < per_axis) {
        // Constant x, running along y.
        coordinate = (f32(line) - f32(grid.half_lines)) * grid.minor;
        position = vec3<f32>(coordinate, select(-grid.extent, grid.extent, far_end), 0.0);
    } else {
        coordinate = (f32(line - per_axis) - f32(grid.half_lines)) * grid.minor;
        position = vec3<f32>(select(-grid.extent, grid.extent, far_end), coordinate, 0.0);
        along = 1.0;
    }

    var out: VertexOut;
    out.clip = grid.view_projection * vec4<f32>(position, 1.0);
    out.coordinate = coordinate;
    out.along = along;
    out.world = position.xy;
    // The backdrop never writes depth. Keep its projected XY and W, but
    // don't cut off the floor at the model's near and far planes.
    out.clip.z = 0.5 * out.clip.w;
    return out;
}

// One full-screen triangle and a projected quad under the visible bounds.
// Neither supplies identity or depth. The quad degenerates for an empty view.
@vertex
fn backdrop(@builtin(vertex_index) i: u32) -> VertexOut {
    var out: VertexOut;
    if (i < 3u) {
        let p = array(vec2(-1., -1.), vec2(3., -1.), vec2(-1., 3.))[i];
        out.clip = vec4(p, 0.5, 1.);
        out.coordinate = p.y * 0.5 + 0.5;
        out.along = -1.;
    } else {
        let uv = array(vec2(-1.,-1.),vec2(1.,-1.),vec2(-1.,1.),
                       vec2(-1.,1.),vec2(1.,-1.),vec2(1.,1.))[i-3u];
        let xy = grid.floor.xy + (uv + vec2(0.04,-0.05)) * grid.floor.zw;
        out.clip = grid.view_projection * vec4(xy,grid.bottom,1.);
        out.clip.z = out.clip.w * 0.5;
        out.world = uv;
        out.along = -2.;
    }
    return out;
}

struct FragmentOut {
    @location(0) colour: vec4<f32>,
    @location(1) pick: u32,
    @location(2) face: u32,
};

// What a grid line looks like at one pixel, or the empty space between lines.
fn shade(in: VertexOut) -> vec4<f32> {
    let light = grid.theme > 0.;
    if (in.along < -1.5) {
        let border = 1. - smoothstep(vec2(0.60), vec2(1.), abs(in.world));
        let opacity = select(0.72, 0.33, light) * smoothstep(0.06, 0.4, grid.fade.w);
        return vec4(0.004, 0.008, 0.018, opacity * border.x * border.y);
    }
    if (in.along < 0.) {
        let low = select(vec3(0.018,0.026,0.040), vec3(0.72,0.77,0.83), light);
        let high = select(vec3(0.052,0.069,0.097), vec3(0.93,0.95,0.98), light);
        return vec4(mix(low, high, in.coordinate), 1.);
    }

    // A quarter of a minor step is comfortably inside the rounding of the
    // multiplication that produced the coordinate, and far from the next line.
    let tolerance = grid.minor * 0.25;

    var colour = vec3<f32>(0.22, 0.22, 0.24);
    if (abs(in.coordinate) < tolerance) {
        // An axis. Red along x and green along y, which is the convention a
        // person coming from any other CAD program already has.
        if (in.along > 0.5) {
            colour = vec3<f32>(0.62, 0.20, 0.20);
        } else {
            colour = vec3<f32>(0.20, 0.55, 0.24);
        }
    } else if (abs(round(in.coordinate / grid.major) * grid.major - in.coordinate) < tolerance) {
        colour = vec3<f32>(0.34, 0.34, 0.37);
    }

    // Fade as the floor turns away and near its finite edges.
    let angle = smoothstep(0.06, 0.45, grid.fade.w);
    let radius = length(in.world - grid.fade.xy) / grid.fade.z;
    let distance = 1.0 - smoothstep(0.10, 1.15, radius);
    // Fade out before the edge of the finite patch.
    let edge = max(abs(in.world.x), abs(in.world.y)) / grid.extent;
    let edge_fade = 1.0 - smoothstep(0.68, 1.0, edge);
    if (grid.theme != 0.) {
        let axis = abs(in.coordinate) < tolerance;
        let major = abs(round(in.coordinate / grid.major) * grid.major - in.coordinate) < tolerance;
        let neutral = select(vec3(0.34,0.43,0.56), vec3(0.055,0.105,0.18), light);
        let ink = select(neutral, select(colour, colour * 0.36, light), axis);
        let alpha = select(select(0.103, 0.25, major), 0.52, axis);
        return vec4(ink, alpha * angle * distance * edge_fade);
    }
    return vec4<f32>(colour * (0.50 * angle * distance * edge_fade), 1.0);
}

// The offscreen path, where the backdrop has to say what it is not.
@fragment
fn fragment_main(in: VertexOut) -> FragmentOut {
    var out: FragmentOut;
    out.colour = shade(in);
    // Never a definition. A grid line is a thing to look at and not a thing to
    // choose, so clicking one is clicking the background, and this is where
    // that is true rather than somewhere that could forget it.
    out.pick = 0u;
    // And never a face, for the same reason: there is no surface here to name.
    out.face = 0u;
    return out;
}

// A window's path: colour and nothing else, as in `shader.wgsl`.
@fragment
fn fragment_colour(in: VertexOut) -> @location(0) vec4<f32> {
    return shade(in);
}
