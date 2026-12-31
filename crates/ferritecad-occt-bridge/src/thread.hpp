// SPDX-License-Identifier: MIT
#pragma once
#include <BRepMesh_EdgeDiscret.hxx>
#include <IMeshData_Model.hxx>
#include <IMeshTools_CurveTessellator.hxx>
#include <BRepTools_ReShape.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <Geom_BSplineSurface.hxx>
#include <GC_MakeSegment2d.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Shell.hxx>
#include <gp_Circ.hxx>
#include <complex>
#include <array>
namespace thread_wall {
using Complex = std::complex<double>;
constexpr int degree = 10;
using Curve = std::array<Complex, degree + 1>;
// Taylor series at the midpoint in Bernstein form. Horner multiplication
// by (u - 1/2) raises the degree once per step. With ten spans per turn,
// the omitted term is bounded by (pi/10)^10 / 10! before scaling.
// Reserve the final degree for a linear change in radius on the entry cone.
Curve rotation(double a, double b) {
  Curve c{};
  const Complex slope(0., b - a);
  const auto middle = std::polar(1., (a + b) / 2);
  c[0] = middle;
  for (int n = 1; n < degree; ++n) {
    for (int j = n; j >= 0; --j) {
      const auto lo = j == 0 ? Complex() : c[j - 1];
      c[j] = middle + slope * (lo * double(j) - c[j] * double(n - j)) / (2. * n * (degree - n));
    }
  }
  return c;
}
using Polygon = std::vector<gp_Pnt2d>;
template <typename F> Polygon clip(Polygon poly, F dist) {
  Polygon out;
  if (poly.empty()) return out;
  auto prev = poly.back();
  for (auto pt : poly) {
    const double a = dist(prev), b = dist(pt);
    if ((a < -1e-10 && b > 1e-10) || (a > 1e-10 && b < -1e-10))
      out.emplace_back(prev.XY() + (pt.XY() - prev.XY()) * (a / (a - b)));
    if (b >= -1e-10) out.push_back(pt);
    prev = pt;
  }
  return out;
}
struct SurfaceSet {
  BRepBuilderAPI_Sewing sew{1.e-6};
  NCollection_List<TopoDS_Shape> rims[2];
  std::vector<std::pair<TopoDS_Face, int>> generated;
  void add(const TopoDS_Face &face, int section) {
    sew.Add(face);
    generated.emplace_back(face, section);
  }
};

bool build(SurfaceSet &out, const gp_Ax2 &frame, double size, double radius, double pitch,
           double height, bool inside, bool left, double gap, bool chamfer, bool shoulder,
           FcOcctCancelFn cancel, void *token) {
  const double tau = 2. * std::acos(-1.);
  // A cut cannot put back the stock already removed by a tap drill.
  // Clip the crest at the bore, retaining the 60 degree flanks. Leave
  // a narrow land for a planar runout at an intermediate shoulder.
  const double offset = inside ? gap : -gap;
  const double relief = shoulder ? 1.e-4 : 0.;
  const double root = size / 2. - pitch * std::sqrt(3.) * 5. / 16.;
  const double major = (inside ? size / 2. : std::min(size / 2., radius - relief)) + offset;
  const double minor = (inside ? std::max(root, radius + relief) : root) + offset;
  const double hi = (size / 2. + offset - major) / (pitch * std::sqrt(3.));
  const double lo = (minor - offset - root) / (pitch * std::sqrt(3.));
  const double phase[] = {-hi, 0.125 + hi, 0.4375 - lo, 0.6875 + lo, 1. - hi};
  const double radii[] = {major, major, minor, minor, major};
  const double sign = left ? -1 : 1;

  constexpr int spans = 10;
  NCollection_Array1<double> u(1, spans + 1), v(1, 2);
  NCollection_Array1<int> mu(1, spans + 1), mv(1, 2);
  for (int l = 0; l <= spans; ++l) {
    u(l + 1) = double(l) / spans;
    mu(l + 1) = (l == 0 || l == spans) ? degree + 1 : degree;
  }
  v(1) = 0;
  v(2) = 1;
  mv(1) = mv(2) = 2;
  // u is angular travel in turns, v is the fraction of a meridian
  // section. Axial position and radius are affine, so both end cuts
  // and a 45 degree chamfer are straight lines in parameter space.
  for (int n = -1; n < height / pitch + hi; ++n) {
    if (cancelled(cancel, token)) return false;
    for (int s = 0; s < 4; ++s) {
      auto z = [&](gp_Pnt2d a) {
        return pitch * (n + a.X() + phase[s] + a.Y() * (phase[s + 1] - phase[s]));
      };
      auto r = [&](gp_Pnt2d a) { return radii[s] + a.Y() * (radii[s + 1] - radii[s]); };
      auto cone = [&](gp_Pnt2d a) { return inside ? major - z(a) : minor + z(a); };
      auto poly = clip(clip({{0, 0}, {1, 0}, {1, 1}, {0, 1}}, z),
                       [&](gp_Pnt2d a) { return height - z(a); });
      if (poly.size() < 3) continue;
      for (int lead = 0; lead <= (chamfer ? 1 : 0); ++lead) {
        auto shape = chamfer ? clip(poly,
                                    [&](gp_Pnt2d a) {
                                      return (cone(a) - r(a)) * (inside ? -1 : 1) * (lead ? -1 : 1);
                                    })
                             : poly;
        if (shape.size() < 3) continue;
        NCollection_Array2<gp_Pnt> poles(1, degree * spans + 1, 1, 2);
        for (int l = 0; l < spans; ++l) {
          const auto c = rotation(sign * tau * u(l + 1), sign * tau * u(l + 2));
          for (int row = 0; row < 2; ++row) {
            const auto rho = [&](double t) {
              const gp_Pnt2d a(t, row);
              return lead ? cone(a) : r(a);
            };
            const double a = rho(u(l + 1)), b = rho(u(l + 2));
            for (int j = 0; j <= degree; ++j) {
              const auto xy =
                  (c[j] * double(degree - j) * a + (j ? c[j - 1] : Complex()) * double(j) * b) /
                  double(degree);
              const auto h = z({(l + double(j) / degree) / spans, double(row)});
              poles(l * degree + j + 1, row + 1) = frame.Location().Translated(
                  gp_Vec(frame.XDirection()) * xy.real() + gp_Vec(frame.YDirection()) * xy.imag() +
                  gp_Vec(frame.Direction()) * h);
            }
          }
        }
        Handle(Geom_BSplineSurface) wall = new Geom_BSplineSurface(poles, u, v, mu, mv, degree, 1);
        BRepBuilderAPI_MakeWire wire;
        auto prev = shape.back();
        for (auto pt : shape) {
          Handle(Geom2d_Curve) segment = GC_MakeSegment2d(prev, pt).Value();
          auto edge = BRepBuilderAPI_MakeEdge(segment, wall).Edge();
          if (!BRepLib::BuildCurves3d(edge, 1e-9, GeomAbs_C2, 14, 96))
            throw std::runtime_error("Could not trace the helical thread boundary.");
          if (std::abs(z(prev)) + std::abs(z(pt)) < 1e-7) out.rims[0].Append(edge);
          if (std::abs(height - z(prev)) + std::abs(height - z(pt)) < 1e-7)
            out.rims[1].Append(edge);
          wire.Add(edge);
          prev = pt;
        }
        auto face = BRepBuilderAPI_MakeFace(wall, wire.Wire(), true).Face();
        out.add(face, lead ? 4 : s);
      }
    }
  }
  return true;
}

bool owns(const TopoDS_Shape &owner, const TopoDS_Shape &piece) {
  for (TopExp_Explorer it(owner, piece.ShapeType()); it.More(); it.Next())
    if (it.Current().IsSame(piece)) return true;
  return false;
}

struct Cylinder {
  gp_Ax2 frame;
  double radius, length;
  bool inside;
  TopoDS_Edge rims[2];

