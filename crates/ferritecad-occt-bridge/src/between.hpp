// SPDX-License-Identifier: MIT
// Support geometry is independent of which minimum the bounded search finds.
namespace {
struct Support {
  enum Kind { Other, Line, Plane, Axis } kind = Other;
  gp_Ax1 axis;
};

Support support_of(const TopoDS_Shape &s) {
  if (s.ShapeType() == TopAbs_FACE) {
    const BRepAdaptor_Surface surface(TopoDS::Face(s));
    if (surface.GetType() == GeomAbs_Plane) return {Support::Plane, surface.Plane().Axis()};
    if (surface.GetType() == GeomAbs_Cylinder) return {Support::Axis, surface.Cylinder().Axis()};
  } else if (s.ShapeType() == TopAbs_EDGE && !BRep_Tool::Degenerated(TopoDS::Edge(s))) {
    const BRepAdaptor_Curve curve(TopoDS::Edge(s));
    if (curve.GetType() == GeomAbs_Line) return {Support::Line, curve.Line().Position()};
    if (curve.GetType() == GeomAbs_Circle) return {Support::Axis, curve.Circle().Axis()};
  }
  return {};
}

void relation_of(const Support &a, const Support &b, FcOcctBetween &out) {
  if (a.kind == Support::Other || b.kind == Support::Other) return;
  gp_Dir u = a.axis.Direction(), v = b.axis.Direction();
  if (a.kind == Support::Axis || b.kind == Support::Axis) {
    if (a.kind == b.kind) {
      out.relation = FC_OCCT_AXES;
      out.value = gp_Lin(a.axis).Distance(gp_Lin(b.axis));
    }
    return;
  }
  if (a.kind == b.kind) {
    if (u.IsParallel(v, 1.e-12)) {
      if (a.kind == Support::Plane) {
        out.relation = FC_OCCT_PLANES;
        out.value = gp_Pln(a.axis.Location(), u).Distance(b.axis.Location());
      } else {
        out.relation = FC_OCCT_LINES;
        out.value = gp_Lin(a.axis).Distance(b.axis.Location());
      }
      return;
    }
  } else {
    // Compare the line to its projection. At a right angle any tangent works.
    if (a.kind == Support::Plane) std::swap(u, v);
    const gp_Vec projected = gp_Vec(v).Crossed(gp_Vec(u).Crossed(gp_Vec(v)));
    v = projected.Magnitude() > 1.e-12 ? gp_Dir(projected) : gp_Ax2(gp::Origin(), v).XDirection();
  }
  if (u.Dot(v) < 0) v.Reverse();
  out.relation = FC_OCCT_ANGLE;
  out.value = std::atan2(gp_Vec(u).Crossed(gp_Vec(v)).Magnitude(), u.Dot(v));
  u.Coord(out.rays[0][0], out.rays[0][1], out.rays[0][2]);
  v.Coord(out.rays[1][0], out.rays[1][1], out.rays[1][2]);
}

// Keep solids intact for the containment test, including their inner shells.
// A compound may also contain isolated faces, curves or points.
void components(const TopoDS_Shape &shape, std::vector<TopoDS_Shape> &parts) {
  if (shape.ShapeType() == TopAbs_COMPOUND || shape.ShapeType() == TopAbs_COMPSOLID) {
    for (TopoDS_Iterator it(shape); it.More(); it.Next()) components(it.Value(), parts);
  } else {
    parts.push_back(shape);
  }
}
} // namespace

namespace {
// A point on each trimmed face attaining the plane separation certifies a
// global minimum. Try one vertex from each side before comparing every pair
// of boundaries. A vertex opposite a hole cannot certify this bound.
bool plane_witness(const TopoDS_Shape &a, const TopoDS_Shape &b, int first,
                   const Handle(CancelIndicator) &indicator, FcOcctBetween &out) {
  TopExp_Explorer vertex(a, TopAbs_VERTEX);
  if (!vertex.More()) return false;
  BRepExtrema_DistShapeShape trial;
  trial.SetDeflection(1.e-9);
  trial.LoadS1(vertex.Current());
  trial.LoadS2(b);
  if (!trial.Perform(indicator->Start()) || !trial.NbSolution()) return false;
  const auto &p = trial.PointOnShape1(1);
  const auto &q = trial.PointOnShape2(1);
  if (std::abs(p.Distance(q) - out.value) > 1.e-9) return false;
  out.distance = p.Distance(q);
  auto &from = out.points[first];
  auto &to = out.points[1 - first];
  p.Coord(from[0], from[1], from[2]);
  q.Coord(to[0], to[1], to[2]);
  return true;
}
} // namespace
