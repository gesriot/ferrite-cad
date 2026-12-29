// SPDX-License-Identifier: MIT
// Support geometry is independent of which minimum the bounded search finds.
namespace {
// The axis starts at a point of the element or beside it. A direction that is
// off by a rounding residue would move a remote starting point aside.
struct Support {
  enum Kind { Other, Line, Plane, Axis } kind = Other;
  gp_Ax1 axis;
};

Support support_of(const TopoDS_Shape &s) {
  if (s.ShapeType() == TopAbs_FACE) {
    const BRepAdaptor_Surface surface(TopoDS::Face(s));
    const gp_Pnt middle =
        surface.Value((surface.FirstUParameter() + surface.LastUParameter()) * .5,
                      (surface.FirstVParameter() + surface.LastVParameter()) * .5);
    if (const auto plane = ferritecad::face_plane(surface)) {
      const gp_Dir n = plane->Axis().Direction();
      const double off = gp_Vec(plane->Location(), middle).Dot(gp_Vec(n));
      return {Support::Plane, gp_Ax1(middle.Translated(gp_Vec(n) * -off), n)};
    }
    if (surface.GetType() == GeomAbs_Cylinder) {
      const gp_Lin axis(surface.Cylinder().Axis());
      return {Support::Axis,
              gp_Ax1(ElCLib::Value(ElCLib::Parameter(axis, middle), axis), axis.Direction())};
    }
  } else if (s.ShapeType() == TopAbs_EDGE && !BRep_Tool::Degenerated(TopoDS::Edge(s))) {
    const BRepAdaptor_Curve curve(TopoDS::Edge(s));
    if (curve.GetType() == GeomAbs_Circle) return {Support::Axis, curve.Circle().Axis()};
    if (auto line = ferritecad::straight_line(curve)) {
      line->SetLocation(curve.Value(curve.FirstParameter()));
      return {Support::Line, *line};
    }
  }
  return {};
}

void relation_of(const Support &a, const Support &b, double extent, FcOcctBetween &out) {
  gp_Dir u = a.axis.Direction(), v = b.axis.Direction();
  // The solver and a chain of placements leave a residue in directions meant
  // to be equal. If it moves nothing across both elements, they are parallel.
  // Otherwise a wall would read as an angle of zero, and two parallel axes
  // would seem to meet far away.
  const double tilt =
      std::atan2(gp_Vec(u).Crossed(gp_Vec(v)).Magnitude(), std::abs(u.Dot(v)));
  const bool parallel = tilt * extent <= ferritecad::FLAT;
  const gp_Lin first(a.axis), second(b.axis);
  if (a.kind == Support::Axis || b.kind == Support::Axis) {
    if (a.kind == b.kind) {
      out.relation = FC_OCCT_AXES;
      out.value = parallel ? first.Distance(second.Location()) : first.Distance(second);
    } else {
      const auto &axis = a.kind == Support::Axis ? a.axis : b.axis;
      const auto &other = a.kind == Support::Axis ? b : a;
      if (other.kind == Support::Line && parallel) {
        out.relation = FC_OCCT_AXIS_LINE;
        out.value = gp_Lin(other.axis).Distance(axis.Location());
      } else if (other.kind == Support::Plane &&
                 std::abs(u.Dot(v)) * extent <= ferritecad::FLAT) {
        // The dot product with the plane normal is the drift per unit length.
        out.relation = FC_OCCT_AXIS_PLANE;
        out.value = gp_Pln(other.axis.Location(), other.axis.Direction()).Distance(axis.Location());
      }
    }
    return;
  }
  if (a.kind == b.kind) {
    if (parallel) {
      if (a.kind == Support::Plane) {
        out.relation = FC_OCCT_PLANES;
        out.value = gp_Pln(first.Location(), u).Distance(second.Location());
      } else {
        out.relation = FC_OCCT_LINES;
        out.value = first.Distance(second.Location());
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
  if (std::abs(p.Distance(q) - out.value) > ferritecad::FLAT) return false;
  out.distance = p.Distance(q);
  auto &from = out.points[first];
  auto &to = out.points[1 - first];
  p.Coord(from[0], from[1], from[2]);
  q.Coord(to[0], to[1], to[2]);
  return true;
}
} // namespace