  bool read(const TopoDS_Face &face, bool reverse) {
    BRepAdaptor_Surface surface(face);
    if (surface.GetType() != GeomAbs_Cylinder ||
        surface.LastUParameter() - surface.FirstUParameter() < 2. * std::acos(-1.) - 1.e-7)
      return false;
    const auto c = surface.Cylinder();
    auto axis = c.Axis().Direction();
    radius = c.Radius();
    inside = (face.Orientation() == TopAbs_REVERSED) == c.Direct();
    length = surface.LastVParameter() - surface.FirstVParameter();
    if (!(length > 1.e-7 && std::isfinite(length))) return false;
    // Choose the same end for coaxial shafts and bores even if their
    // supporting surfaces were generated in opposite directions.
    int dominant = 1;
    for (int i = 2; i <= 3; ++i)
      if (std::abs(axis.Coord(i)) > std::abs(axis.Coord(dominant))) dominant = i;
    const bool high = (axis.Coord(dominant) > 0.) != reverse;
    const auto start = c.Location().Translated(
        gp_Vec(axis) * (high ? surface.LastVParameter() : surface.FirstVParameter()));
    if (high) axis.Reverse();
    frame = gp_Ax2(start, axis);
    for (TopExp_Explorer it(face, TopAbs_EDGE); it.More(); it.Next()) {
      const auto edge = TopoDS::Edge(it.Current());
      if (BRep_Tool::IsClosed(edge, face)) continue;
      const BRepAdaptor_Curve curve(edge);
      if (curve.GetType() != GeomAbs_Circle || !curve.IsClosed()) return false;
      const auto center = curve.Circle().Location();
      const int i = center.Distance(start) < 1.e-6 ? 0 : 1;
      if (!rims[i].IsNull() ||
          center.Distance(start.Translated(gp_Vec(axis) * (i * length))) > 1.e-6)
        return false;
      rims[i] = edge;
    }
    return !rims[0].IsNull() && !rims[1].IsNull();
  }
};

// The replacement rim may be the outside of an end cap, or one of
// several holes in the same plane. Keep all other wires on that plane.
TopoDS_Face end_face(const TopoDS_Face &face, const TopoDS_Edge &edge, const TopoDS_Wire &rim) {
  const auto plane = BRepAdaptor_Surface(face).Plane();
  const auto outer = BRepTools::OuterWire(face);
  const bool replace_outer = owns(outer, edge);
  const auto boundary = replace_outer ? rim : outer;
  for (int trial = 0; trial < 2; ++trial) {
    BRepBuilderAPI_MakeFace make(plane, boundary, true);
    for (TopExp_Explorer it(face, TopAbs_WIRE); it.More(); it.Next()) {
      const auto wire = TopoDS::Wire(it.Current());
      if (wire.IsSame(outer)) continue;
      if (owns(wire, edge))
        make.Add(trial ? TopoDS::Wire(rim.Reversed()) : rim);
      else
        make.Add(face.Orientation() == TopAbs_REVERSED ? TopoDS::Wire(wire.Reversed()) : wire);
    }
    if (make.IsDone() && BRepCheck_Analyzer(make.Face()).IsValid()) return make.Face();
  }
  throw std::runtime_error("The thread crosses another boundary on the end face.");
}

TopoDS_Face shoulder(const gp_Ax2 &frame, const TopoDS_Wire &a, const TopoDS_Wire &b) {
  for (int trial = 0; trial < 2; ++trial) {
    BRepBuilderAPI_MakeFace cap(gp_Pln(gp_Ax3(frame)), a, true);
    cap.Add(trial ? TopoDS::Wire(b.Reversed()) : b);
    if (cap.IsDone() && BRepCheck_Analyzer(cap.Face()).IsValid()) return cap.Face();
  }
  throw std::runtime_error("Could not close the end of the thread.");
}

// At a partial thread's shoulder the circular stock and the helical profile
// can be just 0.0001 mm apart. Their independent chord approximations can
// cross. Refine the shared edges before either adjacent face is meshed.
class ShoulderEdges final : public BRepMesh_EdgeDiscret {
  static bool on_thread(const IMeshData::IEdgeHandle &edge) {
    for (int i = 0; i < edge->PCurvesNb(); ++i) {
      const auto &wall = edge->GetPCurve(i)->GetFace()->GetSurface();
      if (wall->GetType() == GeomAbs_BSplineSurface && wall->UDegree() == degree &&
          wall->VDegree() == 1) return true;
    }
    return false;
  }

