// SPDX-License-Identifier: MIT
#pragma once
#include <BRepClass_FaceClassifier.hxx>

namespace grid {
// The same signed lattice address survives a change in the wall outline,
// even if an earlier cell disappears. Reserve four low bits for profile faces.
uint64_t address(int row, int column, unsigned half) {
  return (uint64_t(row + 10000000) << 32) | (uint64_t(column + 10000000) << 5) | (half << 4);
}

struct Layout {
  detail::Frame frame;
  uint32_t sides;
  double radius, area;
  TopoDS_Compound boundary;

  Layout(const TopoDS_Face &f, uint32_t n, double size)
      : frame(f), sides(n) {
    const double pi = std::acos(-1.), r = size / 2.;
    radius = n ? r / std::cos(pi / n) : r;
    area = r * r * (n ? n * std::tan(pi / n) : pi);
    BRep_Builder builder;
    builder.MakeCompound(boundary);
    for (TopExp_Explorer e(f, TopAbs_EDGE); e.More(); e.Next())
      builder.Add(boundary, e.Current());
  }

  TopoDS_Wire opening(const gp_Pnt &center, unsigned half) const {
    if (!sides) {
      const gp_Circ circle(gp_Ax2(center, frame.z, frame.x), radius);
      return BRepBuilderAPI_MakeWire(BRepBuilderAPI_MakeEdge(circle).Edge()).Wire();
    }
    BRepBuilderAPI_MakePolygon polygon;
    const double pi = std::acos(-1.);
    for (unsigned i = 0; i < sides; ++i) {
      const double angle = (sides == 3 ? pi / 2. + pi * half : pi / sides) + 2. * pi * i / sides;
      polygon.Add(center.Translated(gp_Vec(frame.x) * (radius * std::cos(angle)) +
                                    gp_Vec(frame.y) * (radius * std::sin(angle))));
    }
    polygon.Close();
    return polygon.Wire();
  }

  bool fits(const TopoDS_Wire &wire, double margin) const {
    // Compare the filled cell to every trimmed boundary. Testing just the
    // vertices would miss a crossing arc or a screw hole enclosed by a cell.
    const auto disk = BRepBuilderAPI_MakeFace(wire, true).Face();
    BRepExtrema_DistShapeShape distance(disk, boundary);
    if (!distance.IsDone()) throw std::invalid_argument("Cannot measure the grid margin.");
    return distance.Value() > detail::eps && distance.Value() + 1.e-9 >= margin;
  }
};

} // namespace grid
