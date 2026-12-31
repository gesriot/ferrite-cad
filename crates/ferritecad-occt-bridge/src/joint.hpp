// SPDX-License-Identifier: MIT
#pragma once
#include <GC_MakeArcOfCircle.hxx>

namespace joint {
// A rectangular plate end fixes the span, depth and direction of insertion.
struct End {
  gp_Dir normal, along, across;
  gp_Pnt center;
  double span = 0., thickness = 0.;

  explicit End(const TopoDS_Face &face) : normal(lip::outward(face)) {
    gp_XYZ sum(0., 0., 0.);
    int count = 0;
    for (TopExp_Explorer it(face, TopAbs_EDGE); it.More(); it.Next()) {
      BRepAdaptor_Curve c(TopoDS::Edge(it.Current()));
      if (c.GetType() != GeomAbs_Line) throw std::invalid_argument("Choose a straight plate end.");
      const auto a = c.Value(c.FirstParameter()), b = c.Value(c.LastParameter());
      sum += a.XYZ() + b.XYZ();
      const double length = a.Distance(b);
      if (length > span) {
        span = length;
        along = gp_Dir(gp_Vec(a, b));
      }
      ++count;
    }
    if (count != 4 || span <= detail::eps)
      throw std::invalid_argument("Choose a rectangular plate end without openings.");
    center = gp_Pnt(sum / 8.);
    // Fix the sign independently of edge orientation.
    if ((std::abs(along.X()) > 1.e-7 ? along.X() :
         std::abs(along.Y()) > 1.e-7 ? along.Y() : along.Z()) < 0.) along.Reverse();
    across = normal.Crossed(along);
    thickness = measured_area(face) / span;
    if (thickness <= detail::eps || thickness >= span - detail::eps)
      throw std::invalid_argument("Choose an end longer than the plate thickness.");
    for (TopExp_Explorer it(face, TopAbs_VERTEX); it.More(); it.Next()) {
      gp_Vec p(center, BRep_Tool::Pnt(TopoDS::Vertex(it.Current())));
      if (std::abs(std::abs(p.Dot(along)) * 2. - span) > detail::eps ||
          std::abs(std::abs(p.Dot(across)) * 2. - thickness) > detail::eps)
        throw std::invalid_argument("Choose a rectangular plate end.");
    }
  }
};

void profile(detail::Tools &tools, const End &end, uint64_t index, double offset,
             double width, double depth, double radius) {
  const double a = width / 2., s = std::sqrt(2.) * radius;
  const auto pt = [&](double x, double z) {
    return end.center.Translated(gp_Vec(end.along) * (offset + x)
        - gp_Vec(end.across) * (end.thickness / 2.) + gp_Vec(end.normal) * z);
  };
  BRepBuilderAPI_MakeWire wire;
  const auto line = [&](gp_Pnt p, gp_Pnt q) { wire.Add(BRepBuilderAPI_MakeEdge(p, q)); };
  const auto arc = [&](gp_Pnt p, gp_Pnt corner, gp_Pnt q) {
    wire.Add(BRepBuilderAPI_MakeEdge(GC_MakeArcOfCircle(p, corner, q).Value()));
  };
  line(pt(-a, 0.), pt(a, 0.));
  line(pt(a, 0.), pt(a, depth - s));
  if (radius > 0.) arc(pt(a, depth - s), pt(a, depth), pt(a - s, depth));
  line(pt(a - s, depth), pt(-a + s, depth));
  if (radius > 0.) arc(pt(-a + s, depth), pt(-a, depth), pt(-a, depth - s));
  line(pt(-a, depth - s), pt(-a, 0.));
  tools.prism(16 * index, wire.Wire(), gp_Vec(end.across) * end.thickness);
  tools.footprint += width * end.thickness;
  // Each relief adds a semicircle less the triangle inside the rectangle.
  tools.volume += (width * depth + (std::acos(-1.) - 2.) * radius * radius) * end.thickness;
}
} // namespace joint
