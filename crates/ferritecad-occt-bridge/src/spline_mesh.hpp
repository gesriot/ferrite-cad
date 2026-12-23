// SPDX-License-Identifier: MIT
#pragma once
#include <BRepMesh_DelaunayBaseMeshAlgo.hxx>
#include <BRepMesh_FaceDiscret.hxx>
#include <BRepMesh_MeshAlgoFactory.hxx>
#include <BRepMesh_Vertex.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Bnd_Box2d.hxx>
#include <algorithm>
#include <IMeshData_Edge.hxx>
#include <IMeshData_Face.hxx>
#include <IMeshData_PCurve.hxx>
#include <IMeshData_Wire.hxx>

namespace ferritecad {

// For S(u,v) = C(u) + v D only the span in u contributes chord
// error. In a trimmed domain an ordinary empty circumcircle can span
// many rim intervals next to a hole or a sloping edge. Make travel
// along a generator cheap compared with crossing a rim interval.
// Change only the Delaunay metric. Keep shared boundary samples and
// return the original surface coordinates to the triangulation.
class WallStrips final : public BRepMesh_DelaunayBaseMeshAlgo {
  double u_scale = 1., v_scale = 1.;

  int addNodeToStructure(const gp_Pnt2d &p, int location, BRepMesh_DegreeOfFreedom freedom,
                         bool force) override {
    return BRepMesh_DelaunayBaseMeshAlgo::addNodeToStructure(
        gp_Pnt2d(p.X() * u_scale, p.Y() * v_scale), location, freedom, force);
  }

  gp_Pnt2d getNodePoint2d(const BRepMesh_Vertex &node) const override {
    return gp_Pnt2d(node.Coord().X() / u_scale, node.Coord().Y() / v_scale);
  }

public:
  WallStrips(const IMeshData::IFaceHandle &face, bool along_v) {
    Bnd_Box2d bounds;
    double samples = 0.;
    for (int w = 0; w < face->WiresNb(); ++w) {
      const auto &wire = face->GetWire(w);
      for (int i = 0; i < wire->EdgesNb(); ++i) {
        const auto &curve = wire->GetEdge(i)->GetPCurve(face.get(), wire->GetEdgeOrientation(i));
        if (curve.IsNull()) continue;
        samples += curve->ParametersNb();
        for (int j = 0; j < curve->ParametersNb(); ++j) bounds.Add(curve->GetPoint(j));
      }
    }
    if (bounds.IsVoid()) return;
    double x, y, right, top;
    bounds.Get(x, y, right, top);
    const double width = right - x, height = top - y;
    // Give each average sample interval at least one full generator
    // length. Never contract a parameter and merge distinct vertices.
    if (along_v && height > 0.) v_scale = std::max(1., samples * width / height);
    if (!along_v && width > 0.) u_scale = std::max(1., samples * height / width);
  }
};

class SplineWall final : public IMeshTools_MeshAlgo {
  Handle(IMeshTools_MeshAlgo) fallback;

  // A straight section parallel to the fixed binormal produces a
  // translated pair of spline rows. Degree one alone also matches
  // twisted ruled surfaces, where a boundary strip would be unsafe.
  static bool translated_rows(const BRepAdaptor_Surface &surface) {
    if (surface.NbUPoles() != 2 || surface.VDegree() < 3 || surface.NbVKnots() < 3 ||
        surface.IsURational() || surface.IsVRational()) return false;
    const auto patch = surface.BSpline();
    const gp_Vec shift(patch->Pole(1, 1), patch->Pole(2, 1));
    for (int j = 2; j <= patch->NbVPoles(); ++j) {
      const gp_Vec delta(patch->Pole(1, j), patch->Pole(2, j));
      if ((delta - shift).Magnitude() > Precision::Confusion()) return false;
    }
    return true;
  }

  static bool matching_rims(const IMeshData::IFaceHandle &face) {
    if (face->WiresNb() != 1 || face->GetWire(0)->EdgesNb() != 4) return false;
    const auto &wire = face->GetWire(0);
    IMeshData::IPCurveHandle rim;
    int count = 0;
    for (int i = 0; i < 4; ++i) {
      const auto &curve = wire->GetEdge(i)->GetPCurve(face.get(), wire->GetEdgeOrientation(i));
      if (curve.IsNull()) return false;
      const int n = curve->ParametersNb();
      if (n < 2) return false;
      const gp_Pnt2d first = curve->GetPoint(0);
      const gp_Pnt2d last = curve->GetPoint(n - 1);
      if (first.X() == last.X() && n == 2) continue;
      ++count;
      if (!rim.IsNull() && n != rim->ParametersNb()) return false;
      for (int j = 0; j < n; ++j) {
        const auto &p = curve->GetPoint(j);
        if (p.Y() != first.Y()) return false;
        if (!rim.IsNull()) {
          const bool reverse = first.X() != rim->GetPoint(0).X();
          if (p.X() != rim->GetPoint(reverse ? n - 1 - j : j).X()) return false;
        }
      }
      rim = curve;
    }
    return count == 2;
  }

public:
  explicit SplineWall(const Handle(IMeshTools_MeshAlgo) &algo) : fallback(algo) {}

  void Perform(const IMeshData::IFaceHandle &face, const IMeshTools_Parameters &parameters,
               const Message_ProgressRange &progress) override {
    if (face->GetSurface()->GetType() == GeomAbs_BSplineSurface) {
      if (translated_rows(*face->GetSurface())) {
        WallStrips strip(face, true);
        strip.Perform(face, parameters, progress);
      } else {
        fallback->Perform(face, parameters, progress);
      }
      return;
    }
    const auto basis = face->GetSurface()->BasisCurve();
    const bool cubic = basis->GetType() == GeomAbs_BSplineCurve && basis->Degree() == 3 &&
                       !basis->IsRational();
    if (cubic && face->GetSurface()->GetType() == GeomAbs_SurfaceOfExtrusion) {
      if (matching_rims(face)) {
        BRepMesh_DelaunayBaseMeshAlgo strip;
        strip.Perform(face, parameters, progress);
      } else {
        WallStrips strip(face, false);
        strip.Perform(face, parameters, progress);
      }
    } else {
      // Watson tests a finite set of points. Leave room for the peak
      // between samples on a doubly curved wall. The quarter-turn fixture
      // needs this margin even at 0.0002 mm. Keep edge sampling unchanged.
      if (cubic) face->SetDeflection(face->GetDeflection() * 0.7);
      fallback->Perform(face, parameters, progress);
    }
  }
};

class SplineMeshFactory final : public BRepMesh_MeshAlgoFactory {
public:
  Handle(IMeshTools_MeshAlgo) GetAlgo(GeomAbs_SurfaceType type,
                                      const IMeshTools_Parameters &parameters) const override {
    auto algo = BRepMesh_MeshAlgoFactory::GetAlgo(type, parameters);
    if (type == GeomAbs_SurfaceOfExtrusion || type == GeomAbs_SurfaceOfRevolution ||
        type == GeomAbs_BSplineSurface)
      return new SplineWall(algo);
    return algo;
  }
};
} // namespace ferritecad
