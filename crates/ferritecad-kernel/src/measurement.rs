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
        /// Material centroid in the same frame as the dimensions.
        centre: [f64; 3],
        /// Centroidal second moments about X, Y, Z in length to the fifth power.
        moments: [f64; 3],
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

/// An exact shape or part in its world placement, valid only in its owning kernel.
#[derive(Debug, Clone, Copy)]
pub struct LocatedElement {
    pub shape: crate::ShapeHandle,
    pub part: Option<crate::SubShapeHandle>,
    pub world: ferritecad_types::Transform,
}

/// An additional relation between unbounded supports. Directions are the
/// two unit rays of the acute (or right) angle, in world coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Relation {
    ParallelPlanes(f64),
    ParallelLines(f64),
    Axes(f64),
    AxisPlane(f64),
    AxisLine(f64),
    Angle { radians: f64, rays: [[f64; 3]; 2] },
}

/// Minimum distance on the bounded elements. Witnesses follow argument order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Between {
    pub distance: f64,
    pub points: [[f64; 3]; 2],
    pub relation: Option<Relation>,
}

impl Between {
    pub fn delta(&self) -> [f64; 3] {
        std::array::from_fn(|i| self.points[1][i] - self.points[0][i])
    }
}
