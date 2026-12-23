// SPDX-License-Identifier: MIT
#pragma once
#include <BRepMesh_DelaunayBaseMeshAlgo.hxx>
#include <BRepMesh_FaceDiscret.hxx>
#include <BRepMesh_MeshAlgoFactory.hxx>
#include <Geom_BSplineCurve.hxx>
#include <IMeshData_Edge.hxx>
#include <IMeshData_Face.hxx>
#include <IMeshData_PCurve.hxx>
#include <IMeshData_Wire.hxx>

namespace ferritecad {

// For an extrusion the surface is C(u) + v D. In a rectangular UV
// domain with matching samples, adjacent columns are Delaunay neighbours.
// Every triangle between them has exactly the chord error of its rim.
// Interior refinement can instead connect distant parameters across a
// thin triangle. Keep Watson's usual refinement on trimmed faces.
class SplineWall final : public IMeshTools_MeshAlgo {
  Handle(IMeshTools_MeshAlgo) fallback;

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
    const auto basis = face->GetSurface()->BasisCurve();
    const bool cubic = basis->GetType() == GeomAbs_BSplineCurve && basis->Degree() == 3 &&
                       !basis->IsRational();
    if (cubic && face->GetSurface()->GetType() == GeomAbs_SurfaceOfExtrusion &&
        matching_rims(face)) {
      BRepMesh_DelaunayBaseMeshAlgo strip;
      strip.Perform(face, parameters, progress);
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
    if (type == GeomAbs_SurfaceOfExtrusion || type == GeomAbs_SurfaceOfRevolution)
      return new SplineWall(algo);
    return algo;
  }
};
} // namespace ferritecad
