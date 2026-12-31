// SPDX-License-Identifier: MIT
#pragma once

#include <BRepMesh_MeshTool.hxx>
#include <deque>

namespace {
// On perforated planes the incremental triangulator can spend seconds
// inserting the rim samples without polling the progress indicator.
constexpr int batch_holes = 16;
bool perforated_plane(const TopoDS_Face &face) {
  int wires = 0;
  for (TopExp_Explorer w(face, TopAbs_WIRE); w.More(); w.Next())
    if (++wires > batch_holes) return BRepAdaptor_Surface(face).GetType() == GeomAbs_Plane;
  return false;
}

// Check the actual triangulation, not just OCCT's success flag. Every
// boundary segment must have one triangle and every internal link two.
bool complete_plane(const TopoDS_Face &face, const Handle(Poly_Triangulation) &mesh,
                    const TopLoc_Location &location) {
  std::unordered_map<uint64_t, int> links;
  auto key = [](int a, int b) {
    return (uint64_t(std::min(a, b)) << 32) | uint32_t(std::max(a, b));
  };
  links.reserve(2 * static_cast<size_t>(mesh->NbTriangles()));
  for (int i = 1; i <= mesh->NbTriangles(); ++i) {
    int a, b, c;
    mesh->Triangle(i).Get(a, b, c);
    ++links[key(a, b)];
    ++links[key(b, c)];
    ++links[key(c, a)];
  }
  for (TopExp_Explorer e(face, TopAbs_EDGE); e.More(); e.Next()) {
    const auto &edge = TopoDS::Edge(e.Current());
    const auto &poly = BRep_Tool::PolygonOnTriangulation(edge, mesh, location);
    if (poly.IsNull() || poly->NbNodes() < 2) return false;
    for (int j = 2; j <= poly->NbNodes(); ++j)
      if (++links[key(poly->Node(j - 1), poly->Node(j))] != 2) return false;
  }
  return std::all_of(links.begin(), links.end(), [](const auto &link) { return link.second == 2; });
}

// Sweep the sampled plane without inserting any vertices. At a sweep
// position the interior consists of disjoint intervals. Each interval
// keeps the two outgoing rim edges and the chain still to triangulate,
// ordered from its lower edge to its upper edge.
class DensePlane final : public BRepMesh_DelaunayBaseMeshAlgo {
  struct Strip {
    int lower, upper;
    std::deque<int> chain;
  };
  using Triangle = std::array<int, 3>;

  bool sweep(std::vector<Triangle> &triangles, const Message_ProgressRange &progress) {
    const auto &mesh = getStructure();
    const int n = mesh->NbNodes();
    if (n < 3 || mesh->NbLinks() != n) return false;
    auto point = [&](int i) { return mesh->GetNode(i).Coord(); };
    auto before = [&](int a, int b) {
      const auto p = point(a), q = point(b);
      // Oblique sweep to avoid long runs of aligned holes.
      const double x = p.X() + 0.381966 * p.Y(), y = q.X() + 0.381966 * q.Y();
      return x == y ? p.Y() < q.Y() : x < y;
    };
    auto turn = [&](int a, int b, int c) {
      return (point(b) - point(a)) ^ (point(c) - point(a));
    };
    std::vector<std::array<int, 2>> neighbour(n + 1);
    for (int i = 1; i <= mesh->NbLinks(); ++i) {
      const auto &edge = mesh->GetLink(i);
      if (edge.Movability() != BRepMesh_Frontier) return false;
      int a = edge.FirstNode(), b = edge.LastNode();
      if (a < 1 || a > n || b < 1 || b > n || a == b) return false;
      if (neighbour[a][1] || neighbour[b][1]) return false;
      neighbour[a][neighbour[a][0] != 0] = b;
      neighbour[b][neighbour[b][0] != 0] = a;
    }
    std::vector<int> order;
    for (int i = 1; i <= n; ++i) {
      const auto p = point(i);
      if (!neighbour[i][1] || !std::isfinite(p.Y()) ||
          !std::isfinite(p.X() + 0.381966 * p.Y())) return false;
      order.push_back(i);
    }
    std::sort(order.begin(), order.end(), before);
    std::vector<Strip> active;
    for (int v : order) {
      if (!progress.More()) return false;
      auto [a, b] = neighbour[v];
      if (before(b, a)) std::swap(a, b);
      // Add all visible triangles at one end, leaving reflex corners
      // for a later vertex. A collinear boundary sample must survive.
      auto extend = [&](Strip &s, bool lower) {
        auto &c = s.chain;
        while (c.size() > 1) {
          const int x = lower ? c[0] : c[c.size() - 2];
          const int y = lower ? c[1] : c.back();
          if (turn(v, x, y) >= 0.) break;
          triangles.push_back({v, y, x});
          if (lower) c.pop_front(); else c.pop_back();
        }
        if (lower) c.push_front(v); else c.push_back(v);
      };
      size_t i = 0;
      while (i < active.size() && active[i].upper != v &&
             turn(active[i].chain.back(), active[i].upper, v) > 0.) ++i;
      if (before(v, a)) {
        // Two new edges start an interval or split one around a hole.
        if (turn(v, a, b) < 0.) std::swap(a, b);
        if (i == active.size() || turn(active[i].chain.front(), active[i].lower, v) < 0.) {
          active.insert(active.begin() + i, Strip{a, b, {v}});
        } else {
          auto &s = active[i];
          const auto split = std::max_element(s.chain.begin(), s.chain.end(), before);
          Strip above{b, s.upper, {split, s.chain.end()}};
          s.chain.erase(split + 1, s.chain.end());
          s.upper = a;
          extend(s, false);
          extend(above, true);
          active.insert(active.begin() + i + 1, std::move(above));
        }
        continue;
      }
      if (i == active.size()) return false;
      auto &s = active[i];
      if (before(v, b)) {
        if (s.lower != v && s.upper != v) return false;
        extend(s, s.lower == v);
        (s.lower == v ? s.lower : s.upper) = b;
      } else if (s.lower == v && s.upper == v) {
        extend(s, true);
        if (s.chain.size() != 2) return false;
        active.erase(active.begin() + i);
      } else {
        // The right end of a hole joins two intervals.
        if (s.upper != v || i + 1 == active.size() || active[i + 1].lower != v) return false;
        auto &above = active[i + 1];
        extend(s, false);
        extend(above, true);
        s.chain.insert(s.chain.end(), above.chain.begin() + 1, above.chain.end());
        s.upper = above.upper;
        active.erase(active.begin() + i + 1);
      }
    }
    return active.empty() && !triangles.empty();
  }

