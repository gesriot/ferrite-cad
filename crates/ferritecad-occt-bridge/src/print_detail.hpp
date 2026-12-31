// SPDX-License-Identifier: MIT
#pragma once
#include <IntCurvesFace_ShapeIntersector.hxx>
#include <BRepBuilderAPI_MakePolygon.hxx>

namespace detail {
constexpr double eps = 1.e-7;

TopoDS_Face face(const ShapeRecord &s, uint64_t i) {
  if (i >= s.sub_shapes.size() || s.sub_shapes[i].ShapeType() != TopAbs_FACE ||
      BRepAdaptor_Surface(TopoDS::Face(s.sub_shapes[i])).GetType() != GeomAbs_Plane)
    throw std::invalid_argument("Choose a flat face.");
  return TopoDS::Face(s.sub_shapes[i]);
}

// Project the world origin and a fixed reference axis onto the face. Trimming
// or splitting its outer wire cannot translate or rotate the layout.
struct Frame {
  gp_Dir z, x, y;
  gp_Pnt origin;
  explicit Frame(const TopoDS_Face &f, double direction = 0.) : z(lip::outward(f)) {
    const auto pt = BRepAdaptor_Surface(f).Plane().Location();
    origin = gp_Pnt().Translated(gp_Vec(z) * gp_Vec(gp_Pnt(), pt).Dot(z));
    y = z.Crossed(std::abs(z.X()) < 0.99 ? gp::DX() : gp::DY());
    y.Rotate(gp_Ax1(origin, z), direction);
    x = y.Crossed(z);
  }
  gp_Pnt at(double a, double b, double c = 0.) const {
    return origin.Translated(gp_Vec(x) * a + gp_Vec(y) * b + gp_Vec(z) * c);
  }
};

// Find the first exit rather than drilling a second wall behind the first.
double depth(IntCurvesFace_ShapeIntersector &ray, const gp_Pnt &start, const gp_Dir &dir) {
  ray.Perform(gp_Lin(start, dir), eps, Precision::Infinite());
  if (!ray.IsDone() || ray.NbPnt() < 1 || ray.WParameter(1) <= eps ||
      BRepAdaptor_Surface(ray.Face(1)).GetType() != GeomAbs_Plane ||
      lip::outward(ray.Face(1)).Dot(dir) < 1. - 1.e-12)
    throw std::invalid_argument("A through cut needs a flat parallel back face.");
  return ray.WParameter(1);
}

struct Tools {
  TopTools_ListOfShape solids;
  std::vector<std::pair<uint64_t, TopoDS_Shape>> sections;
  double footprint = 0., volume = 0.;
  std::optional<gp_Dir> joint_axis;

  void prism(uint64_t key, const TopoDS_Wire &wire, const gp_Vec &travel) {
    const auto profile = BRepBuilderAPI_MakeFace(wire, true).Face();
    BRepPrimAPI_MakePrism tool(profile, travel);
    solids.Append(tool.Shape());
    sections.emplace_back(key, tool.FirstShape());
    sections.emplace_back(key + 1, tool.LastShape());
    for (BRepTools_WireExplorer e(wire); e.More(); e.Next()) {
      ++key;
      for (const auto &side : tool.Generated(e.Current())) sections.emplace_back(key + 1, side);
    }
  }

  void polygon(uint64_t key, const std::vector<gp_Pnt> &points, const gp_Vec &travel) {
    BRepBuilderAPI_MakePolygon p;
    for (const auto &point : points) p.Add(point);
    p.Close();
    prism(key, p.Wire(), travel);
  }
};

FcOcctStatus apply(FcOcctSession *session, uint64_t source_id, uint64_t target,
                   const TopoDS_Face &support, const Tools &tools, bool cut,
                   FcOcctCancelFn cancel, void *token, uint64_t *out_shape, double *removed,
                   FcOcctError *error) {
  auto &stock = session->shapes.at(target);
  if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
  TopTools_ListOfShape arguments;
  arguments.Append(stock.shape);
  BRepAlgoAPI_BooleanOperation operation;
  operation.SetNonDestructive(true);
  operation.SetArguments(arguments);
  operation.SetTools(tools.solids);
  operation.SetOperation(cut ? BOPAlgo_CUT : BOPAlgo_FUSE);
  Handle(CancelIndicator) indicator = new CancelIndicator(cancel, token);
  operation.Build(indicator->Start());
  if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
  if (!operation.IsDone() || operation.Modified(support).IsEmpty()) {
    write_error(error, "The detail misses the selected face. Check the position and dimensions.");
    return FC_OCCT_KERNEL;
  }
  ShapeRecord result;
  result.replace_shape(operation.Shape());
  if (checked_result(result, "Print detail", true, error) != FC_OCCT_OK) return FC_OCCT_KERNEL;
  const double before = input_volume(stock, session->input_integral);
  *removed = before - result.properties->volume;
  double contact = measured_area(support);
  for (const auto &part : operation.Modified(support)) contact -= measured_area(part);
  const double change = cut ? *removed : -*removed;
  if (result.properties->count != stock.properties->count || change <= eps * before ||
      std::abs(contact - tools.footprint) > eps * std::max(1., tools.footprint) ||
      std::abs(change - tools.volume) > eps * std::max(1., tools.volume)) {
    write_error(error, "The full detail must fit on the selected face. Check the clearance, wall thickness and spacing.");
    return FC_OCCT_KERNEL;
  }
  naming_inventory(result);
  prepare_result(result, {stock.shape}, [&] {
    naming_operation(result, operation, target, stock);
    if (source_id != target) {
      auto &source = session->shapes.at(source_id);
      for (size_t i = 0; i < source.sub_shapes.size(); ++i)
        naming_deleted(result, source_id, i, naming_kind(source.sub_shapes[i]));
    }
    if (tools.joint_axis) {
      // The lands between adjacent slots all descend from the same face.
      // Their order along the canonical long axis distinguishes them.
      std::map<double, TopoDS_Shape> lands;
      for (const auto &land : operation.Modified(support)) {
        GProp_GProps props;
        BRepGProp::SurfaceProperties(land, props);
        lands.emplace(gp_Vec(gp_Pnt(), props.CentreOfMass()).Dot(*tools.joint_axis), land);
      }
      uint64_t key = 12;
      for (const auto &land : lands) {
        naming_link(result, 0, key, 14, 2, land.second);
        key += 16;
      }
    }
    for (const auto &[key, part] : tools.sections) {
      naming_link(result, 0, key, 14, 2, part);
      for (const auto &out : operation.Modified(part)) naming_link(result, 0, key, 14, 2, out);
    }
  });
  if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
  *out_shape = session->next_shape++;
  session->shapes.emplace(*out_shape, std::move(result));
  return FC_OCCT_OK;
}
} // namespace detail
