// SPDX-License-Identifier: MIT
#pragma once
#include <BRepMesh_DataStructureOfDelaun.hxx>
#include <BRepMesh_DelaunayBaseMeshAlgo.hxx>
#include <BRepMesh_FaceDiscret.hxx>
#include <BRepMesh_MeshAlgoFactory.hxx>
#include <BRepMesh_Vertex.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Bnd_Box2d.hxx>
#include <algorithm>
#include <vector>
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
  const int across;
  double u_scale = 1., v_scale = 1.;

  int addNodeToStructure(const gp_Pnt2d &p, int location, BRepMesh_DegreeOfFreedom freedom,
                         bool force) override {
    return BRepMesh_DelaunayBaseMeshAlgo::addNodeToStructure(
        gp_Pnt2d(p.X() * u_scale, p.Y() * v_scale), location, freedom, force);
  }

  gp_Pnt2d getNodePoint2d(const BRepMesh_Vertex &node) const override {
    return gp_Pnt2d(node.Coord().X() / u_scale, node.Coord().Y() / v_scale);
  }

  // Delaunay skips a boundary edge with a vertex in every empty circle.
  // OCCT then cuts out the polygon around that edge and refills it by
  // distance, which left triangles across many rim intervals beside a
  // slot. A chord from a to b misses the wall at x by about (x-a)(b-x).
  // Keep the diagonal with the smaller miss where the two cross. Every
  // swap brings the mesh closer to the wall, so the loop ends.
  void postProcessMesh(BRepMesh_Delaun &, const Message_ProgressRange &) override {
    const auto &mesh = getStructure();
    std::vector<int> links;
    for (IMeshData::IteratorOfMapOfInteger it(mesh->LinksOfDomain()); it.More(); it.Next())
      links.push_back(it.Key());
    while (!links.empty()) {
      const int link = links.back();
      links.pop_back();
      const BRepMesh_Edge shared = mesh->GetLink(link);
      const auto &pair = mesh->ElementsConnectedTo(link);
      if (shared.Movability() != BRepMesh_Free || pair.Extent() != 2) continue;
      const int sides[2] = {pair.FirstIndex(), pair.LastIndex()};
      // Read each triangle counterclockwise from its shared edge.
      int edges[2][3], apex[2];
      bool forward[2][3];
      gp_XY start[2], tip[2];
      for (int s = 0; s < 2; ++s) {
        const BRepMesh_Triangle &t = mesh->GetElement(sides[s]);
        int first = 0;
        while (t.myEdges[first] != link) ++first;
        for (int i = 0; i < 3; ++i) {
          edges[s][i] = t.myEdges[(first + i) % 3];
          forward[s][i] = t.myOrientations[(first + i) % 3];
        }
        const BRepMesh_Edge &last = mesh->GetLink(edges[s][2]);
        apex[s] = forward[s][2] ? last.FirstNode() : last.LastNode();
        tip[s] = mesh->GetNode(apex[s]).Coord();
        start[s] = mesh->GetNode(forward[s][0] ? shared.FirstNode() : shared.LastNode()).Coord();
      }
      // Swap only in a strictly convex quadrilateral.
      const gp_XY diagonal = start[1] - start[0], other = tip[1] - tip[0];
      const double left = diagonal ^ (tip[0] - start[0]), right = (tip[1] - start[0]) ^ diagonal;
      const double least = 1e-9 * (left + right);
      if (std::min({left, right, other ^ (start[1] - tip[0]), (start[0] - tip[0]) ^ other}) <= least)
        continue;
      const double x = (tip[0] + other * (left / (left + right))).Coord(across);
      const double miss = (x - start[0].Coord(across)) * (start[1].Coord(across) - x);
      if ((x - tip[0].Coord(across)) * (tip[1].Coord(across) - x) >= miss * (1. - 1e-9)) continue;
      for (const int side : sides) mesh->RemoveElement(side);
      if (!mesh->SubstituteLink(link, BRepMesh_Edge(apex[1], apex[0], BRepMesh_Free)))
        throw Standard_Failure("the other diagonal of a wall strip already exists");
      for (int s = 0; s < 2; ++s) {
        const int next = edges[1 - s][1], last = edges[s][2];
        const int triangle[3] = {next, link, last};
        const bool turned[3] = {forward[1 - s][1], s == 0, forward[s][2]};
        mesh->AddElement(BRepMesh_Triangle(triangle, turned, BRepMesh_Free));
        links.push_back(next);
        links.push_back(last);
      }
    }
  }

public:
  WallStrips(const IMeshData::IFaceHandle &face, bool along_v) : across(along_v ? 2 : 1) {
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
