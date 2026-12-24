// SPDX-License-Identifier: MIT
#pragma once

#include <BRepAdaptor_Curve.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepOffsetAPI_MakePipeShell.hxx>
#include <BRepPrimAPI_MakeHalfSpace.hxx>
#include <Bnd_Box.hxx>
#include <Message_ProgressScope.hxx>
#include <TopExp.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Shell.hxx>
#include <gp_Pln.hxx>
#include <algorithm>
#include <cmath>
#include <vector>

namespace mitre {

// Join straight runs at a turn. BRepBuilderAPI_RightCorner smooths turns
// below 0.01 radian, refuses turns within 0.025 radian of a reversal and
// splits the rim of a curved wall into edges with the same history. Extend
// each run instead, cut it against the bisector planes and sew the walls.
struct Wall {
  TopoDS_Shape face;
  size_t run, section;
  bool cap;
};

struct Witness {
  TopoDS_Shape edge;
  size_t input;
  bool end;
};

struct Assembly {
  std::vector<Witness> witnesses;
  std::vector<Wall> faces;
  TopoDS_Solid solid;

  // Keep the history of each wall through both cuts. The two new planar
  // ends are internal, so only the original caps enter the sewn shell.
  bool trim(TopoDS_Shape &shape, size_t first, size_t rails, size_t run, bool end,
            const gp_Pnt &point, const gp_Dir &normal,
            const Message_ProgressRange &range) {
    const auto face = BRepBuilderAPI_MakeFace(gp_Pln(point, normal)).Face();
    const auto half = BRepPrimAPI_MakeHalfSpace(face, point.Translated(gp_Vec(normal))).Solid();
    BRepAlgoAPI_Common cut(shape, half, range);
    if (!cut.IsDone() || cut.HasErrors()) return false;
    for (size_t i = rails; i < witnesses.size(); ++i) {
      auto &edge = witnesses[i].edge;
      const auto &parts = cut.Modified(edge);
      if (cut.IsDeleted(edge) || parts.Extent() > 1) return false;
      if (!parts.IsEmpty()) edge = parts.First();
    }
    for (size_t i = first; i < faces.size(); ++i) {
      auto &wall = faces[i].face;
      for (const auto &rim : cut.Generated(wall))
        if (rim.ShapeType() == TopAbs_EDGE) witnesses.push_back({rim, run, end});
      if (cut.IsDeleted(wall)) return false;
      const auto &changed = cut.Modified(wall);
      if (changed.Extent() > 1) return false;
      if (!changed.IsEmpty()) wall = changed.First();
    }
    shape = cut.Shape();
    return true;
  }