  static void refine(const IMeshData::IFaceHandle &face, const IMeshTools_Parameters &params) {
    if (face->WiresNb() != 2 || face->GetSurface()->GetType() != GeomAbs_Plane) return;
    const auto &a = face->GetWire(0), &b = face->GetWire(1);
    const auto &round = a->EdgesNb() == 1 ? a : b;
    const auto &profile = a->EdgesNb() == 1 ? b : a;
    if (round->EdgesNb() != 1 || profile->EdgesNb() < 4 || !on_thread(profile->GetEdge(0)))
      return;
    const BRepAdaptor_Curve rim(round->GetEdge(0)->GetEdge());
    if (rim.GetType() != GeomAbs_Circle) return;
    const auto circle = rim.Circle();
    // The extrema of each linear flank occur at its ends. Use the actual
    // clearance so larger allowances and finer requests keep their samples.
    double gap = std::numeric_limits<double>::max();
    for (int j = 0; j < profile->EdgesNb(); ++j) {
      const auto &curve = profile->GetEdge(j)->GetCurve();
      if (curve->ParametersNb() < 2) return;
      for (int k : {0, curve->ParametersNb() - 1}) {
        const double radius = circle.Location().Distance(curve->GetPoint(k));
        gap = std::min(gap, std::abs(radius - circle.Radius()));
      }
    }
    if (gap <= Precision::Confusion()) return;
    const double limit = 0.4 * gap;  // less than half the gap on each side
    for (const auto &wire : {a, b}) {
      for (int j = 0; j < wire->EdgesNb(); ++j) {
        const auto &edge = wire->GetEdge(j);
        if (edge->GetDeflection() <= limit) continue;
        edge->SetDeflection(limit);
        edge->Clear(false);
        Tessellate3d(edge, CreateEdgeTessellator(edge, params), true);
        Tessellate2d(edge, true);
      }
    }
  }

  bool performInternal(const Handle(IMeshData_Model) &model,
                       const IMeshTools_Parameters &params,
                       const Message_ProgressRange &range) override {
    if (!BRepMesh_EdgeDiscret::performInternal(model, params, range)) return false;
    for (int i = 0; i < model->FacesNb(); ++i) {
      if (!range.More()) return false;
      refine(model->GetFace(i), params);
    }
    return true;
  }
};
} // namespace thread_wall
