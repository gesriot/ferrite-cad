// SPDX-License-Identifier: MIT
#pragma once
#include <BRepTools_WireExplorer.hxx>
#include <BRepBuilderAPI_MakePolygon.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <gp_Cone.hxx>

namespace lip {
constexpr double eps = 1.e-7;

// In traversal order, material lies to the left of every edge, including
// the inside wire and the returns across a connector opening.
struct Span {
  TopoDS_Edge edge;
  gp_Pnt start, end;
  gp_Vec inward_start, inward_end;
  std::optional<gp_Circ> circle;
  double first, last;
  gp_Vec start_shift, end_shift;

  Span(const TopoDS_Edge &e, const gp_Dir &normal) : edge(e) {
    BRepAdaptor_Curve c(e);
    first = c.FirstParameter();
    last = c.LastParameter();
    if (e.Orientation() == TopAbs_REVERSED) std::swap(first, last);
    if (c.GetType() == GeomAbs_Circle) circle = c.Circle();
    else if (c.GetType() != GeomAbs_Line)
      throw std::invalid_argument("Choose a rim made of straight lines and circular arcs.");
    auto inward = [&](double u, gp_Pnt &p) {
      gp_Vec tangent;
      c.D1(u, p, tangent);
      if (last < first) tangent.Reverse();
      return gp_Vec(normal).Crossed(tangent).Normalized();
    };
    inward_start = inward(first, start);
    inward_end = inward(last, end);
  }

