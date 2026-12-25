// SPDX-License-Identifier: MIT
#pragma once

#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <GeomConvert_CurveToAnaCurve.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BezierCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Geom_BezierSurface.hxx>
#include <gp_Pln.hxx>
#include <algorithm>
#include <cmath>
#include <optional>

namespace ferritecad {

// In mm. Corners placed by the sketch solver leave a flat side of a loft
// up to 5e-9 mm out of its plane.
constexpr double FLAT = 1e-7;

// A sampled normal cannot distinguish a plane from a slightly twisted loft.
// Require the whole control net, including poles outside the face trim.
template <class Patch>
std::optional<gp_Pln> spline_plane(const Patch &patch, const BRepAdaptor_Surface &surface) {
  // Use displacements from a pole. A fit to the absolute coordinates can
  // reject a plane after a rigid translation. Take a long baseline and
  // the largest triangle on that baseline to avoid nearly parallel spans.
  const auto origin = patch->Pole(1, 1);
  const auto each = [&](auto visit) {
    for (int u = 1; u <= patch->NbUPoles(); ++u)
      for (int v = 1; v <= patch->NbVPoles(); ++v)
        visit(gp_Vec(origin, patch->Pole(u, v)));
  };
  gp_Vec baseline, area;
  each([&](const gp_Vec &p) {
    if (p.SquareMagnitude() > baseline.SquareMagnitude()) baseline = p;
  });
  each([&](const gp_Vec &p) {
    const auto triangle = baseline.Crossed(p);
    if (triangle.SquareMagnitude() > area.SquareMagnitude()) area = triangle;
  });
  if (area.Magnitude() <= gp::Resolution()) return {};
  gp_Dir normal(area);
  double gap = 0.;
  each([&](const gp_Vec &p) { gap = std::max(gap, std::abs(p.Dot(gp_Vec(normal)))); });
  if (gap > FLAT) return {};

  // The triangle may give either sign. Keep the original UV sense so that the
  // occurrence orientation still gives the outside of the solid.
  gp_Pnt point;
  gp_Vec du, dv;
  surface.D1((surface.FirstUParameter() + surface.LastUParameter()) * .5,
             (surface.FirstVParameter() + surface.LastVParameter()) * .5, point, du, dv);
  const double sense = du.Crossed(dv).Dot(gp_Vec(normal));
  if (sense == 0.) return {};
  if (sense < 0.) normal.Reverse();
  return gp_Pln(origin, normal);
}

inline std::optional<gp_Pln> face_plane(const BRepAdaptor_Surface &surface) {
  switch (surface.GetType()) {
  case GeomAbs_Plane: return surface.Plane();
  case GeomAbs_BSplineSurface: return spline_plane(surface.BSpline(), surface);
  case GeomAbs_BezierSurface: return spline_plane(surface.Bezier(), surface);
  default: return {};
  }
}

// A loft keeps its straight sides as splines, or as one Bezier curve between
// equal sections. The curve stays inside the hull of its poles, so poles on
// one line leave no other shape.
inline std::optional<gp_Ax1> straight_line(const BRepAdaptor_Curve &curve) {
  const auto linear = [](const auto &spline) {
    double deviation;
    return GeomConvert_CurveToAnaCurve::IsLinear(spline->Poles(), FLAT, deviation);
  };
  switch (curve.GetType()) {
  case GeomAbs_Line: return curve.Line().Position();
  case GeomAbs_BSplineCurve:
    if (!linear(curve.BSpline())) return {};
    break;
  case GeomAbs_BezierCurve:
    if (!linear(curve.Bezier())) return {};
    break;
  default: return {};
  }
  const gp_Pnt from = curve.Value(curve.FirstParameter());
  const gp_Vec along(from, curve.Value(curve.LastParameter()));
  if (along.Magnitude() <= gp::Resolution()) return {};
  return gp_Ax1(from, gp_Dir(along));
}
} // namespace ferritecad