  bool build(const std::vector<TopoDS_Edge> &edges, const TopoDS_Wire &section,
             const gp_Dir &binormal, size_t width, const double *cuts, bool closed,
             size_t path_count, const Message_ProgressRange &range) {
    const size_t count = edges.size() - width;
    Message_ProgressScope work(range, "Sweep", static_cast<int>(3 * count + 1));
    Bnd_Box bounds;
    BRepBndLib::Add(section, bounds, false);
    gp_Ax3 base;
    double radius = 0.;
    for (size_t i = 0; i < count; ++i) {
      if (!work.More()) return false;
      TopoDS_Edge edge = edges[width + i];
      BRepAdaptor_Curve curve(edge);
      gp_Pnt from;
      gp_Vec tangent;
      curve.D1(curve.FirstParameter(), from, tangent);
      tangent.Normalize();
      const gp_Pnt to = curve.Value(curve.LastParameter());
      if (i == 0) {
        base = gp_Ax3(from, binormal, tangent);
        // An upper bound on |n| for the extensions only. The cut planes
        // themselves depend on the path and not on the size of this box.
        // Extend by one more radius so that the cut always removes the
        // whole temporary end, however small the turn.
        bounds.Add(from);
        radius = std::sqrt(bounds.SquareExtent());
      }
      const double a = cuts[2 * i], b = cuts[2 * i + 1];
      const auto extension = [&](double cut) {
        return cut == 0. ? 0. : (1. + std::abs(cut)) * radius;
      };
      const gp_Pnt start = from.Translated(tangent * -extension(a));
      if (a != 0. || b != 0.)
        edge = BRepBuilderAPI_MakeEdge(start, to.Translated(tangent * extension(b)));
      gp_Trsf place;
      place.SetDisplacement(base, gp_Ax3(start, binormal, tangent));
      BRepBuilderAPI_Transform placed(section, place, true);
      const auto rail = BRepBuilderAPI_MakeWire(edge).Wire();
      BRepOffsetAPI_MakePipeShell pipe(rail);
      pipe.SetIsBuildHistory(true);
      pipe.SetMode(binormal);
      pipe.SetTolerance(1.e-9, 1.e-9, 1.e-9);
      pipe.SetMaxSegments(static_cast<int>(std::max<size_t>(256, 32 * path_count)));
      pipe.SetMaxDegree(14);
      pipe.Add(placed.Shape(), TopExp::FirstVertex(edge, true), false, false);
      pipe.Build(work.Next());
      if (!pipe.IsDone() || pipe.ErrorOnSurface() > 1.e-7 || !pipe.MakeSolid()) return false;
      TopoDS_Shape piece = pipe.Shape();
      TopTools_IndexedMapOfShape originals;
      TopExp::MapShapes(piece, TopAbs_FACE, originals);
      // Keep the orientation from the solid, including its first cap.
      const auto remember = [&](const TopoDS_Shape &face, size_t run, size_t side, bool cap) {
        const auto index = originals.FindIndex(face);
        if (!index) return false;
        faces.push_back({originals(index), run, side, cap});
        return true;
      };
      const size_t first = faces.size();
      const size_t rails = witnesses.size();
      for (size_t j = 0; j < width; ++j) {
        const auto &side = pipe.Generated(placed.ModifiedShape(edges[j]));
        if (side.Extent() != 1 || !remember(side.First(), i, j, false)) return false;
        if (!TopExp::FirstVertex(edges[j]).IsSame(TopExp::LastVertex(edges[j]))) {
          for (bool end : {false, true}) {
            const auto v = end ? TopExp::LastVertex(edges[j], true)
                               : TopExp::FirstVertex(edges[j], true);
            for (const auto &along : pipe.Generated(placed.ModifiedShape(v)))
              witnesses.push_back({along, j, end});
          }
        }
      }
      // A path end generates the rim at its station. At a mitre use the
      // intersection edge from the cut instead of the extended end.
      for (bool end : {false, true}) {
        if ((end ? b : a) != 0.) continue;
        const auto v = end ? TopExp::LastVertex(edge, true) : TopExp::FirstVertex(edge, true);
        for (const auto &rim : pipe.Generated(v))
          witnesses.push_back({rim, width + i, end});
      }
      if (!closed && i == 0 && !remember(pipe.FirstShape(), 0, 0, true)) return false;
      if (!closed && i + 1 == count && !remember(pipe.LastShape(), 1, 0, true)) return false;
      const auto left = gp_Vec(binormal).Crossed(tangent);
      // In the local frame a start cut keeps x >= a*n, and an
      // end cut keeps x <= length - b*n. Normals point into the run.
      if (a != 0. && !trim(piece, first, rails, width + i, false,
                           from, tangent - left * a, work.Next())) return false;
      if (b != 0. && !trim(piece, first, rails, width + i, true,
                           to, -tangent - left * b, work.Next())) return false;
    }
    // Near 1e-7 radian the intersection of a round wall and a plane
    // comes out as a circle. The two rims then differ by up to 6e-7 mm.
    BRepBuilderAPI_Sewing sew(1.e-6);
    for (const auto &wall : faces) sew.Add(wall.face);
    sew.Perform(work.Next());
    const auto &shell = sew.SewedShape();
    if (shell.IsNull() || shell.ShapeType() != TopAbs_SHELL || sew.NbFreeEdges()) return false;
    solid = BRepBuilderAPI_MakeSolid(TopoDS::Shell(shell)).Solid();
    for (auto &w : witnesses) w.edge = sew.ModifiedSubShape(w.edge);
    for (auto &wall : faces) {
      if (sew.IsModified(wall.face)) wall.face = sew.Modified(wall.face);
    }
    return true;
  }
};
} // namespace mitre