  TopoDS_Edge offset(double inset, const gp_Vec &rise) const {
    const auto a = start.Translated(start_shift * inset + rise);
    const auto b = end.Translated(end_shift * inset + rise);
    if (!circle) {
      if (gp_Vec(a, b).Dot(gp_Vec(start, end)) <= eps * eps)
        throw std::invalid_argument("The lip would close a short edge. Increase the corner spacing.");
      return BRepBuilderAPI_MakeEdge(a, b).Edge();
    }
    auto c = *circle;
    const double r = c.Radius() + gp_Vec(c.Location(), start).Normalized().Dot(inward_start) * inset;
    if (r <= eps) throw std::invalid_argument("The corner radius is too small for this lip.");
    c.SetRadius(r);
    c.Translate(rise);
    auto part = BRepBuilderAPI_MakeEdge(c, std::min(first,last), std::max(first,last)).Edge();
    if (last < first) part.Reverse();
    return part;
  }
};

using Loop = std::vector<Span>;

Loop read_loop(const TopoDS_Wire &wire, const TopoDS_Face &face, const gp_Dir &normal) {
  Loop spans;
  for (BRepTools_WireExplorer it(wire, face); it.More(); it.Next())
    spans.emplace_back(it.Current(), normal);
  if (spans.empty()) throw std::invalid_argument("The rim has no continuous wire.");
  for (size_t i = 0; i < spans.size(); ++i) {
    auto &a = spans[i], &b = spans[(i+1) % spans.size()];
    const double dot = a.inward_end.Dot(b.inward_start);
    if (dot < -1. + eps || ((a.circle || b.circle) && dot < 1. - 1.e-12))
      throw std::invalid_argument("Use tangent arcs at the rim corners.");
    a.end_shift = b.start_shift = (a.inward_end + b.inward_start) / (1. + dot);
  }
  return spans;
}

struct Tool {
  TopoDS_Shape solid;
  double footprint = 0.;
  // A wall descends from its original edge, the top from the rim face.
  // A blend has both witnesses. Do not name by seam or traversal order.
  std::vector<std::pair<TopoDS_Shape, TopoDS_Shape>> links;
};

Tool section(const TopoDS_Face &rim, const gp_Dir &normal, double depth, double thickness,
             double gap, double angle, double radius) {
  const auto outer = BRepTools::OuterWire(rim);
  std::vector<Loop> loops{read_loop(outer, rim, normal)};
  for (TopExp_Explorer it(rim, TopAbs_WIRE); it.More(); it.Next())
    if (!it.Current().IsSame(outer)) loops.push_back(read_loop(TopoDS::Wire(it.Current()), rim, normal));
  if (loops.size() > 2) throw std::invalid_argument("Select a wall rim with at most one inner loop.");

  // For a constant-width strip, area = width * centre length. The two
  // straight returns of an interrupted strip add 2 * width to the perimeter.
  GProp_GProps lengths;
  BRepGProp::LinearProperties(rim, lengths);
  const double half = lengths.Mass() * .5, area = measured_area(rim);
  double width = area / half;
  if (loops.size() == 1) {
    const double discriminant = half * half - 4. * area;
    if (discriminant < 0.) throw std::invalid_argument("Select the end of a wall, not its broad face.");
    width = 2. * area / (half + std::sqrt(discriminant));
    int ends = 0;
    for (const auto &s : loops.front())
      if (!s.circle && std::abs(s.start.Distance(s.end) - width) < eps) ++ends;
    if (ends < 2) throw std::invalid_argument("Use a constant-width wall with square ends.");
  }
  if (loops.size() == 2) {
    for (TopExp_Explorer it(rim, TopAbs_WIRE); it.More(); it.Next()) {
      if (it.Current().IsSame(outer)) continue;
      BRepExtrema_DistShapeShape separation(outer, it.Current());
      if (!separation.IsDone() || std::abs(separation.Value() - width) > eps)
        throw std::invalid_argument("Select a rim with a constant wall thickness.");
    }
  }
  const double inset = .5 * (width - thickness) - gap;
  if (thickness + 2. * gap - 2. * depth * std::tan(angle) <= eps)
    throw std::invalid_argument("The draft closes the profile before it reaches full depth.");
  if (!(inset > eps))
    throw std::invalid_argument("The wall is too thin. Reduce the lip thickness or clearance.");

  const gp_Vec rise = gp_Vec(normal) * depth;
  BRepBuilderAPI_Sewing sew;
  Tool tool;
  std::vector<TopoDS_Wire> wires[2];
  for (const auto &loop : loops) {
    BRepBuilderAPI_MakeWire bottom, top;
    for (const auto &s : loop) {
      auto low = s.offset(inset, gp_Vec());
      auto high = s.offset(inset + depth * std::tan(angle), rise);
      bottom.Add(low);
      top.Add(high);
      auto point = [](const TopoDS_Edge &e, bool start) {
        return BRep_Tool::Pnt(start ? TopExp::FirstVertex(e, true) : TopExp::LastVertex(e, true));
      };
      const auto a = point(low, true), b = point(low, false);
      const auto c = point(high, true), d = point(high, false);
      TopoDS_Shape wall;
      if (s.circle) {
        // Construct the exact cone even at shallow draft angles. Revolving
        // a nearly axial line can leave a cylindrical support in the Boolean.
        const auto centre = s.circle->Location();
        const gp_Vec radial(centre, a);
        const double radius = radial.Magnitude();
        const gp_Ax3 axes(centre, normal, gp_Dir(radial));
        const double sweep = std::abs(s.last - s.first);
        const double start = radial.Dot(s.inward_start) < 0. ? 0. : -sweep;
        if (angle == 0.) {
          wall = BRepBuilderAPI_MakeFace(gp_Cylinder(axes, radius), start, start + sweep, 0., depth).Face();
        } else {
          const gp_Cone cone(axes, radial.Dot(s.inward_start) < 0. ? -angle : angle, radius);
          wall = BRepBuilderAPI_MakeFace(cone, start, start + sweep, 0., depth / std::cos(angle)).Face();
        }
      } else {
        const auto polygon = BRepBuilderAPI_MakePolygon(a, b, d, c, true).Wire();
        wall = BRepBuilderAPI_MakeFace(polygon, true).Face();
      }
      sew.Add(wall);
      tool.links.emplace_back(s.edge, wall);
    }
    wires[0].push_back(bottom.Wire());
    wires[1].push_back(top.Wire());
  }
  const auto origin = loops.front().front().start;
  for (int end = 0; end < 2; ++end) {
    const gp_Pln plane(end ? origin.Translated(rise) : origin, normal);
    BRepBuilderAPI_MakeFace cap(plane, wires[end][0]);
    if (loops.size() == 2) cap.Add(wires[end][1]);
    sew.Add(cap.Face());
    if (end) tool.links.emplace_back(rim, cap.Face());
    else tool.footprint = measured_area(cap.Face());
  }
  sew.Perform();
  if (sew.SewedShape().IsNull() || sew.SewedShape().ShapeType() != TopAbs_SHELL || sew.NbFreeEdges())
    throw std::invalid_argument("The lip cannot follow the full rim. Check the width and corner radii.");
  auto solid = BRepBuilderAPI_MakeSolid(TopoDS::Shell(sew.SewedShape())).Solid();
  if (!BRepLib::OrientClosedSolid(solid) || !BRepCheck_Analyzer(solid).IsValid())
    throw std::invalid_argument("The lip crosses itself. Check the wall and draft angle.");
  for (auto &entry : tool.links)
    if (sew.IsModifiedSubShape(entry.second)) entry.second = sew.ModifiedSubShape(entry.second);
  tool.solid = solid;
  if (radius == 0.) return tool;

  BRepFilletAPI_MakeFillet blend(solid);
  const auto cap = tool.links.back().second;
  TopTools_IndexedMapOfShape edges;
  TopExp::MapShapes(cap, TopAbs_EDGE, edges);
  for (int i = 1; i <= edges.Extent(); ++i) {
    const auto &e = TopoDS::Edge(edges(i));
    if (!blend.Contour(e)) blend.Add(radius, e);
  }
  blend.Build();
  if (!blend.IsDone()) throw std::invalid_argument("The top round does not fit. Reduce its radius.");
  Tool rounded;
  rounded.footprint = tool.footprint;
  rounded.solid = blend.Shape();
  for (const auto &[from, face] : tool.links) {
    const auto &changed = blend.Modified(face);
    if (changed.IsEmpty()) rounded.links.emplace_back(from, face);
    for (const auto &out : changed) rounded.links.emplace_back(from, out);
    for (TopExp_Explorer it(face, TopAbs_EDGE); it.More(); it.Next())
      if (edges.Contains(it.Current()))
        for (const auto &out : blend.Generated(it.Current()))
          rounded.links.emplace_back(from, out);
  }
  return rounded;
}

gp_Dir outward(const TopoDS_Face &face) {
  const BRepAdaptor_Surface s(face);
  if (s.GetType() != GeomAbs_Plane) throw std::invalid_argument("Select a planar wall end.");
  const auto n = s.Plane().Axis().Direction();
  return face.Orientation() == TopAbs_REVERSED ? n.Reversed() : n;
}
} // namespace lip
