// SPDX-License-Identifier: MIT
//! Properties of the measured geometry, independent of display tessellation.

/// The kernel returns millimetres. Convert once before presenting a result.
#[derive(Debug, Clone, PartialEq)]
pub enum Measurement {
    /// Whole body, including all its solids.
    Body {
        /// Extents along the document X, Y and Z axes.
        dimensions: [f64; 3],
        /// Material volume, excluding cavities.
        volume: f64,
        /// Sum of boundary areas, including inner shells.
        area: f64,
        /// Number of solids in the result.
        solids: u64,
        /// Number of closed inner shells.
        cavities: u64,
        /// Combined volume enclosed by the inner shells.
        cavity_volume: f64,
    },
    /// The bounded portion of the supporting surface.
    Face {
        /// Surface classification of the underlying geometry.
        surface: String,
        /// Area after trimming.
        area: f64,
        /// Radius for a cylinder.
        radius: Option<f64>,
    },
    /// A bounded curve.
    Edge {
        /// Arc length over the edge's parameter interval.
        length: f64,
        /// Radius for a circular arc or full circle.
        radius: Option<f64>,
    },
    /// Position in document coordinates.
    Vertex {
        /// X, Y and Z in that order.
        point: [f64; 3],
    },
}

/// End vertices are session-local. A circle uses its seam twice.
#[derive(Debug, Clone, Copy)]
pub struct AnalyticEdge {
    pub ends: [crate::SubShapeHandle; 2],
    /// Absent for a straight segment.
    pub circle: Option<CircularSpan>,
}

#[derive(Debug, Clone, Copy)]
pub struct CircularSpan {
    pub center: ferritecad_types::Point3,
    pub normal: ferritecad_types::Vec3,
    pub radius: f64,
    /// Positive radians about the normal, including major arcs.
    pub sweep: f64,
}