  void generateMesh(const Message_ProgressRange &progress) override {
    std::vector<Triangle> triangles;
    if (!sweep(triangles, progress)) {
      if (progress.More()) BRepMesh_DelaunayBaseMeshAlgo::generateMesh(progress);
      return;
    }
    BRepMesh_MeshTool tool(getStructure());
    for (auto [a, b, c] : triangles) {
      if (!progress.More()) return;
      tool.AddAndLegalizeTriangle(a, b, c);
    }
  }
};

class PerforatedPlane final : public IMeshTools_MeshAlgo {
public:
  void Perform(const IMeshData::IFaceHandle &face, const IMeshTools_Parameters &params,
               const Message_ProgressRange &progress) override {
    if (perforated_plane(face->GetFace())) {
      DensePlane plane;
      plane.Perform(face, params, progress);
    } else {
      BRepMesh_DelaunayBaseMeshAlgo plane;
      plane.Perform(face, params, progress);
    }
  }
};

class PerforatedFactory final : public IMeshTools_MeshAlgoFactory {
public:
  Handle(IMeshTools_MeshAlgo) GetAlgo(GeomAbs_SurfaceType type,
                                      const IMeshTools_Parameters &params) const override {
    if (type == GeomAbs_Plane) return new PerforatedPlane;
    return ferritecad::SplineMeshFactory().GetAlgo(type, params);
  }
};

// Test the stored corners as well. The packer drops triangles that
// collapse on conversion to float, which could open an otherwise closed rim.
bool complete_view(const TopoDS_Shape &shape, FcOcctCancelFn cancel, void *token) {
  for (TopExp_Explorer it(shape, TopAbs_FACE); it.More(); it.Next()) {
    if (cancelled(cancel, token)) return false;
    const auto &face = TopoDS::Face(it.Current());
    TopLoc_Location loc;
    const auto &mesh = BRep_Tool::Triangulation(face, loc);
    if (mesh.IsNull() || mesh->NbTriangles() == 0) return false;
    if (!perforated_plane(face)) continue;
    if (!complete_plane(face, mesh, loc)) return false;
    const auto stored = [&](int i) {
      const auto p = mesh->Node(i).Transformed(loc.Transformation());
      return gp_Pnt(float(p.X()), float(p.Y()), float(p.Z()));
    };
    const auto normal = BRepAdaptor_Surface(face).Plane().Axis().Direction();
    for (int i = 1; i <= mesh->NbTriangles(); ++i) {
      int a, b, c;
      mesh->Triangle(i).Get(a, b, c);
      if (std::min({a, b, c}) < 1 || std::max({a, b, c}) > mesh->NbNodes()) return false;
      const auto p = stored(a);
      const auto cross = gp_Vec(p, stored(b)).Crossed(gp_Vec(p, stored(c)));
      if (!(cross.Dot(gp_Vec(normal)) > 0.)) return false;
    }
  }
  return true;
}
}  // namespace
