// SPDX-License-Identifier: MIT
#pragma once
#include <BRepMesh_ShapeTool.hxx>

namespace {
// Use closed-form extrema or points on the body for display sizing.
// A padded box could push a small part past the threshold. Leave the
// full search on splines and trimmed faces to the measurement worker.
Bnd_Box view_bounds(const TopoDS_Shape &body) {
  Bnd_Box bounds;
  for (TopExp_Explorer it(body, TopAbs_FACE); it.More(); it.Next()) {
    const auto &face = TopoDS::Face(it.Current());
    const BRepAdaptor_Surface surface(face);
    const auto type = surface.GetType();
    if ((type == GeomAbs_Sphere || type == GeomAbs_Torus) && covers_parameter_rectangle(face)) {
      BndLib_AddSurface::AddOptimal(surface, 0., bounds);
      continue;
    }
    for (TopExp_Explorer edges(face, TopAbs_EDGE); edges.More(); edges.Next()) {
      const auto &edge = TopoDS::Edge(edges.Current());
      if (BRep_Tool::Degenerated(edge) || !BRep_Tool::IsGeometric(edge)) continue;
      const BRepAdaptor_Curve curve(edge);
      if (curve.GetType() == GeomAbs_Line || curve.GetType() == GeomAbs_Circle) {
        BndLib_Add3dCurve::AddOptimal(curve, 0., bounds);
      } else {
        const double a = curve.FirstParameter(), b = curve.LastParameter();
        for (int i = 0; i <= 8; ++i) bounds.Add(curve.Value(a + (b - a) * i / 8.));
      }
    }
  }
  bounds.SetGap(0.);
  return bounds;
}

// A full sphere or ring torus has no neighbour to match along a trim.
// Share the seam nodes and the two poles, and let the ordinary packer
// resolve edge and vertex names from polygons on the triangulation.
bool round_view(const TopoDS_Shape &body, double linear, double angle,
                FcOcctCancelFn cancel, void *token) {
  TopExp_Explorer faces(body, TopAbs_FACE);
  if (!faces.More()) return false;
  const auto face = TopoDS::Face(faces.Current());
  faces.Next();
  if (faces.More()) return false;
  const BRepAdaptor_Surface surface(face);
  const bool sphere = surface.GetType() == GeomAbs_Sphere;
  if (!sphere && surface.GetType() != GeomAbs_Torus) return false;
  if (!covers_parameter_rectangle(face)) return false;
  const double pi = std::acos(-1.);
  const double u0 = surface.FirstUParameter(), v0 = surface.FirstVParameter();
  const double du = surface.LastUParameter() - u0;
  const double dv = surface.LastVParameter() - v0;
  if (std::abs(du - 2. * pi) > Precision::Angular() ||
      std::abs(dv - (sphere ? pi : 2. * pi)) > Precision::Angular()) return false;
  const double r = sphere ? surface.Sphere().Radius() : surface.Torus().MinorRadius();
  const double major = sphere ? 0. : surface.Torus().MajorRadius();
  if (!sphere && major <= r) return false;
  for (TopExp_Explorer it(face, TopAbs_EDGE); it.More(); it.Next()) {
    const auto &edge = TopoDS::Edge(it.Current());
    if (!BRep_Tool::Degenerated(edge) && !BRepTools::IsReallyClosed(edge, face)) return false;
  }

  // First interpolate along the meridian, then around the axis. Each
  // step costs at most radius * step^2 / 8 in sagitta. The two ring
  // chords have the same direction, so the four corners are coplanar
  // and either diagonal covers the same ruled patch. Leave room for f32.
  const auto steps = [&](double span, double radius) {
    return std::ceil(span / std::min(angle / 2., std::sqrt(3.8 * linear / radius)));
  };
  const double columns = steps(du, major + r), rows = steps(dv, r);
  if (!(columns >= 3 && rows >= 3 && columns * rows <= 1000000)) return false;
  const int nu = static_cast<int>(columns), nv = static_cast<int>(rows);
  const int rings = sphere ? nv - 1 : nv;
  const int count = nu * rings;
  Handle(Poly_Triangulation) mesh = new Poly_Triangulation(count + (sphere ? 2 : 0),
                                                          2 * count, false);
  const auto node = [&](int i, int j) {
    if (sphere && j == 0) return count + 1;
    if (sphere && j == nv) return count + 2;
    return 1 + (sphere ? j - 1 : j % nv) * nu + i % nu;
  };
  int triangle = 0;
  for (int j = 0; j <= nv; ++j) {
    if (cancelled(cancel, token)) return false;
    for (int i = 0; i < nu; ++i) {
      const int a = node(i, j);
      if (sphere ? (i == 0 || (j > 0 && j < nv)) : j < nv)
        mesh->SetNode(a, surface.Value(u0 + du * i / nu, v0 + dv * j / nv));
      if (j == nv) continue;
      const int b = node(i + 1, j), c = node(i + 1, j + 1), d = node(i, j + 1);
      if (a != b) mesh->SetTriangle(++triangle, Poly_Triangle(a, b, c));
      if (c != d) mesh->SetTriangle(++triangle, Poly_Triangle(a, c, d));
    }
  }
  mesh->Deflection(linear);
  BRepMesh_ShapeTool::AddInFace(face, mesh);
  TopTools_IndexedMapOfShape edges;
  TopExp::MapShapes(face, TopAbs_EDGE, edges);
  for (int k = 1; k <= edges.Extent(); ++k) {
    const auto edge = TopoDS::Edge(edges(k).Oriented(TopAbs_FORWARD));
    double first, last;
    const auto curve = BRep_Tool::CurveOnSurface(edge, face, first, last);
    const auto p = curve->Value(first), q = curve->Value(last);
    const bool along_u = std::abs(q.X() - p.X()) > std::abs(q.Y() - p.Y());
    const bool reverse = along_u ? q.X() < p.X() : q.Y() < p.Y();
    const bool pole = BRep_Tool::Degenerated(edge);
    const int n = pole ? 1 : (along_u ? nu : nv);
    Handle(Poly_PolygonOnTriangulation) line = new Poly_PolygonOnTriangulation(n + 1, true);
    for (int i = 0; i <= n; ++i) {
      const int s = reverse ? n - i : i;
      const int j = pole && p.Y() > v0 + dv / 2. ? nv : 0;
      line->SetNode(i + 1, along_u ? node(s, j) : node(0, s));
      line->SetParameter(i + 1, first + (last - first) * i / n);
    }
    if (pole) BRepMesh_ShapeTool::UpdateEdge(edge, line, mesh, face.Location());
    else BRepMesh_ShapeTool::UpdateEdge(edge, line, line, mesh, face.Location());
  }
  return true;
}
}  // namespace
