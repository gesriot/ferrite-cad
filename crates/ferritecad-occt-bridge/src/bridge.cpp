// SPDX-License-Identifier: MIT
//
// The only place in FerriteCAD where Open CASCADE headers are included.
//
// Two rules govern everything here. No exception may leave a function: each
// entry point is wrapped in a catch-all that converts to a status code,
// because unwinding into Rust is undefined behaviour. And no OCCT type may
// appear in the header: what crosses the boundary is integers, doubles and
// opaque identifiers.

#include "ferritecad_occt.h"
#include "shape_session.hpp"
#include <StepShape_AdvancedFace.hxx>
#include "step_identity.hpp"
#include "step_document.hpp"
#include "step_material.hpp"
#include "step_writer.hpp"
#include "face_plane.hpp"
#include "next_boundary.hpp"
#include "spline_mesh.hpp"
#include <HLRBRep_PolyAlgo.hxx>
#include <HLRAlgo_EdgeIterator.hxx>
#include <HLRAlgo_EdgeStatus.hxx>
#include <gp_Cylinder.hxx>
#include "mitres.hpp"
#include "pcurve_knots.hpp"

#include <XSControl_WorkSession.hxx>

#include <algorithm>
#include <atomic>
#include <stdexcept>
#include <cmath>
#include <cstddef>
#include <map>
#include <memory>
#include <optional>
#include <cstring>
#include <exception>
#include <limits>
#include <set>
#include <sstream>
#include <string>
#include <type_traits>
#include <unordered_map>
#include <unordered_set>
#include <vector>

#include <BRep_Tool.hxx>
#include <BRepLib.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRep_Builder.hxx>
#include <BinTools.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <GCPnts_UniformDeflection.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepBuilderAPI_GTransform.hxx>
#include <gp_GTrsf.hxx>
#include <ElCLib.hxx>
#include <gp_Lin.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <gp_Circ.hxx>
#include <BRepAlgoAPI_BooleanOperation.hxx>
#include <BOPAlgo_Alerts.hxx>
#include <BOPAlgo_CheckerSI.hxx>
#include <BOPDS_DS.hxx>
#include <Message_ProgressScope.hxx>
#include <BRepAlgoAPI_Defeaturing.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Splitter.hxx>
#include <BRepAlgoAPI_Section.hxx>
#include <GeomConvert_CurveToAnaCurve.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Geom_SurfaceOfRevolution.hxx>
#include <Geom_SweptSurface.hxx>
#include <Geom_RectangularTrimmedSurface.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <Geom_OffsetSurface.hxx>
#include <Geom_Plane.hxx>
#include <ShapeUpgrade_ShapeDivideClosed.hxx>
#include <BRepBndLib.hxx>
#include <BndLib_Add3dCurve.hxx>
#include <BndLib_AddSurface.hxx>
#include <BRepClass3d.hxx>
#include <TopoDS_Solid.hxx>
#include <Bnd_Box.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <IFSelect_PrintCount.hxx>
#include <IFSelect_ReturnStatus.hxx>
#include <Interface_HArray1OfHAsciiString.hxx>
#include <HeaderSection_FileSchema.hxx>
#include <Interface_EntityIterator.hxx>
#include <Interface_InterfaceModel.hxx>
#include <Message.hxx>
#include <Message_Messenger.hxx>
#include <Quantity_Color.hxx>
#include <Quantity_TypeOfColor.hxx>
#include <STEPCAFControl_Reader.hxx>
#include <STEPControl_Reader.hxx>
#include <StepData_StepModel.hxx>
#include <TColStd_SequenceOfAsciiString.hxx>
#include <TDF_Label.hxx>
#include <TDF_LabelSequence.hxx>
#include <TDataStd_Name.hxx>
#include <TDocStd_Application.hxx>
#include <TDocStd_Document.hxx>
#include <TopLoc_Location.hxx>
#include <XCAFDoc_ColorTool.hxx>
#include <XCAFDoc_ColorType.hxx>
#include <XCAFDoc_DocumentTool.hxx>
#include <XCAFDoc_ShapeTool.hxx>
#include <algorithm>
#include <cstdio>
#include <functional>
#include <fstream>
#include <mutex>
#include <BRepFilletAPI_MakeFillet.hxx>
#include <Law_Function.hxx>
#include <BRepFilletAPI_MakeChamfer.hxx>
#include <BRepFilletAPI_LocalOperation.hxx>
#include <memory>
#include <BRepGProp.hxx>
#include <Precision.hxx>
#include <BRepOffsetAPI_MakePipeShell.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <Geom2d_Line.hxx>
#include <Geom2d_TrimmedCurve.hxx>
#include <gp_Dir2d.hxx>
#include <gp_Pnt2d.hxx>
#include <BRepOffset_MakeOffset.hxx>
#include <BRepOffsetAPI_DraftAngle.hxx>
#include <BRepOffsetAPI_ThruSections.hxx>
#include <BRepOffsetAPI_MakeOffsetShape.hxx>
#include <BRepOffsetAPI_MakeThickSolid.hxx>
#include <BRepMesh_Context.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BRepPrimAPI_MakeRevol.hxx>
#include <BRepSweep_Revol.hxx>
#include <gp_Ax1.hxx>
#include <BRepTools.hxx>
#include <BRepTools_History.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <GC_MakeArcOfCircle.hxx>
#include <gp_Elips.hxx>
#include <GCPnts_AbscissaPoint.hxx>
#include <Geom_Ellipse.hxx>
#include <GProp_GProps.hxx>
#include <Message_ProgressIndicator.hxx>
#include <Message_ProgressScope.hxx>
#include <IMeshData_Status.hxx>
#include <Standard_Failure.hxx>
#include <Standard_Type.hxx>
#include <Standard_Version.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <NCollection_List.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Shape.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Vertex.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Iterator.hxx>
#include <TopoDS_Wire.hxx>
#include <TopTools_IndexedDataMapOfShapeListOfShape.hxx>
#include <TopTools_IndexedMapOfShape.hxx>
#include <TopTools_ListOfShape.hxx>
#include <Poly_PolygonOnTriangulation.hxx>
#include <Poly_Triangulation.hxx>
#include <TopLoc_Location.hxx>
#include <gp_Ax3.hxx>
#include <gp_Dir.hxx>
#include <gp_Pln.hxx>
#include <gp_Pnt.hxx>
#include <gp_Vec.hxx>

// FcOcctSegment is an existing ABI, including when a new kind uses only
// some fields. Rust checks these same offsets; field-name presence in a header
// cannot detect a reorder or a different compiler layout.
static_assert(sizeof(FcOcctSegment) == 80, "FcOcctSegment ABI size changed");
static_assert(alignof(FcOcctSegment) == 8, "FcOcctSegment ABI alignment changed");
static_assert(offsetof(FcOcctSegment, kind) == 0, "FcOcctSegment.kind moved");
static_assert(offsetof(FcOcctSegment, start_x) == 8, "FcOcctSegment.start_x moved");
static_assert(offsetof(FcOcctSegment, start_y) == 16, "FcOcctSegment.start_y moved");
static_assert(offsetof(FcOcctSegment, end_x) == 24, "FcOcctSegment.end_x moved");
static_assert(offsetof(FcOcctSegment, end_y) == 32, "FcOcctSegment.end_y moved");
static_assert(offsetof(FcOcctSegment, center_x) == 40, "FcOcctSegment.center_x moved");
static_assert(offsetof(FcOcctSegment, center_y) == 48, "FcOcctSegment.center_y moved");
static_assert(offsetof(FcOcctSegment, radius) == 56, "FcOcctSegment.radius moved");
static_assert(offsetof(FcOcctSegment, start_angle) == 64, "FcOcctSegment.start_angle moved");
static_assert(offsetof(FcOcctSegment, end_angle) == 72, "FcOcctSegment.end_angle moved");

namespace {

using ferritecad::ResultProperties;
using ferritecad::ShapeRecord;

struct PlanarCurve {
  TopoDS_Face face;
  TopoDS_Edge edge;
  Handle(Geom2d_Curve) curve;
};

// Without a stored planar pcurve OCCT projects the edge at each query. Fillet
// tangency makes many such queries on the same face-edge pairs.
template <typename Name>
void prepare_result(ShapeRecord &record, const std::vector<TopoDS_Shape> &inputs, Name name) {
  std::vector<PlanarCurve> missing;
  for (TopExp_Explorer f(record.shape, TopAbs_FACE); f.More(); f.Next()) {
    const auto face = TopoDS::Face(f.Current());
    if (BRepAdaptor_Surface(face).GetType() != GeomAbs_Plane) continue;
    for (TopExp_Explorer e(face, TopAbs_EDGE); e.More(); e.Next()) {
      const auto edge = TopoDS::Edge(e.Current());
      Handle(Geom2d_Curve) curve;
      bool update = false;
      BRepLib::BuildPCurveForEdgeOnPlane(edge, face, curve, update);
      if (update) missing.push_back({face, edge, curve});
    }
  }
  if (missing.empty()) {
    name();
    return;
  }
  // Different placements can still share an edge's mutable TShape.
  std::unordered_set<const TopoDS_TShape *> modified;
  if (inputs.size() != 0) {
    for (const auto &entry : missing) modified.insert(entry.edge.TShape().get());
  }
  for (const auto &input : inputs) {
    for (TopExp_Explorer e(input, TopAbs_EDGE); e.More(); e.Next()) {
      if (!modified.count(e.Current().TShape().get())) continue;
      // Copy the topology, retaining its geometry. History belongs to the
      // builder's original sub-shapes; carry its local slots across the copy.
      BRepBuilderAPI_Copy copy(record.shape, false, true);
      for (const auto &entry : missing) {
        BRepLib::BuildPCurveForEdgeOnPlane(TopoDS::Edge(copy.ModifiedShape(entry.edge)),
                                         TopoDS::Face(copy.ModifiedShape(entry.face)));
      }
      name();
      record.replace_shape(copy.Shape());
      record.sub_shape_ids.Clear();
      for (auto &sub : record.sub_shapes) {
        sub = copy.ModifiedShape(sub);
        record.sub_shape_ids.Add(sub);
      }
      return;
    }
  }
  BRep_Builder builder;
  for (const auto &entry : missing)
    builder.UpdateEdge(entry.edge, entry.curve, entry.face, BRep_Tool::Tolerance(entry.edge));
  name();
}

// Six words per relation: source shape, source id, source kind, relation,
// output id, output kind. Positions are transient transport, never names.
uint64_t naming_kind(const TopoDS_Shape &sub) {
  switch (sub.ShapeType()) {
  case TopAbs_FACE: return 0;
  case TopAbs_EDGE: return 1;
  case TopAbs_VERTEX: return 2;
  default: throw std::runtime_error("naming history contains a non-elementary shape");
  }
}

void naming_inventory(ShapeRecord &record) {
  if (record.inventory_complete) return;
  for (TopAbs_ShapeEnum kind : {TopAbs_FACE, TopAbs_EDGE, TopAbs_VERTEX}) {
    TopTools_IndexedMapOfShape found;
    TopExp::MapShapes(record.shape, kind, found);
    for (int i = 1; i <= found.Extent(); ++i) record.remember(found(i));
  }
  record.inventory_complete = true;
}

bool naming_contains(const ShapeRecord &record, const TopoDS_Shape &sub) {
  if (sub.IsNull()) return false;
  return record.sub_shape_ids.Contains(sub);
}

void naming_link(ShapeRecord &record, uint64_t shape, uint64_t input,
                 uint64_t kind, uint64_t relation, const TopoDS_Shape &output) {
  if (!naming_contains(record, output)) return;
  const uint64_t words[] = {shape, input, kind, relation,
                            record.remember(output), naming_kind(output)};
  record.naming_history.insert(record.naming_history.end(), words, words + 6);
}

void naming_deleted(ShapeRecord &record, uint64_t shape, uint64_t input,
                    uint64_t kind) {
  const uint64_t words[] = {shape, input, kind, 3, 0, 0};
  record.naming_history.insert(record.naming_history.end(), words, words + 6);
}

template <typename Builder>
void naming_operation(ShapeRecord &record, Builder &builder, uint64_t input,
                       const ShapeRecord &source, uint64_t copy = 0) {
  for (size_t i = 0; i < source.sub_shapes.size(); ++i) {
    const auto &sub = source.sub_shapes[i];
    // Low byte is the original subshape kind. Upper bytes qualify a pattern instance.
    const uint64_t kind = naming_kind(sub) | (copy << 8);
    const auto before = record.naming_history.size();
    for (TopTools_ListOfShape::Iterator it(builder.Modified(sub)); it.More(); it.Next())
      naming_link(record, input, i, kind, 1, it.Value());
    if (record.naming_history.size() == before && naming_contains(record, sub))
      naming_link(record, input, i, kind, 0, sub);
    // Generated descendants do not imply that the input itself survived.
    if (record.naming_history.size() == before) naming_deleted(record, input, i, kind);
    for (TopTools_ListOfShape::Iterator it(builder.Generated(sub)); it.More(); it.Next())
      naming_link(record, input, i, kind, 2, it.Value());
  }
}

// A boundary can survive directly, be split during compatibility matching,
// or generate several sides. Preserve all reported witnesses for each root.
template <typename Builder>
void name_sections(ShapeRecord &record, Builder &builder,
                   const std::vector<TopoDS_Edge> &edges, const FcOcctSegment *segments,
                   bool caps = true) {
  naming_inventory(record);
  for (size_t i = 0; i < edges.size(); ++i) {
    const auto link = [&](const TopoDS_Shape &source, uint64_t kind) {
      const auto before = record.naming_history.size();
      naming_link(record, 0, i, kind, 2, source);
      for (TopTools_ListOfShape::Iterator it(builder.Generated(source)); it.More(); it.Next())
        naming_link(record, 0, i, kind, 2, it.Value());
      for (TopTools_ListOfShape::Iterator it(builder.Modified(source)); it.More(); it.Next())
        naming_link(record, 0, i, kind, 2, it.Value());
      if (record.naming_history.size() == before) naming_deleted(record, 0, i, kind);
    };
    link(edges[i], 3);
    if (segments[i].kind == FC_OCCT_SEGMENT_CIRCLE || segments[i].kind == FC_OCCT_ELLIPSE ||
        segments[i].kind == FC_OCCT_CLOSED_SPLINE) continue;
    link(TopExp::FirstVertex(edges[i], true), 4);
    link(TopExp::LastVertex(edges[i], true), 5);
  }
  if (!caps) return;
  naming_link(record, 0, 0, 6, 2, builder.FirstShape());
  naming_link(record, 0, 1, 6, 2, builder.LastShape());
}

template <typename Sweep>
void naming_sweep(ShapeRecord &record, Sweep &sweep,
                  const std::vector<TopoDS_Edge> &edges, const FcOcctSegment *segments,
                  const std::vector<TopoDS_Face> &faces,
                  const size_t *loop_segment_counts, const size_t *region_loop_counts,
                  bool caps) {
  naming_inventory(record);
  for (size_t i = 0; i < edges.size(); ++i) {
    const auto produced = sweep.Shape(edges[i]);
    if (naming_contains(record, produced)) naming_link(record, 0, i, 3, 2, produced);
    else naming_deleted(record, 0, i, 3);
    naming_link(record, 0, i, 3, 2, sweep.FirstShape(edges[i]));
    naming_link(record, 0, i, 3, 2, sweep.LastShape(edges[i]));
    if (segments[i].kind == FC_OCCT_SEGMENT_CIRCLE || segments[i].kind == FC_OCCT_ELLIPSE ||
        segments[i].kind == FC_OCCT_CLOSED_SPLINE) continue;
    for (int end = 0; end < 2; ++end) {
      const auto vertex = end ? TopExp::LastVertex(edges[i], true)
                              : TopExp::FirstVertex(edges[i], true);
      const auto output = sweep.Shape(vertex);
      if (naming_contains(record, output)) naming_link(record, 0, i, 4 + end, 2, output);
      else naming_deleted(record, 0, i, 4 + end);
      naming_link(record, 0, i, 4 + end, 2, sweep.FirstShape(vertex));
      naming_link(record, 0, i, 4 + end, 2, sweep.LastShape(vertex));
    }
  }
  if (!caps) return;
  size_t loop = 0, segment = 0;
  for (size_t r = 0; r < faces.size(); ++r) {
    const TopoDS_Shape cap[] = {sweep.FirstShape(faces[r]), sweep.LastShape(faces[r])};
    for (size_t end = 0; end < 2; ++end) {
      naming_link(record, 0, end, 6, 2, cap[end]);
      if (faces.size() > 1) {
        for (size_t i = 0; i < loop_segment_counts[loop]; ++i)
          naming_link(record, 0, segment + i, 7, 2, cap[end]);
      }
    }
    for (size_t i = 0; i < region_loop_counts[r]; ++i)
      segment += loop_segment_counts[loop++];
  }
}

void write_error(FcOcctError *out, const std::string &message);

// Containers may nest, but cannot hide free lower dimensions beside their solids.
bool has_free_shapes(const TopoDS_Shape &shape) {
  if (shape.ShapeType() == TopAbs_SOLID) return false;
  if (shape.ShapeType() != TopAbs_COMPOUND && shape.ShapeType() != TopAbs_COMPSOLID)
    return true;
  for (TopoDS_Iterator it(shape); it.More(); it.Next())
    if (has_free_shapes(it.Value())) return true;
  return false;
}

// The fixed binormal puts each path-wise row of control points in
// a plane. Helical rows leave that plane. Keep the existing integration
// for those surfaces, including after a boolean or an archive restore.
static bool planar_row(const Geom_BSplineSurface &patch, bool along_v) {
  const int n = along_v ? patch.NbVPoles() : patch.NbUPoles();
  const auto pole = [&](int i) { return along_v ? patch.Pole(1, i) : patch.Pole(i, 1); };
  const auto origin = pole(1);
  gp_Vec base, normal;
  for (int i = 2; i <= n; ++i) {
    const gp_Vec offset(origin, pole(i));
    if (offset.SquareMagnitude() > base.SquareMagnitude()) base = offset;
  }
  if (base.Magnitude() <= Precision::Confusion()) return true;
  base.Normalize();
  for (int i = 2; i <= n; ++i) {
    const auto candidate = base.Crossed(gp_Vec(origin, pole(i)));
    if (candidate.SquareMagnitude() > normal.SquareMagnitude()) normal = candidate;
  }
  if (normal.Magnitude() <= Precision::Confusion()) return true;
  normal.Normalize();
  for (int i = 2; i <= n; ++i)
    if (std::abs(normal.Dot(gp_Vec(origin, pole(i)))) > Precision::Confusion()) return false;
  return true;
}

// Intersecting a spline extrusion with oblique planes can replace both
// end curves. Its side still carries the original cubic as a basis curve.
bool has_sweep_knots(const TopoDS_Shape &shape) {
  for (TopExp_Explorer it(shape, TopAbs_FACE); it.More(); it.Next()) {
    TopLoc_Location location;
    auto surface = BRep_Tool::Surface(TopoDS::Face(it.Current()), location);
    if (auto trim = Handle(Geom_RectangularTrimmedSurface)::DownCast(surface))
      surface = trim->BasisSurface();
    if (auto patch = Handle(Geom_BSplineSurface)::DownCast(surface)) {
      if ((patch->NbUKnots() > 2 && planar_row(*patch, false)) ||
          (patch->NbVKnots() > 2 && planar_row(*patch, true))) return true;
    }
    const auto swept = Handle(Geom_SweptSurface)::DownCast(surface);
    if (swept.IsNull()) continue;
    auto curve = swept->BasisCurve();
    if (auto trim = Handle(Geom_TrimmedCurve)::DownCast(curve))
      curve = trim->BasisCurve();
    const auto spline = Handle(Geom_BSplineCurve)::DownCast(curve);
    if (spline.IsNull() || spline->Degree() != 3 || spline->IsRational() ||
        spline->NbKnots() < 3 || spline->Multiplicity(1) != 4) continue;
    bool simple = spline->Multiplicity(spline->NbKnots()) == 4;
    for (int knot = 2; simple && knot < spline->NbKnots(); ++knot)
      simple = spline->Multiplicity(knot) == 1;
    if (simple) return true;
  }
  return false;
}

TopoDS_Shape split_for_measurement(ShapeUpgrade_ShapeDivide &divide, const TopoDS_Shape &shape) {
  const bool changed = divide.Perform();
  if (!changed && divide.Status(ShapeExtend_OK)) return shape;
  if (!changed || divide.Status(ShapeExtend_FAIL) || divide.Result().IsNull())
    throw std::runtime_error("could not split a spline for measurement");
  return divide.Result();
}

// Fixed quadrature needs a smooth patch on each side of a C2 knot.
// Shape healing may change shared edges and tolerances. Only the private
// copy is disposable, the session shape and its naming map must stay intact.
TopoDS_Shape smooth_patches(const TopoDS_Shape &shape) {
  BRepBuilderAPI_Copy copy(shape, true, false);
  auto patches = copy.Shape();
  // Open shared seams before splitting at knots. Otherwise the divider
  // can lose a patch on a revolution or mis-trim a doubly closed tube
  // where the circular profile and periodic path both have a seam.
  for (TopExp_Explorer it(shape, TopAbs_FACE); it.More(); it.Next()) {
    TopLoc_Location location;
    auto surface = BRep_Tool::Surface(TopoDS::Face(it.Current()), location);
    if (auto trim = Handle(Geom_RectangularTrimmedSurface)::DownCast(surface))
      surface = trim->BasisSurface();
    const bool tube = surface->IsKind(STANDARD_TYPE(Geom_BSplineSurface)) &&
                      surface->IsUClosed() && surface->IsVClosed();
    if (!tube && !surface->IsKind(STANDARD_TYPE(Geom_SurfaceOfRevolution))) continue;
    ShapeUpgrade_ShapeDivideClosed seams(patches);
    patches = split_for_measurement(seams, patches);
    break;
  }
  ferritecad::DivideSmooth divide(patches);
  return split_for_measurement(divide, patches);
}

// A fillet on a stretched solid can be an extrusion represented at a
// higher spline degree. Equal weights and identical translations along
// all control rows keep the surface linear in space along the sweep.
bool translated_rows(const Geom_BSplineSurface &patch, bool along_v) {
  const int rows = along_v ? patch.NbUPoles() : patch.NbVPoles();
  const int columns = along_v ? patch.NbVPoles() : patch.NbUPoles();
  const auto pole = [&](int r, int c) { return along_v ? patch.Pole(r, c) : patch.Pole(c, r); };
  const auto weight = [&](int r, int c) { return along_v ? patch.Weight(r, c) : patch.Weight(c, r); };
  const gp_Vec span(pole(1, 1), pole(1, columns));
  if (span.Magnitude() <= Precision::Confusion()) return false;
  const auto direction = span.Normalized();
  double previous = 0.;
  for (int c = 2; c <= columns; ++c) {
    const gp_Vec delta(pole(1, 1), pole(1, c));
    const double distance = delta.Dot(direction);
    if (distance < previous || delta.Crossed(direction).Magnitude() > 1.e-10) return false;
    previous = distance;
    for (int r = 1; r <= rows; ++r) {
      if (weight(r, c) != weight(r, 1) ||
          (gp_Vec(pole(r, 1), pole(r, c)) - delta).Magnitude() > 1.e-10) return false;
    }
  }
  return true;
}

// Straight in one parameter direction.
bool has_straight_generators(const BRepAdaptor_Surface &surface) {
  switch (surface.GetType()) {
  case GeomAbs_Plane:
  case GeomAbs_Cylinder:
  case GeomAbs_Cone:
  case GeomAbs_SurfaceOfExtrusion:
    return true;
  case GeomAbs_BSplineSurface: {
    if ((surface.UDegree() == 1 && surface.NbUPoles() == 2) ||
        (surface.VDegree() == 1 && surface.NbVPoles() == 2)) return true;
    const auto patch = surface.BSpline();
    return translated_rows(*patch, true) || translated_rows(*patch, false);
  }
  default:
    return false;
  }
}

// Four sides along the parameter lines, including seams and poles.
bool covers_parameter_rectangle(const TopoDS_Face &face) {
  int sides = 0;
  for (TopExp_Explorer it(face, TopAbs_EDGE); it.More(); it.Next(), ++sides) {
    double first, last;
    auto curve = BRep_Tool::CurveOnSurface(TopoDS::Edge(it.Current()), face, first, last);
    if (auto trim = Handle(Geom2d_TrimmedCurve)::DownCast(curve)) curve = trim->BasisCurve();
    const auto line = Handle(Geom2d_Line)::DownCast(curve);
    if (line.IsNull()) return false;
    const auto &d = line->Direction();
    if (std::min(std::abs(d.X()), std::abs(d.Y())) > Precision::Angular()) return false;
  }
  return sides == 4;
}

// A coordinate on a straight generator is linear, so these faces attain
// their extrema on the boundary. The box of a sphere or torus over a
// parameter rectangle has a closed form. AddOptimal on the whole face
// folds the spline search margin into its coordinates. Remove that gap
// while it still belongs to the local box. Other faces keep the search.
Bnd_Box measurement_bounds(const TopoDS_Shape &body) {
  Bnd_Box bounds;
  for (TopExp_Explorer it(body, TopAbs_FACE); it.More(); it.Next()) {
    const auto &face = TopoDS::Face(it.Current());
    const BRepAdaptor_Surface surface(face);
    const auto type = surface.GetType();
    Bnd_Box local;
    if (has_straight_generators(surface)) {
      for (TopExp_Explorer edges(face, TopAbs_EDGE); edges.More(); edges.Next()) {
        const auto &edge = TopoDS::Edge(edges.Current());
        if (BRep_Tool::Degenerated(edge) || !BRep_Tool::IsGeometric(edge)) continue;
        BndLib_Add3dCurve::AddOptimal(BRepAdaptor_Curve(edge), 0., local);
      }
    } else if ((type == GeomAbs_Sphere || type == GeomAbs_Torus) &&
               covers_parameter_rectangle(face)) {
      BndLib_AddSurface::AddOptimal(surface, 0., local);
    } else {
      // On another closed surface the seams alone miss extrema. Use the
      // surface box unless a real trim cuts it.
      TopExp_Explorer edges(face, TopAbs_EDGE);
      for (; edges.More(); edges.Next()) {
        const auto &edge = TopoDS::Edge(edges.Current());
        if (!BRep_Tool::Degenerated(edge) && !BRepTools::IsReallyClosed(edge, face)) break;
      }
      if (!edges.More()) BndLib_AddSurface::AddOptimal(surface, 0., local);
    }
    if (local.IsVoid()) {
      BRepBndLib::AddOptimal(face, bounds, false, false);
    } else {
      local.SetGap(0.);
      bounds.Add(local);
    }
  }
  return bounds;
}

// After unequal scaling a circular wall is a rational quadratic patch.
// Fixed-order integration can move its centroid enough to displace a
// subsequent inverse scale. Inspect the geometry so restored solids use
// exactly the same rule as newly built ones.
bool has_conic_patches(const TopoDS_Shape &shape) {
  for (TopExp_Explorer it(shape, TopAbs_FACE); it.More(); it.Next()) {
    const BRepAdaptor_Surface surface(TopoDS::Face(it.Current()));
    if (surface.GetType() == GeomAbs_BSplineSurface &&
        (surface.UDegree() == 2 || surface.VDegree() == 2) &&
        (surface.IsURational() || surface.IsVRational())) return true;
  }
  return false;
}

void volume_properties(const TopoDS_Shape &patches, GProp_GProps &props) {
  if (has_conic_patches(patches))
    BRepGProp::VolumeProperties(patches, props, 1.e-11);
  else
    BRepGProp::VolumeProperties(patches, props);
}

// Fixed-order quadrature can miss the varying speed of an elliptical edge.
double measured_area(const TopoDS_Shape &shape) {
  GProp_GProps props;
  if (has_conic_patches(shape))
    BRepGProp::SurfaceProperties(shape, props, 1.e-11);
  else
    BRepGProp::SurfaceProperties(shape, props);
  double area = props.Mass();
  for (TopExp_Explorer it(shape, TopAbs_FACE); it.More(); it.Next()) {
    const auto &face = TopoDS::Face(it.Current());
    const BRepAdaptor_Surface surface(face);
    if (surface.GetType() != GeomAbs_SurfaceOfExtrusion || !covers_parameter_rectangle(face))
      continue;
    for (TopExp_Explorer edges(face, TopAbs_EDGE); edges.More(); edges.Next()) {
      const BRepAdaptor_Curve curve(TopoDS::Edge(edges.Current()));
      if (curve.GetType() != GeomAbs_Ellipse ||
          !curve.Ellipse().Axis().Direction().IsParallel(surface.Direction(), Precision::Angular()))
        continue;
      GProp_GProps side;
      BRepGProp::SurfaceProperties(face, side);
      area += GCPnts_AbscissaPoint::Length(curve, 1.e-11) *
              (surface.LastVParameter() - surface.FirstVParameter()) - side.Mass();
      break;
    }
  }
  return area;
}

double volume_integral(const TopoDS_Shape &shape) {
  GProp_GProps properties;
  volume_properties(has_sweep_knots(shape) ? smooth_patches(shape) : shape, properties);
  return properties.Mass();
}

ResultProperties result_properties(const TopoDS_Shape &shape, bool geometry, bool volumes,
                                   ferritecad::VolumeIntegral integrate = volume_integral) {
  ResultProperties facts;
  facts.geometry_checked = geometry;
  facts.volumes_checked = volumes;
  facts.null_shape = shape.IsNull();
  if (facts.null_shape) return facts;
  TopTools_IndexedMapOfShape solids;
  TopExp::MapShapes(shape, TopAbs_SOLID, solids);
  facts.count = static_cast<size_t>(solids.Extent());
  facts.free_shapes = has_free_shapes(shape);
  if (volumes) facts.minimum_volume = std::numeric_limits<double>::infinity();
  for (int i = 1; i <= solids.Extent(); ++i) {
    // Parallelize within one solid. Keep geometric checks and the order of integration.
    if (geometry && !BRepCheck_Analyzer(solids(i), Standard_True, Standard_True).IsValid())
      facts.valid = false;
    if (volumes) {
      const double volume = integrate(solids(i));
      facts.member_volumes.push_back(volume);
      facts.volume += volume;
      if (!std::isfinite(volume)) facts.minimum_volume =
          std::numeric_limits<double>::quiet_NaN();
      else if (volume < facts.minimum_volume) facts.minimum_volume = volume;
    }
  }
  return facts;
}

// Member indices follow the same unique solid traversal used by Shell.
double input_volume(ShapeRecord &record, ferritecad::VolumeIntegral integrate, int member = 0) {
  if (!record.properties || !record.properties->volumes_checked) {
    record.properties = result_properties(record.shape, false, true, integrate);
  }
  const auto &facts = *record.properties;
  if (member > 0) return facts.member_volumes.at(static_cast<size_t>(member - 1));
  if (!facts.free_shapes) return facts.volume;
  // Imported shapes may also contain loose faces. Preserve the whole-shape
  // integral used for these inputs, including its contribution from those faces.
  if (!record.unrestricted_volume) {
    record.unrestricted_volume = integrate(record.shape);
  }
  return *record.unrestricted_volume;
}

FcOcctStatus check_result(const ResultProperties &facts, const std::string &operation,
    FcOcctError *error, const std::string &invalid = "") {
  if (facts.null_shape) {
    write_error(error, "the " + operation + " returned a null shape");
    return FC_OCCT_KERNEL;
  }
  if (facts.free_shapes) {
    write_error(error, "the kernel returned free shapes outside its solids");
    return FC_OCCT_KERNEL;
  }
  if (facts.count == 0) {
    write_error(error, "the " + operation + " result is empty and contains no solid");
    return FC_OCCT_UNSUPPORTED;
  }
  if (!std::isfinite(facts.minimum_volume) || facts.minimum_volume <= 0.) {
    write_error(error, "solid volume must be finite and positive");
    return FC_OCCT_KERNEL;
  }
  if (!facts.valid) {
    write_error(error, invalid.empty() ? "the kernel returned an invalid solid" : invalid);
    return FC_OCCT_KERNEL;
  }
  return FC_OCCT_OK;
}

FcOcctStatus checked_result(ShapeRecord &record, const std::string &operation,
    bool geometry, FcOcctError *error,
    const std::string &invalid = "") {
  record.properties = result_properties(record.shape, geometry, true);
  return check_result(*record.properties, operation, error, invalid);
}


void name_limited_sweep(ShapeRecord &record, BRepPrimAPI_MakePrism &prism,
    BRepAlgoAPI_BuilderAlgo &split, const TopTools_IndexedMapOfShape &ends,
    const std::vector<TopoDS_Edge> &edges, const FcOcctSegment *segments,
    const std::vector<TopoDS_Face> &faces, const size_t *loops, const size_t *regions) {
  auto sweep = prism.Prism();
  ShapeRecord source;
  source.replace_shape(prism.Shape());
  naming_sweep(source, sweep, edges, segments, faces, loops, regions, true);
  for (size_t i = 0; i < source.naming_history.size(); i += 6) {
    const auto *row = source.naming_history.data() + i;
    if (row[3] == 3 || row[2] == 7 || (row[2] == 6 && row[1] == 1)) continue;
    const auto &sub = source.sub_shapes[row[4]];
    naming_link(record, 0, row[1], row[2], 2, sub);
    for (TopTools_ListOfShape::Iterator it(split.Modified(sub)); it.More(); it.Next())
      naming_link(record, 0, row[1], row[2], 2, it.Value());
    if (row[2] < 6) {
      for (TopTools_ListOfShape::Iterator it(split.Generated(sub)); it.More(); it.Next())
        if (naming_kind(it.Value()) == naming_kind(sub) + 1)
          naming_link(record, 0, row[1], row[2], 2, it.Value());
    }
  }
  for (int i = 1; i <= ends.Extent(); ++i)
    naming_link(record, 0, 1, 6, 2, ends(i));
  // A periodic end surface may split one region's cap at its seam. Forward
  // the actual outer-curve witnesses incident on every cap, including the
  // start cap, without assuming that two caps means one region and vice versa.
  TopTools_IndexedMapOfShape caps;
  const size_t history_size = record.naming_history.size();
  for (size_t i = 0; i < history_size; i += 6) {
    const auto *row = record.naming_history.data() + i;
    if (row[2] == 6 && row[3] == 2) caps.Add(record.sub_shapes[row[4]]);
  }
  if (caps.Extent() <= 2) return;
  std::vector<size_t> outer_curves;
  size_t loop = 0, segment = 0;
  for (size_t r = 0; r < faces.size(); ++r) {
    for (size_t k = 0; k < loops[loop]; ++k) outer_curves.push_back(segment + k);
    for (size_t i = 0; i < regions[r]; ++i) segment += loops[loop++];
  }
  for (int c = 1; c <= caps.Extent(); ++c) {
    TopTools_IndexedMapOfShape boundary;
    TopExp::MapShapes(caps(c), TopAbs_EDGE, boundary);
    naming_link(record, 0, UINT64_MAX, 7, 2, caps(c));
    for (const auto curve : outer_curves) {
      bool incident = false;
      for (size_t i = 0; i < history_size; i += 6) {
        const auto *row = record.naming_history.data() + i;
        if (row[1] == curve && row[2] == 3 && row[3] == 2 && row[5] == 1)
          incident |= boundary.Contains(record.sub_shapes[row[4]]);
      }
      if (incident) naming_link(record, 0, curve, 7, 2, caps(c));
    }
  }
}

// A split keeps provenance from the prism; the cutting surface only supplies
// the end cap. No auxiliary shape becomes a naming input.
FcOcctStatus up_to_surface(ShapeRecord &record, const TopoDS_Shape &input,
    const TopoDS_Face &until, const gp_Ax3 &frame, double sign,
    const std::vector<TopoDS_Edge> &edges, const FcOcctSegment *segments,
    const std::vector<TopoDS_Face> &faces, const size_t *loops, const size_t *regions,
    FcOcctError *error, const Message_ProgressRange &progress) {
  const gp_Dir direction(gp_Vec(frame.Direction()) * sign);
  gp_Trsf local;
  local.SetTransformation(gp_Ax3(frame.Location(), direction, frame.XDirection()));
  Bnd_Box bounds;
  const BRepAdaptor_Surface surface(until);
  double length = 1.;
  if (surface.GetType() == GeomAbs_Plane) {
    BRepBndLib::AddOptimal(input.Moved(TopLoc_Location(local)), bounds, false, false);
    double x0, y0, z0, x1, y1, z1;
    bounds.Get(x0, y0, z0, x1, y1, z1);
    const gp_Pln plane = surface.Plane().Transformed(local);
    const gp_Dir n = plane.Axis().Direction();
    if (std::abs(n.Z()) > Precision::Angular()) {
      const double c = gp_Vec(plane.Location().XYZ()).Dot(gp_Vec(n));
      // An interval bound sizes the auxiliary prism; only the split decides coverage.
      length += std::max(0., (c - std::min(n.X()*x0, n.X()*x1)
                                  - std::min(n.Y()*y0, n.Y()*y1)) / n.Z());
      if (n.Z() < 0.)
        length = 1. + std::max(0., (c - std::max(n.X()*x0, n.X()*x1)
                                      - std::max(n.Y()*y0, n.Y()*y1)) / n.Z());
    }
  } else {
    BRepBndLib::Add(until.Moved(TopLoc_Location(local)), bounds, false);
    if (!bounds.IsVoid() && !bounds.IsOpenZmax()) {
      double x0, y0, z0, x1, y1, z1;
      bounds.Get(x0, y0, z0, x1, y1, z1);
      length += std::max(0., z1);
    } else {
      bounds.SetVoid();
      BRepPrimAPI_MakePrism infinite(input, direction, false);
      BRepAlgoAPI_Common intersection;
      TopTools_ListOfShape arguments, tools;
      arguments.Append(infinite.Shape()); tools.Append(until);
      intersection.SetArguments(arguments); intersection.SetTools(tools);
      intersection.SetNonDestructive(true);
      intersection.Build(progress);
      if (!intersection.IsDone()) {
        write_error(error, "cannot bound the end surface intersection");
        return FC_OCCT_KERNEL;
      }
      BRepBndLib::AddOptimal(intersection.Shape().Moved(TopLoc_Location(local)),
                            bounds, false, false);
      if (bounds.IsVoid() || bounds.IsOpenZmax()) {
        write_error(error, "end surface does not cover the profile ahead of the sketch plane");
        return FC_OCCT_INVALID_INPUT;
      }
      double x0, y0, z0, x1, y1, z1;
      bounds.Get(x0, y0, z0, x1, y1, z1);
      length += std::max(0., z1);
    }
  }
  if (!std::isfinite(length) || Precision::IsInfinite(length)) {
    write_error(error, "end surface does not cover the profile ahead of the sketch plane");
    return FC_OCCT_INVALID_INPUT;
  }
  BRepPrimAPI_MakePrism prism(input, gp_Vec(direction) * length);
  TopTools_ListOfShape objects, tools;
  objects.Append(prism.Shape()); tools.Append(until);
  BRepAlgoAPI_Splitter split;
  split.SetArguments(objects); split.SetTools(tools);
  split.SetNonDestructive(true);
  split.Build(progress);
  if (!split.IsDone()) {
    write_error(error, "cannot split the extrusion at its end surface");
    return FC_OCCT_KERNEL;
  }
  auto sweep = prism.Prism();
  // Separate regions sweep into separate solids, as with Blind. Every solid
  // holding a start cap must end at the surface before the auxiliary far cap.
  TopTools_IndexedMapOfShape selected;
  bool uncovered = false;
  for (TopExp_Explorer solid(split.Shape(), TopAbs_SOLID); solid.More(); solid.Next()) {
    TopTools_IndexedMapOfShape members;
    TopExp::MapShapes(solid.Current(), TopAbs_FACE, members);
    bool start = false, far_cap = false;
    for (const auto &face : faces) {
      start |= members.Contains(sweep.FirstShape(face));
      far_cap |= members.Contains(sweep.LastShape(face));
      for (TopTools_ListOfShape::Iterator it(split.Modified(sweep.LastShape(face)));
           it.More(); it.Next()) far_cap |= members.Contains(it.Value());
    }
    if (start && far_cap) uncovered = true;
    else if (start) selected.Add(solid.Current());
  }
  if (uncovered || selected.IsEmpty()) {
    write_error(error, "end surface does not cover the profile ahead of the sketch plane");
    return FC_OCCT_INVALID_INPUT;
  }
  if (selected.Extent() == 1) {
    record.replace_shape(selected(1));
  } else {
    TopoDS_Compound compound;
    BRep_Builder builder;
    builder.MakeCompound(compound);
    for (int i = 1; i <= selected.Extent(); ++i) builder.Add(compound, selected(i));
    record.replace_shape(compound);
  }
  TopTools_IndexedMapOfShape cell_faces;
  TopExp::MapShapes(record.shape, TopAbs_FACE, cell_faces);
  for (const auto &face : faces) {
    if (!cell_faces.Contains(sweep.FirstShape(face))) {
      write_error(error, "end surface does not cover the profile ahead of the sketch plane");
      return FC_OCCT_INVALID_INPUT;
    }
  }
  const auto status = checked_result(record, "extrusion to the end surface", true,
      error, "extrusion to the end surface is not a valid solid");
  if (status != FC_OCCT_OK) return status;
  TopTools_IndexedMapOfShape ends;
  ends.Add(until);
  for (const auto &part : split.Modified(until)) ends.Add(part);
  prepare_result(record, {until}, [&] {
    naming_inventory(record);
    name_limited_sweep(record, prism, split, ends, edges, segments, faces, loops, regions);
  });
  return FC_OCCT_OK;
}

// A cap can acquire new topological identity at a coincident target boundary.
void add_survivors(BRepAlgoAPI_BuilderAlgo &split, const TopoDS_Shape &source,
                   TopTools_IndexedMapOfShape &set) {
  set.Add(source);
  for (const auto &modified : split.Modified(source)) set.Add(modified);
}

constexpr const char *next_coverage = "nothing next ahead of the sketch plane covers the profile";

FcOcctStatus up_to_next(ShapeRecord &record, const TopoDS_Shape &input,
    const TopoDS_Shape &target, const gp_Ax3 &frame, double sign,
    const std::vector<TopoDS_Edge> &edges, const FcOcctSegment *segments,
    const std::vector<TopoDS_Face> &faces, const size_t *loops, const size_t *regions,
    FcOcctError *error, const Message_ProgressRange &progress) {
  const gp_Dir dir(gp_Vec(frame.Direction()) * sign);
  gp_Trsf local;
  local.SetTransformation(gp_Ax3(frame.Location(), dir, frame.XDirection()));
  Bnd_Box bounds;
  BRepBndLib::AddOptimal(target.Moved(TopLoc_Location(local)), bounds, false, false);
  double x0, y0, z0, x1, y1, z1;
  bounds.Get(x0, y0, z0, x1, y1, z1);
  constexpr double far_margin_mm = 1.;
  BRepPrimAPI_MakePrism prism(input, gp_Vec(dir) * (std::max(0., z1) + far_margin_mm));
  TopTools_ListOfShape arguments, tools;
  arguments.Append(prism.Shape());
  tools.Append(target);
  BRepAlgoAPI_BooleanOperation inside, outside;
  inside.SetOperation(BOPAlgo_COMMON);
  outside.SetOperation(BOPAlgo_CUT);
  BRepAlgoAPI_BooleanOperation *owner = nullptr;
  TopTools_IndexedMapOfShape selected;
  bool uncovered = false;
  auto sweep = prism.Prism();
  for (auto *side : {&inside, &outside}) {
    side->SetArguments(arguments);
    side->SetTools(tools);
    side->SetNonDestructive(true);
    side->Build(progress);
    if (!side->IsDone()) {
      write_error(error, "cannot split the prism at the target boundary");
      return FC_OCCT_KERNEL;
    }
    TopTools_IndexedMapOfShape starts, far_caps;
    for (const auto &face : faces) {
      add_survivors(*side, sweep.FirstShape(face), starts);
      add_survivors(*side, sweep.LastShape(face), far_caps);
    }
    for (TopExp_Explorer solid(side->Shape(), TopAbs_SOLID); solid.More(); solid.Next()) {
      bool start = false, touches_far = false;
      for (TopExp_Explorer f(solid.Current(), TopAbs_FACE); f.More(); f.Next()) {
        start |= starts.Contains(f.Current());
        touches_far |= far_caps.Contains(f.Current());
      }
      if (!start) continue;
      if (owner && owner != side) {
        write_error(error, "the profile starts partly inside and partly outside the target");
        return FC_OCCT_INVALID_INPUT;
      }
      owner = side;
      selected.Add(solid.Current());
      uncovered |= touches_far;
    }
  }
  if (uncovered || selected.IsEmpty()) {
    write_error(error, next_coverage);
    return FC_OCCT_INVALID_INPUT;
  }
  TopoDS_Compound pieces;
  BRep_Builder builder;
  builder.MakeCompound(pieces);
  for (int i = 1; i <= selected.Extent(); ++i) builder.Add(pieces, selected(i));
  record.replace_shape(selected.Extent() == 1 ? selected(1) : TopoDS_Shape(pieces));
  TopTools_IndexedMapOfShape cell_faces;
  TopExp::MapShapes(record.shape, TopAbs_FACE, cell_faces);
  for (const auto &face : faces) {
    const auto start = sweep.FirstShape(face);
    if (cell_faces.Contains(start)) continue;
    TopTools_ListOfShape fragments;
    for (const auto &part : owner->Modified(start))
      if (cell_faces.Contains(part)) fragments.Append(part);
    if (fragments.IsEmpty()) {
      write_error(error, next_coverage);
      return FC_OCCT_INVALID_INPUT;
    }
    TopTools_ListOfShape caps;
    caps.Append(start);
    BRepAlgoAPI_BooleanOperation missing;
    missing.SetOperation(BOPAlgo_CUT);
    missing.SetArguments(caps);
    missing.SetTools(fragments);
    missing.SetNonDestructive(true);
    missing.Build(progress);
    if (!missing.IsDone()) {
      write_error(error, "cannot verify the split of the starting cap");
      return FC_OCCT_KERNEL;
    }
    if (TopExp_Explorer(missing.Shape(), TopAbs_FACE).More()) {
      write_error(error, next_coverage);
      return FC_OCCT_INVALID_INPUT;
    }
  }
  TopTools_IndexedMapOfShape prism_faces, boundary, ends;
  for (TopExp_Explorer f(prism.Shape(), TopAbs_FACE); f.More(); f.Next())
    add_survivors(*owner, f.Current(), prism_faces);
  for (TopExp_Explorer f(target, TopAbs_FACE); f.More(); f.Next())
    add_survivors(*owner, f.Current(), boundary);
  for (TopExp_Explorer f(record.shape, TopAbs_FACE); f.More(); f.Next()) {
    if (prism_faces.Contains(f.Current())) continue;
    if (!boundary.Contains(f.Current())) {
      write_error(error, "the split returned an end face without target history");
      return FC_OCCT_KERNEL;
    }
    std::string reason;
    const auto status = next_boundary::check_patch(TopoDS::Face(f.Current()), dir, reason);
    if (status != FC_OCCT_OK) {
      write_error(error, reason);
      return status;
    }
    ends.Add(f.Current());
  }
  const auto checked = checked_result(record, "up to next extrusion", true, error);
  if (checked != FC_OCCT_OK) return checked;
  prepare_result(record, {target}, [&] {
    naming_inventory(record);
    name_limited_sweep(record, prism, *owner, ends, edges, segments, faces, loops, regions);
  });
  return FC_OCCT_OK;
}

/// Consults the caller's cancellation callback.
///
/// Wired into every algorithm that accepts a progress range. Whether an
/// algorithm actually polls it is the algorithm's business; see the note on
/// fc_occt_extrude in the header for what a prism does.
class CancelIndicator : public Message_ProgressIndicator {
public:
  CancelIndicator(FcOcctCancelFn callback, void *context)
      : myCallback(callback), myContext(context) {}

  bool UserBreak() override {
    myPolls.fetch_add(1, std::memory_order_relaxed);
    return myCallback != nullptr && myCallback(myContext) != 0;
  }

  void Show(const Message_ProgressScope &, const bool) override {}

  int Polls() const { return myPolls.load(std::memory_order_relaxed); }

private:
  FcOcctCancelFn myCallback = nullptr;
  void *myContext = nullptr;
  std::atomic<int> myPolls{0};
};

void write_error(FcOcctError *out_error, const std::string &message) {
  if (out_error == nullptr) {
    return;
  }
  const size_t limit = FC_OCCT_ERROR_CAPACITY - 1;
  const size_t length = message.size() < limit ? message.size() : limit;
  std::memcpy(out_error->message, message.data(), length);
  out_error->message[length] = '\0';
}

bool cancelled(FcOcctCancelFn callback, void *context) {
  return callback != nullptr && callback(context) != 0;
}

/// Describes an Open CASCADE failure, on either side of the 8.0 boundary.
///
/// Open CASCADE 8.0 reparented Standard_Failure from Standard_Transient to
/// std::exception: DynamicType() no longer exists and GetMessageString() is
/// deprecated in favour of what(). Both spellings are kept rather than picking
/// the newer one, because a contributor's installed Open CASCADE is not
/// necessarily the pinned one.
std::string describe(const Standard_Failure &failure) {
#if OCC_VERSION_HEX >= 0x080000
  const char *text = failure.what();
  return text != nullptr && text[0] != '\0'
             ? std::string("Open CASCADE raised ") + text
             : std::string("Open CASCADE raised an unnamed failure");
#else
  std::string message = "Open CASCADE raised ";
  message += failure.DynamicType()->Name();
  const char *detail = failure.GetMessageString();
  if (detail != nullptr && detail[0] != '\0') {
    message += ": ";
    message += detail;
  }
  return message;
#endif
}

/// Runs `body`, converting anything it throws into a status code.
template <typename Body>
FcOcctStatus guarded(FcOcctError *out_error, Body body) noexcept {
  try {
    return body();
  } catch (const Standard_Failure &failure) {
    write_error(out_error, describe(failure));
    return FC_OCCT_KERNEL;
  } catch (const std::exception &error) {
    write_error(out_error, std::string("the bridge failed: ") + error.what());
    return FC_OCCT_KERNEL;
  } catch (...) {
    // Nothing is known about this, so nothing is claimed about it.
    write_error(out_error, "the bridge threw an exception of unknown type");
    return FC_OCCT_INTERNAL;
  }
}

bool finite3(const double v[3]) {
  return std::isfinite(v[0]) && std::isfinite(v[1]) && std::isfinite(v[2]);
}

double dot3(const double a[3], const double b[3]) {
  return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
}

/// Removes shapes registered by an import unless its bytes reached the caller.
class ImportShapes {
public:
  explicit ImportShapes(FcOcctSession *session) : mySession(session) {}

  ImportShapes(const ImportShapes &) = delete;
  ImportShapes &operator=(const ImportShapes &) = delete;

  ~ImportShapes() {
    if (myCommitted) {
      return;
    }
    for (uint64_t id : myIds) {
      mySession->shapes.erase(id);
    }
  }

  void remember(uint64_t id) { myIds.push_back(id); }
  void commit() { myCommitted = true; }

private:
  FcOcctSession *mySession;
  std::vector<uint64_t> myIds;
  bool myCommitted = false;
};

/// Appends a little-endian value to a byte buffer.
template <typename T>
void put(std::vector<uint8_t> &out, T value) {
  static_assert(std::is_integral<T>::value && std::is_unsigned<T>::value,
                "put<T> accepts unsigned integers or its double specialisation");
  for (std::size_t byte = 0; byte < sizeof(T); ++byte) {
    out.push_back(static_cast<uint8_t>(value & static_cast<T>(0xFFu)));
    value >>= 8;
  }
}

template <>
void put<double>(std::vector<uint8_t> &out, double value) {
  static_assert(sizeof(double) == sizeof(uint64_t), "the wire format uses f64");
  static_assert(std::numeric_limits<double>::is_iec559,
                "the wire format uses IEEE-754 f64");
  uint64_t bits = 0;
  std::memcpy(&bits, &value, sizeof(bits));
  put<uint64_t>(out, bits);
}

/// Appends a UTF-8 string with a 32-bit length in front of it.
void put_text(std::vector<uint8_t> &out, const std::string &text) {
  put<uint32_t>(out, static_cast<uint32_t>(text.size()));
  out.insert(out.end(), text.begin(), text.end());
}

/// A label's name as UTF-8, or empty.
std::string label_name(const TDF_Label &label) {
  Handle(TDataStd_Name) attribute;
  if (!label.FindAttribute(TDataStd_Name::GetID(), attribute)) {
    return std::string();
  }
  // Standard_False keeps this UTF-8 rather than collapsing to ASCII, which
  // the corpus's Cyrillic and Japanese names would not survive.
  return TCollection_AsciiString(attribute->Get(), Standard_False).ToCString();
}

/// Splits Open CASCADE's own check report into stage-tagged diagnostics.
///
/// `IFSelect_CountByItem` groups by message and marks each line `F:` or `W:`.
/// The words "fail" and "warning" never appear, which is a trap worth naming
/// because a parser looking for them reports nothing wrong with a file that
/// carries three unresolved references.
void collect_diagnostics(const std::string &report, uint8_t stage,
                         std::vector<uint8_t> &out, uint32_t &count) {
  std::istringstream lines(report);
  std::string line;
  while (std::getline(lines, line)) {
    while (!line.empty() && (line.back() == '\r' || line.back() == ' ')) {
      line.pop_back();
    }
    const std::size_t tab = line.find('\t');
    if (tab == std::string::npos) {
      continue;
    }
    long repeats = 0;
    try {
      repeats = std::stol(line.substr(0, tab));
    } catch (const std::exception &) {
      continue;
    }
    if (repeats <= 0) {
      continue;
    }

    std::string message = line.substr(tab + 1);
    uint8_t severity;
    if (message.rfind("F:", 0) == 0) {
      severity = 1;
    } else if (message.rfind("W:", 0) == 0) {
      severity = 0;
    } else {
      continue;
    }
    message.erase(0, 2);

    // Open CASCADE writes either "TYPE: text" or bare text; the part before
    // the first colon names the entity when there is one.
    std::string entity;
    const std::size_t colon = message.find(':');
    if (colon != std::string::npos && colon > 0 &&
        message.find(' ') > colon) {
      entity = message.substr(0, colon);
      message.erase(0, colon + 1);
    }
    while (!message.empty() && message.front() == ' ') {
      message.erase(0, 1);
    }
    if (repeats > 1) {
      message = "Open CASCADE reported this " + std::to_string(repeats) +
                " times: " + message;
    }

    put<uint8_t>(out, stage);
    put<uint8_t>(out, severity);
    put_text(out, entity);
    put_text(out, message);
    ++count;
  }
}

/// Records something this bridge noticed, as opposed to something Open
/// CASCADE reported.
///
/// Stage 2 is FerriteCAD's own: neither reading nor building, but the check
/// that what was built can be identified. Folding it into either of the
/// kernel's stages would attribute this refusal to Open CASCADE, which read
/// the file without complaint.
void put_identity_diagnostic(std::vector<uint8_t> &out, uint32_t &count,
                             const std::string &entity,
                             const std::string &message) {
  put<uint8_t>(out, 2);  // identity
  put<uint8_t>(out, 1);  // fail
  put_text(out, entity);
  put_text(out, message);
  ++count;
}

/// Records invalid topology without discarding the definition Open CASCADE
/// transferred. Stage 3 lets callers distinguish this explicit partial import
/// from a transfer refusal and from FerriteCAD's source-identity checks.
void put_validation_diagnostic(std::vector<uint8_t> &out, uint32_t &count,
                               const std::string &entity,
                               const std::string &message) {
  put<uint8_t>(out, 3);  // validation
  put<uint8_t>(out, 1);  // fail
  put_text(out, entity);
  put_text(out, message);
  ++count;
}

}  // namespace

#include "between.hpp"
#include "perforated.hpp"
#include "round_mesh.hpp"
#include "thread.hpp"
#include "lip.hpp"
#include "print_detail.hpp"
#include "grid.hpp"
#include "joint.hpp"

namespace {
// Use the same boundary sampling for the viewport, exports and drawings.
// An explicit context is independent of CSF_MeshAlgo.
Handle(BRepMesh_Context) mesh_context(bool batch) {
  Handle(BRepMesh_Context) context = new BRepMesh_Context(IMeshTools_MeshAlgoType_Watson);
  context->SetEdgeDiscret(new thread_wall::ShoulderEdges);
  if (batch)
    context->SetFaceDiscret(new BRepMesh_FaceDiscret(new PerforatedFactory));
  else
    context->SetFaceDiscret(new BRepMesh_FaceDiscret(new ferritecad::SplineMeshFactory));
  return context;
}
}  // namespace

#include "drawing.hpp"

extern "C" {

const char *fc_occt_version(void) noexcept { return OCC_VERSION_COMPLETE; }

FcOcctStatus fc_occt_session_create(FcOcctSession **out_session,
                                    FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (out_session == nullptr) {
      write_error(out_error, "fc_occt_session_create needs somewhere to put "
                             "the session");
      return FC_OCCT_INVALID_INPUT;
    }
    *out_session = new FcOcctSession{{}, volume_integral};
    return FC_OCCT_OK;
  });
}

void fc_occt_session_destroy(FcOcctSession *session) noexcept { delete session; }

const uint8_t *fc_occt_bytes_data(const FcOcctBytes *bytes) noexcept {
  return bytes == nullptr ? nullptr : bytes->data.data();
}

size_t fc_occt_bytes_len(const FcOcctBytes *bytes) noexcept {
  return bytes == nullptr ? 0 : bytes->data.size();
}

void fc_occt_bytes_free(FcOcctBytes *bytes) noexcept { delete bytes; }

void fc_occt_mesh_view(const FcOcctMesh *mesh,
                       FcOcctMeshView *out_view) noexcept {
  if (out_view == nullptr) {
    return;
  }
  if (mesh == nullptr) {
    *out_view = FcOcctMeshView{};
    return;
  }
  out_view->positions = mesh->positions.data();
  out_view->normals = mesh->normals.data();
  out_view->vertex_count = mesh->positions.size() / 3;
  out_view->indices = mesh->indices.data();
  out_view->index_count = mesh->indices.size();
  out_view->face_shapes = mesh->face_shapes.data();
  out_view->face_first = mesh->face_first.data();
  out_view->face_index_count = mesh->face_index_count.data();
  out_view->face_count = mesh->face_shapes.size();
  out_view->edge_segments = mesh->edge_segments.data();
  out_view->edge_segment_count = mesh->edge_segments.size() / 2;
  out_view->edge_shapes = mesh->edge_shapes.data();
  out_view->edge_first_segment = mesh->edge_first.data();
  out_view->edge_segment_counts = mesh->edge_segment_count.data();
  out_view->edge_count = mesh->edge_shapes.size();
  out_view->vertex_occurrences = mesh->vertex_occurrences.data();
  out_view->vertex_occurrence_count = mesh->vertex_occurrences.size();
  out_view->vertex_shapes = mesh->vertex_shapes.data();
  out_view->vertex_first = mesh->vertex_first.data();
  out_view->vertex_occurrence_counts = mesh->vertex_occurrence_count.data();
  out_view->topological_vertex_count = mesh->vertex_shapes.size();
}

void fc_occt_mesh_free(FcOcctMesh *mesh) noexcept { delete mesh; }

// Build wires for one plane. History uses the flat segment order, including
// across successive calls for the sections of a loft.
static FcOcctStatus profile_wires(const FcOcctPlane *plane, const FcOcctSegment *segments,
    size_t segment_count, const size_t *loop_segment_counts, size_t loop_count,
    double base_offset, gp_Ax3 &frame, std::vector<TopoDS_Wire> &wires,
    std::vector<TopoDS_Edge> &edges, FcOcctCancelFn cancel, void *cancel_context,
    FcOcctError *out_error, bool open = false) {
  // The lengths must partition `segments` exactly, and that is settled
  // before a single segment is read through them. Accumulated against the
  // remaining room rather than summed and compared, so a length whose total
  // would wrap is refused instead of wrapping into a plausible one.
  size_t partitioned = 0;
  for (size_t l = 0; l < loop_count; ++l) {
    if (loop_segment_counts[l] > segment_count - partitioned) {
      write_error(out_error, "the loop lengths do not partition the " +
                                 std::to_string(segment_count) +
                                 " segments: loop " + std::to_string(l) +
                                 " claims " +
                                 std::to_string(loop_segment_counts[l]) +
                                 " with " +
                                 std::to_string(segment_count - partitioned) +
                                 " left");
      return FC_OCCT_INVALID_INPUT;
    }
    partitioned += loop_segment_counts[l];
  }
  // Each extra record belongs to one spline. Validate the entire
  // partition before using the pole data or constructing any topology.
  std::map<size_t, std::pair<size_t, size_t>> runs;
  size_t next = partitioned;
  for (size_t i = 0; i < partitioned; ++i) {
    if (segments[i].kind != FC_OCCT_SEGMENT_SPLINE &&
        segments[i].kind != FC_OCCT_CLOSED_SPLINE) continue;
    const size_t start = next;
    while (next < segment_count && segments[next].kind == FC_OCCT_SPLINE_POLE) ++next;
    if (next == segment_count || segments[next].kind != FC_OCCT_SPLINE_LAST ||
        next - start < 3 || next - start >= static_cast<size_t>(std::numeric_limits<int>::max())) {
      write_error(out_error, "a cubic spline needs a complete run of at least four poles");
      return FC_OCCT_INVALID_INPUT;
    }
    ++next;
    for (size_t j = start; j < next; ++j) {
      const auto &p = segments[j];
      if (!std::isfinite(p.start_x) || !std::isfinite(p.start_y) ||
          (j < next - 2 && (!std::isfinite(p.end_x) ||
           (j > start && p.end_x <= segments[j - 1].end_x)))) {
        write_error(out_error, "a spline needs finite poles and increasing knots");
        return FC_OCCT_INVALID_INPUT;
      }
    }
    runs.emplace(i, std::make_pair(start, next - start));
  }
  if (next != segment_count) {
    write_error(out_error, "the loop lengths account for " +
                               std::to_string(partitioned) + " of " +
                               std::to_string(segment_count) + " segments");
    return FC_OCCT_INVALID_INPUT;
  }

  // Every loop separately is either a chain of two or more segments meeting
  // at corners, or exactly one curve that closes on itself. The second form
  // has no corners at all, so nothing below may count one per segment.
  //
  // `closed_curve` is decided per loop and kept, because the loop after a
  // circle may well be a chain and must not inherit the circle's answer.
  std::vector<bool> closed_curve(loop_count, false);
  for (size_t l = 0, at = 0; l < loop_count; at += loop_segment_counts[l], ++l) {
    const size_t length = loop_segment_counts[l];
    closed_curve[l] =
        length == 1 && (segments[at].kind == FC_OCCT_SEGMENT_CIRCLE || segments[at].kind == FC_OCCT_ELLIPSE ||
                        segments[at].kind == FC_OCCT_CLOSED_SPLINE);
    if (length < (open ? 1u : 2u) && !closed_curve[l]) {
      write_error(out_error, "loop " + std::to_string(l) +
                                 " needs at least two segments or one closed "
                                 "curve, got " +
                                 std::to_string(length));
      return FC_OCCT_INVALID_INPUT;
    }
    if (!closed_curve[l]) {
      for (size_t i = at; i < at + length; ++i) {
        if (segments[i].kind == FC_OCCT_SEGMENT_CIRCLE || segments[i].kind == FC_OCCT_ELLIPSE ||
            segments[i].kind == FC_OCCT_CLOSED_SPLINE) {
          write_error(out_error,
                      "segment " + std::to_string(i) +
                          " is a closed curve, which is a whole loop rather "
                          "than one segment of a chain");
          return FC_OCCT_INVALID_INPUT;
        }
      }
    } else if (segments[at].kind == FC_OCCT_SEGMENT_CIRCLE &&
               (!std::isfinite(segments[at].center_x) ||
               !std::isfinite(segments[at].center_y) ||
               !std::isfinite(segments[at].radius) ||
               segments[at].radius <= 0.0)) {
      write_error(out_error, "a circular loop needs a finite centre and a "
                             "positive radius");
      return FC_OCCT_INVALID_INPUT;
    }
  }
  if (!finite3(plane->origin) || !finite3(plane->x_axis) ||
      !finite3(plane->normal) || !std::isfinite(base_offset)) {
    write_error(out_error, "the extrusion request contains a non-finite "
                           "number");
    return FC_OCCT_INVALID_INPUT;
  }
  // Checked rather than assumed: a frame a fraction of a degree off square
  // builds a solid that is subtly wrong everywhere.
  if (std::abs(dot3(plane->x_axis, plane->normal)) > 1.0e-9) {
    write_error(out_error, "the plane's X axis is not perpendicular to its "
                           "normal");
    return FC_OCCT_INVALID_INPUT;
  }

  if (cancelled(cancel, cancel_context)) {
    return FC_OCCT_CANCELLED;
  }

  const gp_Pnt origin(plane->origin[0], plane->origin[1], plane->origin[2]);
  const gp_Dir normal(plane->normal[0], plane->normal[1], plane->normal[2]);
  const gp_Dir x_axis(plane->x_axis[0], plane->x_axis[1], plane->x_axis[2]);
  frame = gp_Ax3(origin, normal, x_axis);
  const auto to_model = [&](double x, double y, double lift) {
    const gp_Vec along_x = gp_Vec(frame.XDirection()) * x;
    const gp_Vec along_y = gp_Vec(frame.YDirection()) * y;
    const gp_Vec along_n = gp_Vec(frame.Direction()) * lift;
    return origin.Translated(along_x + along_y + along_n);
  };

  const auto ellipse_curve = [&](const FcOcctSegment &s) {
    const gp_Vec u = gp_Vec(frame.XDirection()) * std::cos(s.start_y) +
                     gp_Vec(frame.YDirection()) * std::sin(s.start_y);
    const gp_Ax2 axes(to_model(s.center_x, s.center_y, base_offset), normal, gp_Dir(u));
    return Handle(Geom_Ellipse)(new Geom_Ellipse(axes, s.radius, s.start_x));
  };
  for (size_t i = 0; i < partitioned; ++i) {
    const auto &s = segments[i];
    if (s.kind != FC_OCCT_ELLIPSE && s.kind != FC_OCCT_ELLIPTICAL_ARC) continue;
    if (!(s.radius >= s.start_x && s.start_x > 0.) || !std::isfinite(s.radius) ||
        !std::isfinite(s.center_x) || !std::isfinite(s.center_y) ||
        !std::isfinite(s.start_y) || !std::isfinite(s.start_angle) ||
        !std::isfinite(s.end_angle) || s.start_angle == s.end_angle) {
      write_error(out_error, "invalid ellipse axes or parameters");
      return FC_OCCT_INVALID_INPUT;
    }
  }

  const auto spline_curve = [&](size_t index) {
    const auto &run = runs.at(index);
    const int n = static_cast<int>(run.second);
    NCollection_Array1<gp_Pnt> poles(1, n);
    NCollection_Array1<double> knots(1, n - 2);
    NCollection_Array1<int> multiplicities(1, n - 2);
    for (int i = 0; i < n; ++i) {
      const auto &p = segments[run.first + i];
      poles(i + 1) = to_model(p.start_x, p.start_y, base_offset);
      if (i < n - 2) {
        knots(i + 1) = p.end_x;
        multiplicities(i + 1) = (i == 0 || i == n - 3) ? 4 : 1;
      }
    }
    return Handle(Geom_BSplineCurve)(new Geom_BSplineCurve(poles, knots, multiplicities, 3));
  };

  // Corner vertices are built once and shared between adjacent edges.
  //
  // This is not a micro-optimisation. BRepBuilderAPI_MakeWire welds the
  // vertices of the edges it is given, and welding *replaces* the edges: on
  // OCCT 7.9.3 only the first edge survived, so history queried with the
  // edges we built returned faces for one segment and nothing for the rest.
  // Sharing the vertices leaves MakeWire nothing to weld and every edge
  // keeps its identity, which is what makes the history complete.
  //
  // A closed curve shares no vertex with anything, so it builds none: the
  // seam Open CASCADE puts on a circular edge belongs to that edge's
  // parameterisation and is not a corner anybody drew.
  //
  // `corners` and `edges` are built across every loop in the order the
  // caller gave them, which is exactly what `joint_index` and
  // `segment_index` mean in the header. Each chain wraps within its own
  // loop, so loop 1's last segment closes onto loop 1's first rather than
  // onto the boundary's.
  std::vector<TopoDS_Vertex> corners;
  edges.reserve(edges.size() + partitioned);
  wires.reserve(wires.size() + loop_count);
  for (size_t l = 0, at = 0; l < loop_count; at += loop_segment_counts[l], ++l) {
    const size_t length = loop_segment_counts[l];
    const size_t corner_base = corners.size();
    for (size_t i = 0; !closed_curve[l] && i < length; ++i) {
      const FcOcctSegment &segment = segments[at + i];
      double x = 0.0;
      double y = 0.0;
      if (segment.kind == FC_OCCT_ELLIPTICAL_ARC) {
        corners.push_back(BRepBuilderAPI_MakeVertex(ellipse_curve(segment)->Value(segment.start_angle)));
        continue;
      }
      if (segment.kind == FC_OCCT_SEGMENT_LINE || segment.kind == FC_OCCT_SEGMENT_SPLINE) {
        x = segment.start_x;
        y = segment.start_y;
      } else if (segment.kind == FC_OCCT_SEGMENT_ARC) {
        x = segment.center_x + segment.radius * std::cos(segment.start_angle);
        y = segment.center_y + segment.radius * std::sin(segment.start_angle);
      } else {
        write_error(out_error, "segment " + std::to_string(at + i) +
                                   " has an unknown kind " +
                                   std::to_string(segment.kind));
        return FC_OCCT_UNSUPPORTED;
      }
      if (!std::isfinite(x) || !std::isfinite(y)) {
        write_error(out_error, "segment " + std::to_string(at + i) +
                                   " starts at a non-finite point");
        return FC_OCCT_INVALID_INPUT;
      }
      corners.push_back(
          BRepBuilderAPI_MakeVertex(to_model(x, y, base_offset)));
    }

    if (open) {
      const auto &last = segments[at + length - 1];
      if (closed_curve[l]) return FC_OCCT_INVALID_INPUT;
      double x = last.end_x, y = last.end_y;
      if (last.kind == FC_OCCT_SEGMENT_ARC) {
        x = last.center_x + last.radius * std::cos(last.end_angle);
        y = last.center_y + last.radius * std::sin(last.end_angle);
      } else if (last.kind == FC_OCCT_SEGMENT_SPLINE) {
        const auto &run = runs.at(at + length - 1);
        const auto &pole = segments[run.first + run.second - 1];
        x = pole.start_x;
        y = pole.start_y;
      }
      if (last.kind == FC_OCCT_ELLIPTICAL_ARC) {
        corners.push_back(BRepBuilderAPI_MakeVertex(ellipse_curve(last)->Value(last.end_angle)));
      } else {
        if (!std::isfinite(x) || !std::isfinite(y)) return FC_OCCT_INVALID_INPUT;
        corners.push_back(BRepBuilderAPI_MakeVertex(to_model(x, y, base_offset)));
      }
    }

    BRepBuilderAPI_MakeWire wire;
    if (closed_curve[l] && segments[at].kind == FC_OCCT_ELLIPSE) {
      const auto &s = segments[at];
      const double t = s.start_angle;
      auto edge = BRepBuilderAPI_MakeEdge(ellipse_curve(s), t, t + 2. * std::acos(-1.)).Edge();
      if (s.end_angle < t) edge.Reverse();
      edges.push_back(edge);
      wire.Add(edges.back());
    } else if (closed_curve[l] && segments[at].kind == FC_OCCT_CLOSED_SPLINE) {
      const auto curve = spline_curve(at);
      if (!curve->IsClosed()) {
        write_error(out_error, "the spline does not close");
        return FC_OCCT_INVALID_INPUT;
      }
      edges.push_back(BRepBuilderAPI_MakeEdge(curve).Edge());
      wire.Add(edges.back());
    } else if (closed_curve[l]) {
      // One analytic circle on the sketch plane, at the base of the sweep.
      // BRepBuilderAPI_MakeEdge on a gp_Circ builds the whole closed edge and
      // chooses its own seam vertex; no vertex of ours is involved, so there
      // is nothing for MakeWire to weld and the edge keeps its identity.
      const gp_Ax2 axis(
          to_model(segments[at].center_x, segments[at].center_y, base_offset),
          frame.Direction(), frame.XDirection());
      BRepBuilderAPI_MakeEdge builder(gp_Circ(axis, segments[at].radius));
      if (!builder.IsDone()) {
        write_error(out_error, "loop " + std::to_string(l) +
                                   " is a circle that describes no edge");
        return FC_OCCT_INVALID_INPUT;
      }
      edges.push_back(builder.Edge());
      wire.Add(edges.back());
    }
    for (size_t i = 0; !closed_curve[l] && i < length; ++i) {
      const FcOcctSegment &segment = segments[at + i];
      const TopoDS_Vertex &from = corners[corner_base + i];
      const TopoDS_Vertex &to = corners[corner_base + (open ? i + 1 : (i + 1) % length)];

      TopoDS_Edge edge;
      if (segment.kind == FC_OCCT_SEGMENT_LINE) {
        edge = BRepBuilderAPI_MakeEdge(from, to);
      } else if (segment.kind == FC_OCCT_SEGMENT_SPLINE) {
        edge = BRepBuilderAPI_MakeEdge(spline_curve(at + i), from, to);
      } else if (segment.kind == FC_OCCT_ELLIPTICAL_ARC) {
        const double a = segment.start_angle, b = segment.end_angle;
        edge = BRepBuilderAPI_MakeEdge(ellipse_curve(segment), a < b ? from : to,
                                       a < b ? to : from, std::min(a,b), std::max(a,b));
        if (b < a) edge.Reverse();
      } else {
        // Three points define the arc unambiguously, which avoids having to
        // agree with OCCT about parameterisation and sweep direction.
        const double mid_angle =
            segment.start_angle +
            0.5 * (segment.end_angle - segment.start_angle);
        const gp_Pnt through =
            to_model(segment.center_x + segment.radius * std::cos(mid_angle),
                     segment.center_y + segment.radius * std::sin(mid_angle),
                     base_offset);
        GC_MakeArcOfCircle arc(BRep_Tool::Pnt(from), through,
                               BRep_Tool::Pnt(to));
        if (!arc.IsDone()) {
          write_error(out_error, "segment " + std::to_string(at + i) +
                                     " does not describe an arc");
          return FC_OCCT_INVALID_INPUT;
        }
        edge = BRepBuilderAPI_MakeEdge(arc.Value(), from, to);
      }

      edges.push_back(edge);
      wire.Add(edge);
    }

    if (!wire.IsDone()) {
      write_error(out_error, "the segments of loop " + std::to_string(l) +
                                 " do not form a closed wire");
      return FC_OCCT_INVALID_INPUT;
    }
    wires.push_back(wire.Wire());
  }

  return FC_OCCT_OK;
}

FcOcctStatus sweep_profile(FcOcctSession *session, const FcOcctPlane *plane,
                             const FcOcctSegment *segments,
                             size_t segment_count,
                             const size_t *loop_segment_counts,
                             size_t loop_count, const size_t *region_loop_counts,
                             size_t region_count, double base_offset,
                             double top_offset, const double *axis_origin,
                             const double *axis_direction, double angle, const TopoDS_Shape *until,
                             bool prism_tool, FcOcctCancelFn cancel,
                             void *cancel_context, uint64_t *out_shape,
                             FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (session == nullptr || plane == nullptr || segments == nullptr ||
        loop_segment_counts == nullptr || out_shape == nullptr) {
      write_error(out_error, "fc_occt_extrude was given a null argument");
      return FC_OCCT_INVALID_INPUT;
    }
    if (loop_count == 0) {
      write_error(out_error, "a region is bounded by at least one loop");
      return FC_OCCT_INVALID_INPUT;
    }
    if (!region_loop_counts || region_count == 0) return FC_OCCT_INVALID_INPUT;
    size_t region_loops = 0;
    for (size_t r = 0; r < region_count; ++r) {
      if (region_loop_counts[r] == 0 || region_loop_counts[r] > loop_count - region_loops)
        return FC_OCCT_INVALID_INPUT;
      region_loops += region_loop_counts[r];
    }
    if (region_loops != loop_count) return FC_OCCT_INVALID_INPUT;
    if (!std::isfinite(top_offset)) {
      write_error(out_error, "the extrusion request contains a non-finite number");
      return FC_OCCT_INVALID_INPUT;
    }
    if (!axis_origin && std::abs(top_offset - base_offset) < 1.0e-12) {
      write_error(out_error, "the extrusion has no length");
      return FC_OCCT_INVALID_INPUT;
    }
    gp_Ax3 frame;
    std::vector<TopoDS_Wire> wires;
    std::vector<TopoDS_Edge> edges;
    const auto built = profile_wires(plane, segments, segment_count, loop_segment_counts,
        loop_count, base_offset, frame, wires, edges, cancel, cancel_context, out_error);
    if (built != FC_OCCT_OK) return built;
    const auto &normal = frame.Direction();
    const auto &origin = frame.Location();
    gp_Ax3 face_frame = frame;
    face_frame.Translate(gp_Vec(normal) * base_offset);
    const gp_Pln sketch_plane(face_frame);

    // A hole runs the opposite way round the plane from the boundary it is cut
    // out of. Which way round the caller drew it is not something this bridge
    // can assume — a circle built from gp_Circ runs one way and a chain of
    // lines runs whichever way it was typed — so each hole is *tried* rather
    // than trusted: the orientation that makes a valid face with a cavity is
    // the one used, and a wire that makes one in neither orientation is
    // refused. Deciding it here is what makes the face an annulus in the first
    // place; a face assembled from same-sense wires is not a region with a
    // hole that later needs repairing, it is a different face, and the prism
    // raised from it would have its cavity wherever Open CASCADE chose to put
    // it.
    //
    // BRepCheck_Analyzer is the arbiter for both the choice and the result, so
    // nothing here can settle on an orientation that was not checked. It
    // answers the question the wire construction above cannot: whether each
    // hole really lies strictly inside the boundary and outside its siblings.
    const auto planar_area = [](const TopoDS_Face &of) {
      GProp_GProps properties;
      BRepGProp::SurfaceProperties(of, properties);
      return properties.Mass();
    };
    std::vector<TopoDS_Face> faces;
    for (size_t r = 0, outer = 0; r < region_count; outer += region_loop_counts[r++]) {
      const size_t region_loops = region_loop_counts[r];
      double boundary_area = 0.0;
      if (region_loops > 1) {
        BRepBuilderAPI_MakeFace bounded(sketch_plane, wires[outer]);
        if (!bounded.IsDone()) {
          write_error(out_error, "the boundary loop does not bound a face on its "
                                 "plane");
          return FC_OCCT_INVALID_INPUT;
        }
        boundary_area = planar_area(bounded.Face());
      }
      // A hole that takes nothing away is not a hole. The smallest area Open
      // CASCADE can tell from none at this model scale is Precision::Confusion
      // squared, so anything at or below that is a wire the caller drew rather
      // than a region, and reporting it as a cavity would hand back the whole
      // boundary with two extra faces named on it and no complaint.
      const double least_area = Precision::Confusion() * Precision::Confusion();

      std::vector<TopoDS_Wire> holes;
      holes.reserve(region_loops - 1);
      for (size_t l = 1; l < region_loops; ++l) {
        bool chosen = false;
        for (int attempt = 0; attempt < 2 && !chosen; ++attempt) {
          const TopoDS_Wire candidate =
              attempt == 0 ? TopoDS::Wire(wires[outer + l].Reversed()) : wires[outer + l];
          BRepBuilderAPI_MakeFace trial(sketch_plane, wires[outer]);
          if (!trial.IsDone()) {
            write_error(out_error, "the boundary loop does not bound a face on "
                                   "its plane");
            return FC_OCCT_INVALID_INPUT;
          }
          trial.Add(candidate);
          if (!trial.IsDone()) {
            continue;
          }
          const TopoDS_Face candidate_face = trial.Face();
          if (BRepCheck_Analyzer(candidate_face).IsValid() == Standard_True &&
              boundary_area - planar_area(candidate_face) > least_area) {
            holes.push_back(candidate);
            chosen = true;
          }
        }
        if (!chosen) {
          write_error(out_error,
                      "loop " + std::to_string(l) +
                          " does not enclose a region strictly inside the "
                          "profile's boundary, so it cuts no cavity out of it");
          return FC_OCCT_INVALID_INPUT;
        }
      }

      BRepBuilderAPI_MakeFace face_builder(sketch_plane, wires[outer]);
      if (!face_builder.IsDone()) {
        write_error(out_error, "the boundary loop does not bound a face on its "
                               "plane");
        return FC_OCCT_INVALID_INPUT;
      }
      for (const TopoDS_Wire &hole : holes) {
        face_builder.Add(hole);
        if (!face_builder.IsDone()) {
          write_error(out_error, "the profile's holes cannot be cut out of its "
                                 "boundary together");
          return FC_OCCT_INVALID_INPUT;
        }
      }
      const TopoDS_Face face = face_builder.Face();
      // Asked again of the whole face, because each hole was only checked
      // against the boundary: two holes that each sit inside it may still
      // overlap each other. Without holes, the check still matters: revolving a
      // self-intersecting wire can hide its crossing in the final B-Rep.
      if (!BRepCheck_Analyzer(face).IsValid()) {
        write_error(out_error,
                    region_loops > 1
                        ? "the profile's holes do not lie strictly inside its boundary "
                          "as separate regions, so it bounds no face with a cavity"
                        : "the profile does not bound a valid planar face; "
                          "check for self-intersections");
        return FC_OCCT_INVALID_INPUT;
      }

      faces.push_back(face);
    }
    TopoDS_Shape input = faces.front();
    if (faces.size() > 1) {
      TopoDS_Compound compound;
      BRep_Builder builder;
      builder.MakeCompound(compound);
      for (const auto &face : faces) builder.Add(compound, face);
      input = compound;
    }

    if (cancelled(cancel, cancel_context)) {
      return FC_OCCT_CANCELLED;
    }

    ShapeRecord record;
    Handle(CancelIndicator) indicator = new CancelIndicator(cancel, cancel_context);
    if (axis_origin) {
      if (!axis_direction || !finite3(axis_origin) || !finite3(axis_direction) ||
          !std::isfinite(angle) || angle <= 0 || angle > 2 * std::acos(-1.0)) {
        write_error(out_error, "a revolution needs a finite angle in (0, 2pi] and a finite axis");
        return FC_OCCT_INVALID_INPUT;
      }
      const gp_Pnt axis_point(axis_origin[0], axis_origin[1], axis_origin[2]);
      const gp_Dir axis_dir(axis_direction[0], axis_direction[1], axis_direction[2]);
      if (std::abs(normal.Dot(axis_dir)) > 1.e-9 ||
          std::abs(gp_Vec(origin, axis_point).Dot(gp_Vec(normal))) > 1.e-7) {
        write_error(out_error, "the revolution axis must lie in the profile plane");
        return FC_OCCT_INVALID_INPUT;
      }
      BRepPrimAPI_MakeRevol revol(input, gp_Ax1(axis_point, axis_dir), angle);
      revol.Build(indicator->Start());
      if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
      if (!revol.IsDone()) {
        write_error(out_error,
            "the revolution did not produce a shape: the profile may cross the axis of revolution");
        return FC_OCCT_KERNEL;
      }
      record.replace_shape(revol.Shape());
      const auto status = checked_result(record, "revolution", true, out_error,
          "the revolution is invalid: the profile may cross the axis of revolution");
      if (status != FC_OCCT_OK) return status;
      auto sweep = revol.Revol();
      const bool partial = angle < 2 * std::acos(-1.0);
      prepare_result(record, {}, [&] {
        naming_sweep(record, sweep, edges, segments, faces,
                     loop_segment_counts, region_loop_counts, partial);
      });
    } else if (until) {
      const auto status = until->ShapeType() == TopAbs_FACE
          ? up_to_surface(record, input, TopoDS::Face(*until), frame, top_offset,
              edges, segments, faces, loop_segment_counts, region_loop_counts,
              out_error, indicator->Start())
          : up_to_next(record, input, *until, frame, top_offset,
          edges, segments, faces, loop_segment_counts, region_loop_counts,
          out_error, indicator->Start());
      if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
      if (status != FC_OCCT_OK) return status;
    } else {
      const gp_Vec sweep = gp_Vec(frame.Direction()) * (top_offset - base_offset);
      BRepPrimAPI_MakePrism prism(input, sweep);
      prism.Build(indicator->Start());
      if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
      if (!prism.IsDone()) {
        write_error(out_error, "the sweep did not produce a solid");
        return FC_OCCT_KERNEL;
      }
      record.replace_shape(prism.Shape());
      // The profile is checked; a prism needs no new geometric revalidation.
      record.properties = result_properties(record.shape, false, !prism_tool);
      const auto status = check_result(*record.properties, "extrusion", out_error);
      if (status != FC_OCCT_OK) return status;
      auto sweep_builder = prism.Prism();
      prepare_result(record, {}, [&] {
        naming_sweep(record, sweep_builder, edges, segments, faces,
                     loop_segment_counts, region_loop_counts, true);
      });
    }

    const uint64_t id = session->next_shape++;
    session->shapes.emplace(id, std::move(record));
    *out_shape = id;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_check_solid_properties(size_t count, double minimum_volume,
    int32_t valid, int32_t free_shapes, int32_t null_shape, const char *operation,
    FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!operation) return FC_OCCT_INVALID_INPUT;
    ResultProperties facts;
    facts.count = count;
    facts.minimum_volume = minimum_volume;
    facts.valid = valid;
    facts.free_shapes = free_shapes;
    facts.null_shape = null_shape;
    return check_result(facts, operation, error);
  });
}

FcOcctStatus fc_occt_solid_properties(FcOcctSession *session, uint64_t shape,
    size_t *count, double *minimum_volume, int32_t *valid,
    int32_t *free_shapes, int32_t *null_shape, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !count || !minimum_volume || !valid || !free_shapes || !null_shape)
      return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    auto &record = found->second;
    if (!record.properties || !record.properties->geometry_checked)
      record.properties = result_properties(record.shape, true, true);
    const auto &facts = *record.properties;
    *count = facts.count;
    *minimum_volume = facts.minimum_volume;
    *valid = facts.valid;
    *free_shapes = facts.free_shapes;
    *null_shape = facts.null_shape;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_validate_solid_structure(FcOcctSession *session, uint64_t shape,
    FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session) return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    return check_result(result_properties(found->second.shape, false, false),
                        "restored operation", error);
  });
}

FcOcctStatus fc_occt_rib(FcOcctSession *session, uint64_t target, const FcOcctPlane *plane,
    const FcOcctSegment *lines, size_t count, double negative, double positive,
    double draft, FcOcctCancelFn cancel, void *context, uint64_t *out_shape,
    uint64_t *out_tool, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !plane || !lines || !count || !out_shape || negative < 0 ||
        positive < 0 || !std::isfinite(negative + positive) || negative + positive <= 0 ||
        !std::isfinite(draft) || draft < 0 || draft >= 0.5 * std::acos(-1.))
      return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(target);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    auto &source = found->second;
    if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
    const auto *o = plane->origin, *x = plane->x_axis, *z = plane->normal;
    const gp_Pnt origin(o[0], o[1], o[2]);
    const gp_Vec u(x[0], x[1], x[2]), n(z[0], z[1], z[2]), v = n.Crossed(u);
    auto point = [&](double a, double b) { return origin.Translated(u * a + v * b); };
    std::vector<gp_Pnt> path{point(lines[0].start_x, lines[0].start_y)};
    for (size_t i = 0; i < count; ++i) {
      const auto &s = lines[i];
      if (s.kind != 0 || path.back().Distance(point(s.start_x, s.start_y)) > Precision::Confusion())
        return FC_OCCT_INVALID_INPUT;
      path.push_back(point(s.end_x, s.end_y));
    }
    const gp_Vec along = gp_Vec(path.front(), path.back()).Normalized();
    const gp_Vec first = gp_Vec(path.front(), path[1]).Normalized();
    const gp_Vec last = gp_Vec(path[count - 1], path.back()).Normalized();
    Bnd_Box bounds;
    BRepBndLib::Add(source.shape, bounds, false);
    for (const auto &p : path) bounds.Add(p);
    const double reach = 2. * std::sqrt(bounds.SquareExtent()) + 1.;
    const auto middle = path.front().Translated(gp_Vec(path.front(), path.back()) * 0.5);
    path.front().Translate(first * -reach);
    path.back().Translate(last * reach);
    Handle(CancelIndicator) progress = new CancelIndicator(cancel, context);
    auto run = [&](BRepAlgoAPI_BooleanOperation &op, const TopoDS_Shape &a,
                   const TopoDS_Shape &b, BOPAlgo_Operation mode) {
      TopTools_ListOfShape objects, tools;
      objects.Append(a);
      tools.Append(b);
      op.SetArguments(objects);
      op.SetTools(tools);
      op.SetOperation(mode);
      op.SetNonDestructive(true);
      op.Build(progress->Start());
      return op.IsDone() && !op.HasErrors();
    };

    // Cut each extended web by the complete stock. An open cell reaches
    // an artificial end or the far side. Only a bounded cell touching
    // the drawn span can be the rib. Keep the actual trimmed faces so a
    // sloping or cylindrical wall limits the entire width.
    TopoDS_Shape web;
    std::vector<std::pair<size_t, TopoDS_Shape>> witnesses;
    ShapeRecord tool;
    for (int sense : {-1, 1}) {
      if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
      const auto down = n.Crossed(along) * sense;
      auto outline = path;
      for (const auto &end : {path.back(), path.front()}) {
        const double depth = gp_Vec(middle, end).Dot(down);
        outline.push_back(end.Translated(down * (2. * reach - depth)));
      }
      // The two broad sides are planes. Draft increases the width
      // towards the foot, measured from the chord of the drawn chain.
      const size_t size = outline.size();
      std::vector<TopoDS_Vertex> vertices;
      for (int side : {-1, 1}) {
        const double offset = side > 0 ? positive : negative;
        for (const auto &p : outline) {
          const double depth = gp_Vec(middle, p).Dot(down);
          const double width = offset > 0 ? offset + std::tan(draft) * depth : 0.;
          vertices.push_back(BRepBuilderAPI_MakeVertex(p.Translated(n * (side * width))));
        }
      }
      BRep_Builder builder;
      TopoDS_Shell shell;
      builder.MakeShell(shell);
      std::map<std::pair<size_t, size_t>, TopoDS_Edge> edges;
      std::vector<TopoDS_Face> faces;
      auto face = [&](const std::vector<size_t> &corners) {
        BRepBuilderAPI_MakeWire wire;
        size_t a = corners.back();
        for (size_t b : corners) {
          const auto key = std::minmax(a, b);
          auto &edge = edges[key];
          if (edge.IsNull()) edge = BRepBuilderAPI_MakeEdge(vertices[key.first], vertices[key.second]);
          wire.Add(a < b ? edge : TopoDS::Edge(edge.Reversed()));
          a = b;
        }
        faces.push_back(BRepBuilderAPI_MakeFace(wire.Wire(), true).Face());
        builder.Add(shell, faces.back());
      };
      std::vector<size_t> back, front;
      for (size_t i = 0; i < size; ++i) {
        const size_t j = (i + 1) % size;
        face({i, j, j + size, i + size});
        back.push_back(size - 1 - i);
        front.push_back(i + size);
      }
      face(back);
      face(front);
      shell.Closed(true);
      TopoDS_Solid blank = BRepBuilderAPI_MakeSolid(shell);
      if (!BRepLib::OrientClosedSolid(blank) || !BRepCheck_Analyzer(blank).IsValid()) continue;
      BRepAlgoAPI_BooleanOperation cut;
      const bool done = run(cut, blank, source.shape, BOPAlgo_CUT);
      if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
      if (!done) continue;
      for (TopExp_Explorer it(cut.Shape(), TopAbs_SOLID); it.More(); it.Next()) {
        TopTools_IndexedMapOfShape parts;
        TopExp::MapShapes(it.Current(), TopAbs_FACE, parts);
        std::vector<std::pair<size_t, TopoDS_Shape>> local;
        bool open = false, touches = false;
        for (size_t i = 0; i < faces.size(); ++i) {
          if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
          auto inspect = [&](const TopoDS_Shape &f) {
            if (!parts.Contains(f)) return;
            if (i >= count && i < size) {
              open = true;
              return;
            }
            local.emplace_back(i, f);
            if (i >= count) return;
            const auto &s = lines[i];
            const auto a = point(s.start_x, s.start_y), b = point(s.end_x, s.end_y);
            const gp_Vec dir = gp_Vec(a, b).Normalized();
            double lo = reach * 4., hi = -lo;
            for (TopExp_Explorer vertex(f, TopAbs_VERTEX); vertex.More(); vertex.Next()) {
              const auto p = BRep_Tool::Pnt(TopoDS::Vertex(vertex.Current()));
              const double t = gp_Vec(a, p).Dot(dir);
              lo = std::min(lo, t);
              hi = std::max(hi, t);
            }
            if (lo < a.Distance(b) - Precision::Confusion() && hi > Precision::Confusion())
              touches = true;
          };
          inspect(faces[i]);
          for (const auto &f : cut.Modified(faces[i])) inspect(f);
        }
        if (open || !touches) continue;
        if (!web.IsNull()) {
          write_error(error, "more than one enclosed span touches the rib – shorten the sketch");
          return FC_OCCT_INVALID_INPUT;
        }
        web = it.Current();
        witnesses = std::move(local);
        if (out_tool) {
          naming_inventory(source);
          tool.replace_shape(web);
          naming_inventory(tool);
          // The web inherits its contact faces from the walls that trimmed it.
          naming_operation(tool, cut, target, source);
          TopTools_IndexedMapOfShape exposed;
          for (const auto &[i, face] : witnesses) {
            exposed.Add(face);
            if (i < count) naming_link(tool, 0, i, 3, 2, face);
            else naming_link(tool, 0, i - count - 3, 6, 2, face);
          }
          for (size_t i = 0; i < tool.sub_shapes.size(); ++i) {
            const auto &face = tool.sub_shapes[i];
            if (face.ShapeType() == TopAbs_FACE && !exposed.Contains(face))
              tool.rib_contacts.push_back(i);
          }
        }
      }
    }
    if (web.IsNull()) {
      write_error(error, "extend the rib towards two walls that enclose it across its thickness");
      return FC_OCCT_INVALID_INPUT;
    }
    BRepAlgoAPI_BooleanOperation add;
    const bool joined = run(add, source.shape, web, BOPAlgo_FUSE);
    if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
    if (!joined) {
      write_error(error, "the rib could not join the supporting walls");
      return FC_OCCT_KERNEL;
    }
    ShapeRecord record;
    record.replace_shape(add.Shape());
    const auto status = checked_result(record, "Rib", true, error);
    if (status != FC_OCCT_OK) return status;
    naming_inventory(source);
    prepare_result(record, {source.shape}, [&] {
      naming_inventory(record);
      naming_operation(record, add, target, source);
      for (const auto &[i, face] : witnesses) {
        auto link = [&](const TopoDS_Shape &f) {
          if (i < count) naming_link(record, 0, i, 3, 2, f);
          else naming_link(record, 0, i - count - 3, 6, 2, f);
        };
        link(face);
        for (const auto &piece : add.Modified(face)) link(piece);
      }
    });
    if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
    const uint64_t id = session->next_shape++;
    session->shapes.emplace(id, std::move(record));
    if (out_tool) {
      *out_tool = session->next_shape++;
      session->shapes.emplace(*out_tool, std::move(tool));
    }
    *out_shape = id;
    return FC_OCCT_OK;
  });
}

static bool supports_post(const TopTools_IndexedMapOfShape &solids, const gp_Pnt &base,
                          const gp_Vec &axis, FcOcctCancelFn cancel, void *context) {
  const double tol = Precision::Confusion();
  for (int j = 1; j <= solids.Extent(); ++j) {
    if (cancelled(cancel, context)) return false;
    BRepClass3d_SolidClassifier classifier(solids(j), base, tol);
    if (classifier.State() != TopAbs_ON) continue;
    classifier.Perform(base.Translated(axis * (-10. * tol)), tol);
    if (classifier.State() == TopAbs_IN) return true;
  }
  return false;
}

FcOcctStatus fc_occt_boss(FcOcctSession *session, uint64_t target, const FcOcctPlane *plane,
    const double (*points)[2], size_t count, int reversed, double diameter, double bore,
    double fillet, double draft, const double *limit, FcOcctCancelFn cancel, void *context,
    uint64_t *out_shape, uint64_t *out_tool, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    const double pi = std::acos(-1.), tol = Precision::Confusion();
    if (!session || !plane || !points || count == 0 || count > 1000 || !limit || !out_shape ||
        !std::isfinite(diameter + bore + fillet + draft) || bore < 0 || diameter <= bore ||
        fillet < 0 || draft < 0 || draft >= pi / 2.) return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(target);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    auto &source = found->second;
    if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
    const auto *o = plane->origin, *x = plane->x_axis, *z = plane->normal;
    const gp_Pnt origin(o[0], o[1], o[2]), end(limit[0], limit[1], limit[2]);
    const gp_Vec u(x[0], x[1], x[2]), n(z[0], z[1], z[2]), v = n.Crossed(u);
    const gp_Vec axis = reversed ? -n : n, normal(limit[3], limit[4], limit[5]);
    const double cosine = axis.Dot(normal);
    if (std::abs(cosine) < Precision::Angular()) {
      write_error(error, "the limiting face is parallel to the boss axes");
      return FC_OCCT_INVALID_INPUT;
    }
    const double slope = axis.Crossed(normal).Magnitude() / std::abs(cosine);
    const double radius = diameter / 2., inner = bore / 2., taper = std::tan(draft);
    // The outer diameter is the intercept of the straight wall at the
    // support. Locate the arc centre at distance fillet from both lines.
    const double foot = radius + fillet * std::cos(draft) / (1. + std::sin(draft));
    const double root = fillet * (1. - std::sin(draft));
    TopTools_ListOfShape objects, tools;
    objects.Append(source.shape);
    TopTools_IndexedMapOfShape solids;
    TopExp::MapShapes(source.shape, TopAbs_SOLID, solids);
    std::vector<gp_Pnt> bases;
    struct Witness { size_t point; int section; TopoDS_Shape face; };
    std::vector<Witness> witnesses;
    Handle(CancelIndicator) progress = new CancelIndicator(cancel, context);
    for (size_t i = 0; i < count; ++i) {
      if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
      auto refuse = [&](const std::string &reason) {
        write_error(error, "Boss point " + std::to_string(i + 1) + " of " +
                    std::to_string(count) + " " + reason);
        return FC_OCCT_INVALID_INPUT;
      };
      const auto base = origin.Translated(u * points[i][0] + v * points[i][1]);
      for (const auto &other : bases)
        if (base.Distance(other) <= 2. * foot + tol) return refuse("overlaps another post");
      bases.push_back(base);
      if (!supports_post(solids, base, axis, cancel, context)) {
        if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
        return refuse("needs a supporting face under its centre – check the point and direction");
      }
      const double height = gp_Vec(base, end).Dot(normal) / cosine;
      const double delta = radius * slope;
      const bool tilted = delta > tol;
      const double top = tilted ? height + delta + 10. * tol : height;
      if (!std::isfinite(top) || height - delta <= root + tol)
        return refuse("has no room above the root – check the height or limit face");
      if (radius - top * taper <= inner + tol)
        return refuse(bore > 0 ? "would taper into its bore – reduce the draft or height"
                               : "would taper to a point – reduce the draft or height");

      // Revolve the closed meridian. Remember each actual wire
      // edge, since MakeWire can replace vertices when joining neighbours.
      auto at = [&](double r, double h) { return base.Translated(u * r + axis * h); };
      BRepBuilderAPI_MakeWire wire;
      std::vector<std::pair<int, TopoDS_Edge>> edges;
      auto append = [&](int section, const TopoDS_Edge &edge) {
        wire.Add(edge);
        edges.emplace_back(section, wire.Edge());
      };
      auto line = [&](int section, const gp_Pnt &a, const gp_Pnt &b) {
        append(section, BRepBuilderAPI_MakeEdge(a, b).Edge());
      };
      const auto bottom = at(inner, 0.), start = at(foot, 0.);
      const auto join = at(radius - root * taper, root);
      const auto outside = at(radius - top * taper, top), inside = at(inner, top);
      line(0, bottom, start);
      if (fillet > 0) {
        const double a = draft / 2. - 3. * pi / 4.;
        const auto mid = at(foot + fillet * std::cos(a), fillet * (1. + std::sin(a)));
        GC_MakeArcOfCircle arc(start, mid, join);
        if (!arc.IsDone()) return refuse("needs a larger root radius");
        append(2, BRepBuilderAPI_MakeEdge(arc.Value()).Edge());
      }
      line(1, join, outside);
      line(3, outside, inside);
      // Closing on the axis sweeps no face.
      if (bore > 0) line(4, inside, bottom);
      else wire.Add(BRepBuilderAPI_MakeEdge(inside, bottom).Edge());
      const auto section = BRepBuilderAPI_MakeFace(wire.Wire(), true).Face();
      BRepPrimAPI_MakeRevol post(section, gp_Ax1(base, gp_Dir(axis)));
      post.Build(progress->Start());
      if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
      if (!post.IsDone()) return refuse("could not form a closed post");
      TopoDS_Shape solid = post.Shape();
      auto sweep = post.Revol();
      BRepAlgoAPI_Splitter split;
      TopTools_IndexedMapOfShape retained;
      if (tilted) {
        TopTools_ListOfShape stock, cutter;
        stock.Append(solid);
        cutter.Append(BRepBuilderAPI_MakeFace(gp_Pln(end, gp_Dir(normal))).Face());
        split.SetArguments(stock);
        split.SetTools(cutter);
        split.SetNonDestructive(true);
        split.Build(progress->Start());
        if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
        if (!split.IsDone() || split.HasErrors()) return refuse("cannot reach the limit plane");
        const auto bottomFace = sweep.Shape(edges.front().second);
        solid.Nullify();
        for (TopExp_Explorer it(split.Shape(), TopAbs_SOLID); it.More(); it.Next()) {
          TopTools_IndexedMapOfShape faces;
          TopExp::MapShapes(it.Current(), TopAbs_FACE, faces);
          if (!faces.Contains(bottomFace)) continue;
          solid = it.Current();
          TopExp::MapShapes(solid, TopAbs_FACE, retained);
        }
        if (solid.IsNull()) return refuse("has no material below the limit");
        for (const auto &cap : split.Modified(cutter.First()))
          if (retained.Contains(cap)) witnesses.push_back({i, 3, cap});
      }
      // The supporting face splits into a common top and one floor
      // per bore. Identify each floor by its inner contact circle only.
      // The common top must not acquire a dependency on the point set.
      if (bore > 0) {
        const auto innerCircle = sweep.Shape(TopExp::FirstVertex(edges.front().second, true));
        witnesses.push_back({i, 0, innerCircle});
      }
      for (const auto &[role, edge] : edges) {
        const auto face = sweep.Shape(edge);
        if (!tilted || retained.Contains(face)) witnesses.push_back({i, role, face});
        if (tilted)
          for (const auto &piece : split.Modified(face))
            if (retained.Contains(piece)) witnesses.push_back({i, role, piece});
      }
      tools.Append(solid);
    }
    ShapeRecord tool;
    if (out_tool) {
      BRep_Builder builder;
      TopoDS_Compound posts;
      builder.MakeCompound(posts);
      for (const auto &post : tools) builder.Add(posts, post);
      tool.replace_shape(posts);
      naming_inventory(tool);
      for (const auto &w : witnesses) naming_link(tool, 0, w.point, 8 + w.section, 2, w.face);
      for (const auto &base : bases) tool.boss_axes.emplace_back(base, gp_Dir(axis));
    }
    BRepAlgoAPI_BooleanOperation add;
    add.SetArguments(objects);
    add.SetTools(tools);
    add.SetOperation(BOPAlgo_FUSE);
    add.SetNonDestructive(true);
    add.Build(progress->Start());
    if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
    if (!add.IsDone() || add.HasErrors()) {
      write_error(error, "could not join the bosses to the selected body");
      return FC_OCCT_KERNEL;
    }
    ShapeRecord record;
    record.replace_shape(add.Shape());
    const auto status = checked_result(record, "Boss", true, error);
    if (status != FC_OCCT_OK) return status;
    if (record.properties->count > static_cast<size_t>(solids.Extent())) {
      write_error(error, "a boss is detached from the selected body");
      return FC_OCCT_INVALID_INPUT;
    }
    naming_inventory(source);
    std::vector<unsigned> roles(count);
    prepare_result(record, {source.shape}, [&] {
      naming_inventory(record);
      naming_operation(record, add, target, source);
      for (const auto &w : witnesses) {
        auto link = [&](const TopoDS_Shape &f) {
          if (!naming_contains(record, f)) return;
          naming_link(record, 0, w.point, 8 + w.section, 2, f);
          roles[w.point] |= 1u << w.section;
        };
        link(w.face);
        for (const auto &piece : add.Modified(w.face)) link(piece);
      }
    });
    if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
    const unsigned required = (1u << 1) | (1u << 3) | (bore > 0 ? (1u << 4) : 0);
    for (size_t i = 0; i < count; ++i) {
      if ((roles[i] & required) != required) {
        write_error(error, "Boss point " + std::to_string(i + 1) +
                    (bore > 0 ? " lost its outer wall, rim or bore" : " lost its outer wall or rim"));
        return FC_OCCT_INVALID_INPUT;
      }
    }
    const uint64_t id = session->next_shape++;
    session->shapes.emplace(id, std::move(record));
    if (out_tool) {
      *out_tool = session->next_shape++;
      session->shapes.emplace(*out_tool, std::move(tool));
    }
    *out_shape = id;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_split(FcOcctSession *session, uint64_t target,
    const double *origin, const double *normal, int side, FcOcctCancelFn cancel,
    void *cancel_context, uint64_t *out_shape, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !origin || !normal || side < -1 || side > 1 || !out_shape)
      return FC_OCCT_INVALID_INPUT;
    *out_shape = 0;
    const auto found = session->shapes.find(target);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    auto &source = found->second;
    const gp_Pnt point(origin[0], origin[1], origin[2]);
    const gp_Dir axis(normal[0], normal[1], normal[2]);
    const auto plane = BRepBuilderAPI_MakeFace(gp_Pln(point, axis)).Face();
    TopTools_ListOfShape arguments, tools;
    arguments.Append(source.shape);
    tools.Append(plane);
    BRepAlgoAPI_Splitter split;
    split.SetArguments(arguments);
    split.SetTools(tools);
    split.SetNonDestructive(true);
    Handle(CancelIndicator) indicator = new CancelIndicator(cancel, cancel_context);
    split.Build(indicator->Start());
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    if (!split.IsDone() || split.HasErrors()) {
      write_error(error, "could not split the solid with the plane");
      return FC_OCCT_KERNEL;
    }

    // The centre of mass of each resulting cell lies in its half-space,
    // even for a hollow cell or a disconnected island off the cutting plane.
    TopoDS_Compound halves[2];
    BRep_Builder builder;
    for (auto &half : halves) builder.MakeCompound(half);
    for (TopExp_Explorer it(split.Shape(), TopAbs_SOLID); it.More(); it.Next()) {
      GProp_GProps props;
      BRepGProp::VolumeProperties(it.Current(), props);
      const bool positive = gp_Vec(point, props.CentreOfMass()).Dot(gp_Vec(axis)) > 0.;
      builder.Add(halves[positive], it.Current());
    }
    TopTools_IndexedMapOfShape members[2];
    for (int i = 0; i < 2; ++i) TopExp::MapShapes(halves[i], members[i]);
    // A coplanar touch also reports a modified tool face. Only a shared
    // boundary of two cells separates material.
    TopTools_IndexedMapOfShape caps;
    for (const auto &face : split.Modified(plane)) {
      if (face.ShapeType() == TopAbs_FACE && members[0].Contains(face) &&
          members[1].Contains(face)) caps.Add(face);
    }
    if (caps.IsEmpty()) {
      write_error(error, "the plane does not cut through the body");
      return FC_OCCT_INVALID_INPUT;
    }

    // The splitter shares topology at the interface. Separate the positive
    // side when keeping both so each part can own and name its own cut.
    BRepBuilderAPI_Copy separate;
    ShapeRecord result;
    if (side == 0) {
      separate.Perform(halves[1], false, false);
      TopoDS_Compound both;
      builder.MakeCompound(both);
      builder.Add(both, halves[0]);
      builder.Add(both, separate.Shape());
      result.replace_shape(both);
    } else {
      result.replace_shape(halves[side > 0]);
    }
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    const auto status = checked_result(result, "Split", true, error);
    if (status != FC_OCCT_OK) return status;
    naming_inventory(source);
    prepare_result(result, {source.shape}, [&] {
      naming_inventory(result);
      for (int cap = 1; cap <= caps.Extent(); ++cap) {
        if (side <= 0) naming_link(result, 0, 0, 6, 2, caps(cap));
        if (side >= 0) naming_link(result, 0, 1, 6, 2,
            side == 0 ? separate.ModifiedShape(caps(cap)) : caps(cap));
      }
      for (size_t i = 0; i < source.sub_shapes.size(); ++i) {
        const auto &sub = source.sub_shapes[i];
        const auto kind = naming_kind(sub);
        auto emit = [&](const TopoDS_Shape &piece, uint64_t relation) {
          const bool lo = side <= 0 && members[0].Contains(piece);
          const bool hi = side >= 0 && members[1].Contains(piece);
          // An edge in the plane can survive on both copies of the cut.
          if (lo && hi && relation == 0) relation = 1;
          if (lo) naming_link(result, target, i, kind, relation, piece);
          if (hi) naming_link(result, target, i, kind, relation,
              side == 0 ? separate.ModifiedShape(piece) : piece);
        };
        const auto before = result.naming_history.size();
        for (const auto &piece : split.Modified(sub)) emit(piece, 1);
        if (before == result.naming_history.size()) emit(sub, 0);
        if (before == result.naming_history.size()) naming_deleted(result, target, i, kind);
        for (const auto &piece : split.Generated(sub)) emit(piece, 2);
      }
    });
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    const uint64_t id = session->next_shape++;
    session->shapes.emplace(id, std::move(result));
    *out_shape = id;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_transform(FcOcctSession *session, uint64_t target,
    const double *m, uint64_t *out_shape, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !m || !out_shape) return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(target);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    auto &source = found->second;
    gp_Trsf motion;
    motion.SetValues(m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7],
                     m[8], m[9], m[10], m[11]);
    // Always copy geometry, even for a pure translation. Later operations
    // see ordinary model coordinates and cannot edit the source topology.
    BRepBuilderAPI_Transform moved(source.shape, motion, true);
    if (!moved.IsDone()) {
      write_error(error, "could not transform the body");
      return FC_OCCT_KERNEL;
    }
    ShapeRecord result;
    result.replace_shape(moved.Shape());
    prepare_result(result, {source.shape}, [&] {
      naming_inventory(source);
      naming_inventory(result);
      for (size_t i = 0; i < source.sub_shapes.size(); ++i) {
        const auto &sub = source.sub_shapes[i];
        naming_link(result, target, i, naming_kind(sub), 0, moved.ModifiedShape(sub));
      }
    });
    const auto id = session->next_shape++;
    session->shapes.emplace(id, std::move(result));
    *out_shape = id;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_scale(FcOcctSession *session, uint64_t target,
    const double *m, uint64_t *out_shape, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !m || !out_shape) return FC_OCCT_INVALID_INPUT;
    *out_shape = 0;
    for (size_t i = 0; i < 12; ++i) {
      if (!std::isfinite(m[i]) || (i % 4 != 3 && (i % 5 == 0 ? m[i] <= 0. : m[i] != 0.))) {
        write_error(error, "Scale needs positive factors and a finite centre.");
        return FC_OCCT_INVALID_INPUT;
      }
    }
    const auto found = session->shapes.find(target);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    auto &source = found->second;
    ShapeRecord result;
    auto publish = [&](auto &op) {
      if (!op.IsDone()) throw std::runtime_error("Failed to scale this body.");
      result.replace_shape(op.Shape());
      prepare_result(result, {source.shape}, [&] {
        naming_inventory(source);
        naming_inventory(result);
        for (size_t i = 0; i < source.sub_shapes.size(); ++i) {
          const auto &sub = source.sub_shapes[i];
          const auto transformed = op.ModifiedShape(sub);
          if (!naming_contains(result, transformed))
            throw std::runtime_error("Scale lost a named element of the source body.");
          naming_link(result, target, i, naming_kind(sub), 0, transformed);
        }
      });
    };
    const gp_XYZ translation(m[3], m[7], m[11]);
    if (m[0] == m[5] && m[5] == m[10]) {
      // A similarity retains analytic planes and cylinders.
      gp_Trsf motion;
      motion.SetScale(gp_Pnt(0., 0., 0.), m[0]);
      motion.SetTranslationPart(gp_Vec(translation));
      BRepBuilderAPI_Transform op(source.shape, motion, true);
      publish(op);
    } else {
      const gp_Mat factors(m[0], 0., 0., 0., m[5], 0., 0., 0., m[10]);
      BRepBuilderAPI_GTransform op(source.shape, gp_GTrsf(factors, translation), true);
      // GTransform converts even flat supports to splines. A later drill
      // can then split each circular rim into two indistinguishable arcs.
      // Restore the planes on the independent result before prepare_result
      // builds their planar pcurves. Keep the builder's face identities.
      if (op.IsDone()) {
        BRep_Builder builder;
        for (TopExp_Explorer f(source.shape, TopAbs_FACE); f.More(); f.Next()) {
          const auto original = TopoDS::Face(f.Current());
          if (BRepAdaptor_Surface(original).GetType() != GeomAbs_Plane) continue;
          const auto face = TopoDS::Face(op.ModifiedShape(original));
          const auto plane = ferritecad::face_plane(BRepAdaptor_Surface(face));
          if (plane)
            builder.UpdateFace(face, new Geom_Plane(*plane), TopLoc_Location(),
                               BRep_Tool::Tolerance(face));
        }
      }
      publish(op);
    }
    const auto id = session->next_shape++;
    session->shapes.emplace(id, std::move(result));
    *out_shape = id;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_keep_solids(FcOcctSession *session, uint64_t target,
    const uint64_t *faces, const size_t *offsets, size_t family_count,
    size_t *owner_counts, uint64_t *out_shape, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !out_shape || !offsets || (family_count && (!faces || !owner_counts)))
      return FC_OCCT_INVALID_INPUT;
    *out_shape = 0;
    const auto found = session->shapes.find(target);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    auto &source = found->second;
    naming_inventory(source);
    TopTools_IndexedMapOfShape solids;
    TopExp::MapShapes(source.shape, TopAbs_SOLID, solids);
    std::vector<TopTools_IndexedMapOfShape> members(solids.Extent());
    for (int i = 1; i <= solids.Extent(); ++i)
      TopExp::MapShapes(solids(i), TopAbs_FACE, members[i - 1]);
    std::set<int> selected;
    bool refused = false;
    for (size_t family = 0; family < family_count; ++family) {
      std::set<int> owners;
      bool missing = offsets[family] == offsets[family + 1];
      for (size_t at = offsets[family]; at < offsets[family + 1]; ++at) {
        if (faces[at] >= source.sub_shapes.size()) return FC_OCCT_INVALID_INPUT;
        const auto &face = source.sub_shapes[faces[at]];
        if (face.ShapeType() != TopAbs_FACE) return FC_OCCT_INVALID_INPUT;
        size_t count = 0;
        for (int i = 1; i <= solids.Extent(); ++i) {
          if (members[i - 1].Contains(face)) { owners.insert(i); ++count; }
        }
        missing = missing || count == 0;
      }
      owner_counts[family] = missing ? 0 : owners.size();
      if (owner_counts[family] != 1) refused = true;
      selected.insert(owners.begin(), owners.end());
    }
    if (refused) return FC_OCCT_OK;
    ShapeRecord record;
    if (!family_count) {
      record.replace_shape(source.shape);
    } else {
      TopoDS_Compound result;
      BRep_Builder builder;
      builder.MakeCompound(result);
      for (int owner : selected) builder.Add(result, solids(owner));
      record.replace_shape(result);
    }
    const auto status = checked_result(record, "KeepSolids", false, error);
    if (status != FC_OCCT_OK) return status;
    prepare_result(record, {source.shape}, [&] {
      naming_inventory(record);
      for (size_t i = 0; i < source.sub_shapes.size(); ++i) {
        const auto &sub = source.sub_shapes[i];
        if (naming_contains(record, sub)) naming_link(record, target, i, naming_kind(sub), 0, sub);
        else naming_deleted(record, target, i, naming_kind(sub));
      }
    });
    const uint64_t id = session->next_shape++;
    session->shapes.emplace(id, std::move(record));
    *out_shape = id;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_solid_count(FcOcctSession *session, uint64_t shape,
    size_t *count, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !count) return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_INVALID_INPUT;
    TopTools_IndexedMapOfShape solids;
    TopExp::MapShapes(found->second.shape, TopAbs_SOLID, solids);
    *count = static_cast<size_t>(solids.Extent());
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_extrude(FcOcctSession *session, const FcOcctPlane *plane,
                             const FcOcctSegment *segments,
                             size_t segment_count,
                             const size_t *loop_segment_counts,
                             size_t loop_count, const size_t *region_loop_counts,
                             size_t region_count, double base_offset,
                             double top_offset, int32_t boolean_tool,
                             FcOcctCancelFn cancel,
                             void *cancel_context, uint64_t *out_shape,
                             FcOcctError *out_error) noexcept {
  return sweep_profile(session, plane, segments, segment_count, loop_segment_counts,
                       loop_count, region_loop_counts, region_count, base_offset,
                       top_offset, nullptr, nullptr, 0, nullptr, boolean_tool != 0,
                       cancel, cancel_context, out_shape, out_error);
}

FcOcctStatus fc_occt_analytic_edge_v2(FcOcctSession *session, uint64_t shape,
    uint64_t edge, uint64_t *vertices, double *data, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !vertices || !data) return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    naming_inventory(found->second);
    const auto &subs = found->second.sub_shapes;
    if (edge >= subs.size() || subs[edge].ShapeType() != TopAbs_EDGE)
      return FC_OCCT_INVALID_INPUT;
    const auto &e = TopoDS::Edge(subs[edge]);
    const BRepAdaptor_Curve curve(e);
    std::fill_n(data, 12, 0.);
    if (curve.GetType() == GeomAbs_Ellipse) {
      const auto ellipse = curve.Ellipse();
      ellipse.Location().Coord(data[0], data[1], data[2]);
      ellipse.Axis().Direction().Coord(data[3], data[4], data[5]);
      data[6] = ellipse.MajorRadius();
      data[7] = curve.LastParameter() - curve.FirstParameter();
      data[8] = ellipse.MinorRadius();
      ellipse.XAxis().Direction().Coord(data[9], data[10], data[11]);
    } else if (curve.GetType() == GeomAbs_Circle) {
      const auto circle = curve.Circle();
      circle.Location().Coord(data[0], data[1], data[2]);
      circle.Axis().Direction().Coord(data[3], data[4], data[5]);
      data[6] = circle.Radius();
      data[7] = curve.LastParameter() - curve.FirstParameter();
    } else if (ferritecad::straight_line(curve)) {
      std::fill_n(data, 8, 0.);
    } else {
      write_error(error, "only straight, circular and elliptical edges can be projected");
      return FC_OCCT_INVALID_INPUT;
    }
    TopoDS_Vertex ends[2];
    TopExp::Vertices(e, ends[0], ends[1], false);
    for (int i = 0; i < 2; ++i) {
      const int index = found->second.sub_shape_ids.FindIndex(ends[i]);
      if (!index) {
        write_error(error, "the edge has no named endpoint");
        return FC_OCCT_KERNEL;
      }
      vertices[i] = static_cast<uint64_t>(index - 1);
    }
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_edge_polyline(FcOcctSession *session, uint64_t shape,
    uint64_t edge, double deflection, double *points, size_t capacity,
    size_t *count, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !count || !std::isfinite(deflection) || deflection <= 0.)
      return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    naming_inventory(found->second);
    const auto &subs = found->second.sub_shapes;
    if (edge >= subs.size() || subs[edge].ShapeType() != TopAbs_EDGE)
      return FC_OCCT_INVALID_INPUT;
    const auto &e = TopoDS::Edge(subs[edge]);
    const BRepAdaptor_Curve curve(e);
    // UniformDeflection requires C2 continuity. Preserve internal corners.
    const int n = curve.NbIntervals(GeomAbs_C2);
    NCollection_Array1<double> knots(1, n + 1);
    curve.Intervals(knots, GeomAbs_C2);
    size_t written = 0;
    for (int i = 1; i <= n; ++i) {
      GCPnts_UniformDeflection span(curve, deflection, knots(i), knots(i+1), true);
      if (!span.IsDone() || span.NbPoints() < 2) {
        write_error(error, "could not discretize the complete edge");
        return FC_OCCT_KERNEL;
      }
      for (int j = i == 1 ? 1 : 2; j <= span.NbPoints(); ++j) {
        if (points) {
          if (written >= capacity) return FC_OCCT_INVALID_INPUT;
          span.Value(j).Coord(points[3*written], points[3*written+1], points[3*written+2]);
        }
        ++written;
      }
    }
    if (written < 2) return FC_OCCT_KERNEL;
    if (points) {
      TopoDS_Vertex ends[2];
      TopExp::Vertices(e, ends[0], ends[1], false);
      for (int i = 0; i < 2; ++i) {
        double *p = points + 3*i*(written-1);
        const auto vertex = BRep_Tool::Pnt(ends[i]);
        if (vertex.Distance(gp_Pnt(p[0], p[1], p[2])) > deflection) {
          write_error(error, "the edge endpoints exceed the contour tolerance");
          return FC_OCCT_KERNEL;
        }
        vertex.Coord(p[0], p[1], p[2]);
      }
    }
    *count = written;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_vertex_point(FcOcctSession *session, uint64_t shape,
    uint64_t vertex, double *point, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !point) return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    naming_inventory(found->second);
    if (vertex >= found->second.sub_shapes.size()) return FC_OCCT_UNKNOWN_HANDLE;
    const auto &sub = found->second.sub_shapes[vertex];
    if (sub.ShapeType() != TopAbs_VERTEX) return FC_OCCT_INVALID_INPUT;
    const gp_Pnt p = BRep_Tool::Pnt(TopoDS::Vertex(sub));
    point[0] = p.X(); point[1] = p.Y(); point[2] = p.Z();
    if (!finite3(point)) {
      write_error(error, "vertex point is not finite");
      return FC_OCCT_KERNEL;
    }
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_extrude_to_face(FcOcctSession *session, const FcOcctPlane *plane,
    const FcOcctSegment *segments, size_t segment_count,
    const size_t *loops, size_t loop_count, const size_t *regions, size_t region_count,
    uint64_t shape, const uint64_t *ids, size_t count, double offset, double sign,
    double linear, double angular, FcOcctCancelFn cancel, void *cancel_context,
    uint64_t *out_shape, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !ids || !count || !std::isfinite(offset)) return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    naming_inventory(found->second);
    TopoDS_Face first;
    for (size_t i = 0; i < count; ++i) {
      if (ids[i] >= found->second.sub_shapes.size()) return FC_OCCT_UNKNOWN_HANDLE;
      const auto &sub = found->second.sub_shapes[ids[i]];
      if (sub.ShapeType() != TopAbs_FACE) return FC_OCCT_INVALID_INPUT;
      TopoDS_Face face;
      for (TopExp_Explorer it(found->second.shape, TopAbs_FACE); it.More(); it.Next())
        if (it.Current().IsSame(sub)) { face = TopoDS::Face(it.Current()); break; }
      if (face.IsNull()) return FC_OCCT_UNKNOWN_HANDLE;
      if (!i) first = face;
      else if (ferritecad::face_plane(BRepAdaptor_Surface(first))) {
        double p[6];
        const auto status = fc_occt_support_plane(session, shape, ids, count,
                                                  linear, angular, p, error);
        if (status != FC_OCCT_OK) {
          write_error(error, "face descendants do not lie on one surface");
          return status;
        }
      } else {
        TopLoc_Location a, b;
        if (BRep_Tool::Surface(first, a) != BRep_Tool::Surface(face, b) ||
            !a.IsEqual(b) || first.Orientation() != face.Orientation()) {
          write_error(error, "face descendants do not lie on one surface");
          return FC_OCCT_INVALID_INPUT;
        }
      }
    }
    if (first.Orientation() != TopAbs_FORWARD && first.Orientation() != TopAbs_REVERSED)
      return FC_OCCT_INVALID_INPUT;
    Handle(Geom_Surface) surface = BRep_Tool::Surface(first);
    // A planar spline has finite parameter bounds. Up to face uses the
    // untrimmed support even beyond the original control net.
    const BRepAdaptor_Surface basis(first);
    if (basis.GetType() != GeomAbs_Plane)
      if (const auto flat = ferritecad::face_plane(basis)) surface = new Geom_Plane(*flat);
    if (offset != 0.) {
      Handle(Geom_OffsetSurface) shifted = new Geom_OffsetSurface(surface,
          first.Orientation() == TopAbs_REVERSED ? -offset : offset);
      const auto equivalent = shifted->Surface();
      surface = equivalent.IsNull() ? shifted : equivalent;
    }
    const TopoDS_Face until = BRepBuilderAPI_MakeFace(surface, linear).Face();
    return sweep_profile(session, plane, segments, segment_count, loops, loop_count,
        regions, region_count, 0., sign, nullptr, nullptr, 0., &until, false,
        cancel, cancel_context, out_shape, error);
  });
}

FcOcctStatus fc_occt_extrude_to_next(FcOcctSession *session, const FcOcctPlane *plane,
    const FcOcctSegment *segments, size_t segment_count, const size_t *loops, size_t loop_count,
    const size_t *regions, size_t region_count, uint64_t target, double sign,
    FcOcctCancelFn cancel, void *context, uint64_t *out_shape, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || (sign != 1. && sign != -1.)) return FC_OCCT_INVALID_INPUT;
    const auto it = session->shapes.find(target);
    if (it == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    return sweep_profile(session, plane, segments, segment_count, loops, loop_count,
        regions, region_count, 0., sign, nullptr, nullptr, 0., &it->second.shape, false,
        cancel, context, out_shape, error);
  });
}

FcOcctStatus fc_occt_pipe(FcOcctSession *session, const FcOcctPlane *plane,
    const FcOcctSegment *section, size_t count, size_t width, const double *runs,
    size_t length, int32_t closed, FcOcctCancelFn cancel, void *context,
    uint64_t *out_shape, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !plane || !section || !width || width > count || !runs ||
        !length || !out_shape || (closed != 0 && closed != 1)) return FC_OCCT_INVALID_INPUT;
    gp_Ax3 frame;
    std::vector<TopoDS_Wire> wires;
    std::vector<TopoDS_Edge> edges;
    auto status = profile_wires(plane, section, count, &width, 1, 0, frame,
                                wires, edges, cancel, context, error);
    if (status != FC_OCCT_OK) return status;
    const auto face = BRepBuilderAPI_MakeFace(gp_Pln(frame), wires.front()).Face();
    gp_Trsf placement;
    TopoDS_Shape ring;
    std::vector<mitre::Wall> walls;
    std::vector<mitre::Witness> rails;
    for (size_t i = 0; i < length; ++i) {
      if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
      BRepBuilderAPI_Transform placed(face, placement, true);
      // Carry each contour rigidly. Only the two external caps survive.
      const auto collect = [&](const TopoDS_Shape &piece, auto sweep) {
        TopTools_IndexedMapOfShape faces;
        TopExp::MapShapes(piece, TopAbs_FACE, faces);
        const auto remember = [&](const TopoDS_Shape &f, size_t run, size_t side, bool cap) {
          const auto at = faces.FindIndex(f);
          if (!at) return false;
          walls.push_back({faces(at), run, side, cap});
          return true;
        };
        for (size_t j = 0; j < width; ++j) {
          const auto edge = placed.ModifiedShape(edges[j]);
          if (!remember(sweep.Shape(edge), i, j, false)) return false;
          rails.push_back({sweep.FirstShape(edge), width + i, false});
          rails.push_back({sweep.LastShape(edge), width + i, true});
          if (!TopExp::FirstVertex(edges[j]).IsSame(TopExp::LastVertex(edges[j]))) {
            for (bool end : {false, true}) {
              const auto v = end ? TopExp::LastVertex(edges[j], true)
                                 : TopExp::FirstVertex(edges[j], true);
              rails.push_back({sweep.Shape(placed.ModifiedShape(v)), j, end});
            }
          }
        }
        if (!closed && !i && !remember(sweep.FirstShape(), 0, 0, true)) return false;
        if (!closed && i + 1 == length && !remember(sweep.LastShape(), 1, 0, true)) return false;
        return true;
      };
      const double *r = runs + i * 10;
      gp_Trsf step;
      if (r[9] == 0.) {
        const gp_Vec delta(r[0], r[1], r[2]);
        BRepPrimAPI_MakePrism prism(placed.Shape(), delta);
        if (!prism.IsDone() || !collect(prism.Shape(), prism.Prism())) return FC_OCCT_KERNEL;
        step.SetTranslation(delta);
      } else {
        const gp_Ax1 axis(gp_Pnt(r[3], r[4], r[5]), gp_Dir(r[6], r[7], r[8]));
        BRepPrimAPI_MakeRevol turn(placed.Shape(), axis, r[9]);
        if (!turn.IsDone() || !collect(turn.Shape(), turn.Revol())) return FC_OCCT_KERNEL;
        if (closed && length == 1 && std::abs(r[9] - 2 * std::acos(-1.)) < Precision::Angular())
          ring = turn.Shape();
        step.SetRotation(axis, r[9]);
      }
      placement.PreMultiply(step);
    }
    BRepBuilderAPI_Sewing sew(1.e-7);
    ShapeRecord record;
    if (!ring.IsNull()) {
      // A full revolution already has shared seams. Sewing a single torus
      // face would return a face instead of the original closed shell.
      record.replace_shape(ring);
    } else {
      for (const auto &wall : walls) sew.Add(wall.face);
      Handle(CancelIndicator) indicator = new CancelIndicator(cancel, context);
      sew.Perform(indicator->Start());
      if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
      const auto &shell = sew.SewedShape();
      if (shell.IsNull() || shell.ShapeType() != TopAbs_SHELL || sew.NbFreeEdges()) {
        write_error(error, "Pipe did not close – check the section at the seam");
        return FC_OCCT_KERNEL;
      }
      record.replace_shape(BRepBuilderAPI_MakeSolid(TopoDS::Shell(shell)).Solid());
    }
    if (checked_result(record, "Pipe", true, error) != FC_OCCT_OK) return FC_OCCT_KERNEL;
    prepare_result(record, {}, [&] {
      naming_inventory(record);
      for (const auto &w : rails) {
        const auto edge = ring.IsNull() ? sew.ModifiedSubShape(w.edge) : w.edge;
        for (TopExp_Explorer it(edge, TopAbs_EDGE); it.More(); it.Next())
          naming_link(record, 0, w.input, w.end ? 5 : 4, 2, it.Current());
      }
      for (const auto &w : walls) {
        const auto f = ring.IsNull() && sew.IsModified(w.face) ? sew.Modified(w.face) : w.face;
        if (w.cap) naming_link(record, 0, w.run, 6, 2, f);
        else {
          naming_link(record, 0, w.section, 3, 2, f);
          naming_link(record, 0, width + w.run, 3, 2, f);
        }
      }
    });
    const auto id = session->next_shape++;
    session->shapes.emplace(id, std::move(record));
    *out_shape = id;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_sweep_path(FcOcctSession *session, const FcOcctPlane *planes,
    const FcOcctSegment *section, size_t section_count, const FcOcctSegment *path,
    size_t path_count, const size_t *lengths, int32_t closed, const double *mitres,
    FcOcctCancelFn cancel, void *cancel_context, uint64_t *out_shape, FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (!session || !planes || !section || !path || !lengths || !out_shape ||
        !lengths[0] || !lengths[1] || (closed != 0 && closed != 1))
      return FC_OCCT_INVALID_INPUT;
    const auto publish = [&](ShapeRecord &&record) {
      if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
      const uint64_t id = session->next_shape++;
      session->shapes.emplace(id, std::move(record));
      *out_shape = id;
      return FC_OCCT_OK;
    };
    std::vector<TopoDS_Edge> edges;
    std::vector<TopoDS_Wire> wires;
    gp_Ax3 frame;
    auto status = profile_wires(planes, section, section_count, lengths, 1, 0,
        frame, wires, edges, cancel, cancel_context, out_error);
    if (status != FC_OCCT_OK) return status;
    status = profile_wires(planes + 1, path, path_count, lengths + 1, 1, 0,
        frame, wires, edges, cancel, cancel_context, out_error, !closed);
    if (status != FC_OCCT_OK) return status;

    if (mitres) {
      ShapeRecord record;
      mitre::Assembly walls;
      Handle(CancelIndicator) indicator = new CancelIndicator(cancel, cancel_context);
      if (!walls.build(edges, wires.front(), frame.Direction(), lengths[0], mitres,
                       closed, path_count, indicator->Start())) {
        if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
        write_error(out_error, "Sweep could not trim the walls at the bisector");
        return FC_OCCT_KERNEL;
      }
      record.replace_shape(walls.solid);
      if (checked_result(record, "Sweep", true, out_error) != FC_OCCT_OK)
        return FC_OCCT_KERNEL;
      prepare_result(record, {}, [&] {
        naming_inventory(record);
        for (const auto &w : walls.witnesses)
          naming_link(record, 0, w.input, w.end ? 5 : 4, 2, w.edge);
        for (const auto &wall : walls.faces) {
          if (wall.cap) {
            naming_link(record, 0, wall.run, 6, 2, wall.face);
          } else {
            naming_link(record, 0, wall.section, 3, 2, wall.face);
            naming_link(record, 0, lengths[0] + wall.run, 3, 2, wall.face);
          }
        }
      });
      return publish(std::move(record));
    }
    TopoDS_Vertex first, last;
    TopExp::Vertices(wires.back(), first, last);
    BRepOffsetAPI_MakePipeShell pipe(wires.back());
    pipe.SetIsBuildHistory(true);
    pipe.SetMode(frame.Direction());
    pipe.SetTolerance(1.e-9, 1.e-9, 1.e-9);
    // The limit applies to one path curve. A long spline needs several
    // segments for each of its spans. Every pole is a record in path_count.
    pipe.SetMaxSegments(static_cast<Standard_Integer>(std::max<size_t>(256, 32 * path_count)));
    pipe.SetMaxDegree(14);
    pipe.Add(wires.front(), first, false, false);
    Handle(CancelIndicator) indicator = new CancelIndicator(cancel, cancel_context);
    pipe.Build(indicator->Start());
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    if (!pipe.IsDone() || pipe.ErrorOnSurface() > 1.e-7 || !pipe.MakeSolid()) {
      write_error(out_error, "Sweep could not build a solid within 0.0000001 mm");
      return FC_OCCT_KERNEL;
    }
    ShapeRecord record;
    record.replace_shape(pipe.Shape());
    if (checked_result(record, "Sweep", true, out_error) != FC_OCCT_OK)
      return FC_OCCT_KERNEL;
    // Each side belongs to both Generated lists. Keep the original wire
    // identities and omit the duplicated section at a closed seam.
    std::vector<FcOcctSegment> sources(section, section + lengths[0]);
    sources.insert(sources.end(), path, path + lengths[1]);
    prepare_result(record, {}, [&] {
      name_sections(record, pipe, edges, sources.data(), !closed);
    });
    return publish(std::move(record));
  });
}

FcOcctStatus fc_occt_helix(FcOcctSession *session, const FcOcctPlane *plane,
    const FcOcctSegment *segments, size_t segment_count, const double *origin,
    const double *direction, const double *start, double pitch, double turns,
    int32_t left_handed, int32_t reversed, FcOcctCancelFn cancel, void *cancel_context,
    uint64_t *out_shape, FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (!session || !plane || !segments || !segment_count || !out_shape ||
        !origin || !direction || !start || !finite3(origin) || !finite3(direction) ||
        !finite3(start) || !std::isfinite(pitch) || pitch <= 0 ||
        !std::isfinite(turns) || turns <= 0 || turns > 100 ||
        (left_handed != 0 && left_handed != 1) || (reversed != 0 && reversed != 1))
      return FC_OCCT_INVALID_INPUT;
    std::vector<TopoDS_Edge> edges;
    std::vector<TopoDS_Wire> wires;
    gp_Ax3 frame;
    const auto status = profile_wires(plane, segments, segment_count, &segment_count,
        1, 0, frame, wires, edges, cancel, cancel_context, out_error);
    if (status != FC_OCCT_OK) return status;

    const gp_Pnt base(origin[0], origin[1], origin[2]);
    const gp_Dir axis(direction[0], direction[1], direction[2]);
    const gp_Vec offset(base, gp_Pnt(start[0], start[1], start[2]));
    const double height = offset.Dot(gp_Vec(axis));
    const gp_Vec radial = offset - gp_Vec(axis) * height;
    const gp_Ax3 cylinder(base, axis, gp_Dir(radial));
    Handle(Geom_CylindricalSurface) surface =
        new Geom_CylindricalSurface(cylinder, radial.Magnitude());
    const double rotation = (left_handed == reversed ? 2. : -2.) * std::acos(-1.);
    const double travel = reversed ? -pitch : pitch;
    Handle(Geom2d_Line) line =
        new Geom2d_Line(gp_Pnt2d(0, height), gp_Dir2d(rotation, travel));
    const double length = std::hypot(rotation, travel) * turns;
    BRepBuilderAPI_MakeWire path;
    // A single long patch loses precision in the ordinary volume integral.
    // Use the fewest equal patches of at most one turn: a count that exceeds
    // a whole number by rounding, such as 0.9 / 0.3, must not leave a sliver.
    const int count = static_cast<int>(std::ceil(turns));
    for (int i = 0; i < count; ++i) {
      if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
      BRepBuilderAPI_MakeEdge part(line, surface, length * i / count, length * (i + 1) / count);
      if (!part.IsDone() ||
          !BRepLib::BuildCurves3d(part.Edge(), 1.e-9, GeomAbs_C2, 14, 96)) {
        write_error(out_error, "could not build the helical path");
        return FC_OCCT_KERNEL;
      }
      path.Add(part.Edge());
      if (!path.IsDone()) {
        write_error(out_error, "could not join the turns of the helical path");
        return FC_OCCT_KERNEL;
      }
    }
    TopoDS_Vertex first, last;
    TopExp::Vertices(path.Wire(), first, last);
    BRepOffsetAPI_MakePipeShell pipe(path.Wire());
    pipe.SetIsBuildHistory(true);
    pipe.SetMode(axis);
    pipe.SetTolerance(1.e-7, 1.e-7, 1.e-7);
    pipe.SetMaxSegments(128 * static_cast<int>(std::ceil(turns)));
    // Keep the original meridional section instead of normalising it to the tangent.
    pipe.Add(wires.front(), first, false, false);
    Handle(CancelIndicator) indicator = new CancelIndicator(cancel, cancel_context);
    pipe.Build(indicator->Start());
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    if (!pipe.IsDone() || !pipe.MakeSolid()) {
      write_error(out_error, "the helix builder could not sweep a solid");
      return FC_OCCT_KERNEL;
    }
    ShapeRecord record;
    record.replace_shape(pipe.Shape());
    if (checked_result(record, "helix", true, out_error) != FC_OCCT_OK)
      return FC_OCCT_KERNEL;
    prepare_result(record, {}, [&] { name_sections(record, pipe, edges, segments); });
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    const uint64_t id = session->next_shape++;
    session->shapes.emplace(id, std::move(record));
    *out_shape = id;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_loft(FcOcctSession *session, const FcOcctPlane *planes,
    const FcOcctSegment *segments, size_t segment_count,
    const size_t *section_lengths, size_t section_count, int32_t ruled,
    FcOcctCancelFn cancel, void *cancel_context, uint64_t *out_shape,
    FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (!session || !planes || !segments || !section_lengths || !out_shape ||
        section_count < 2 || section_count > 100 || (ruled != 0 && ruled != 1))
      return FC_OCCT_INVALID_INPUT;
    std::vector<TopoDS_Edge> edges;
    std::vector<TopoDS_Wire> wires;
    edges.reserve(segment_count);
    wires.reserve(section_count);
    size_t at = 0;
    for (size_t section = 0; section < section_count; ++section) {
      const size_t length = section_lengths[section];
      if (!length || length > segment_count - at) return FC_OCCT_INVALID_INPUT;
      gp_Ax3 frame;
      const auto status = profile_wires(&planes[section], segments + at, length, &length,
          1, 0, frame, wires, edges, cancel, cancel_context, out_error);
      if (status != FC_OCCT_OK) return status;
      at += length;
    }
    if (at != segment_count) return FC_OCCT_INVALID_INPUT;

    BRepOffsetAPI_ThruSections loft(true, ruled != 0);
    loft.CheckCompatibility(true);
    for (const auto &wire : wires) loft.AddWire(wire);
    Handle(CancelIndicator) indicator = new CancelIndicator(cancel, cancel_context);
    loft.Build(indicator->Start());
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    if (!loft.IsDone()) {
      write_error(out_error, "the loft builder could not connect the sections");
      return FC_OCCT_KERNEL;
    }
    ShapeRecord record;
    record.replace_shape(loft.Shape());
    if (checked_result(record, "loft", true, out_error) != FC_OCCT_OK) return FC_OCCT_KERNEL;
    prepare_result(record, {}, [&] {
      name_sections(record, loft, edges, segments);
    });
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    const uint64_t id = session->next_shape++;
    session->shapes.emplace(id, std::move(record));
    *out_shape = id;
    return FC_OCCT_OK;
  });
}

// Keep the side faces and their boundary edges by identity. Each inner
// wall has material on the other side. On an open path the two caps
// share those same edges with all walls, including divided Loft rims.
FcOcctStatus fc_occt_join_walls(FcOcctSession *session, const uint64_t *parts,
    size_t count, int32_t closed, int32_t crossing, FcOcctCancelFn cancel, void *cancel_context,
    uint64_t *out_shape, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !parts || count < 2 || !out_shape) return FC_OCCT_INVALID_INPUT;
    BRep_Builder builder;
    TopoDS_Solid solid;
    builder.MakeSolid(solid);
    TopoDS_Shell shell;
    builder.MakeShell(shell);
    TopoDS_Face caps[2];
    std::vector<const ShapeRecord *> walls;
    for (size_t i = 0; i < count; ++i) {
      if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
      const auto it = session->shapes.find(parts[2 * i]);
      if (it == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
      const auto &part = it->second;
      walls.push_back(&part);
      TopoDS_Face ends[2];
      for (size_t j = 0; j < part.naming_history.size(); j += 6) {
        const auto *row = part.naming_history.data() + j;
        if (row[2] == 6 && row[1] < 2 && row[3] == 2)
          ends[row[1]] = TopoDS::Face(part.sub_shapes.at(row[4]));
      }
      TopoDS_Shell sides;
      builder.MakeShell(sides);
      for (TopExp_Explorer f(part.shape, TopAbs_FACE); f.More(); f.Next()) {
        const auto face = TopoDS::Face(f.Current());
        if (!closed && (face.IsSame(ends[0]) || face.IsSame(ends[1]))) {
          // Use the outward occurrence, not the builder's history orientation.
          const int end = face.IsSame(ends[1]);
          if (!i) caps[end] = face;
          else {
            BRepBuilderAPI_MakeFace perforate(caps[end]);
            auto wire = BRepTools::OuterWire(face);
            wire.Reverse();
            perforate.Add(wire);
            if (!perforate.IsDone()) {
              write_error(error, "could not add the inner wire to the end face");
              return FC_OCCT_KERNEL;
            }
            caps[end] = perforate.Face();
          }
        } else {
          builder.Add(sides, i ? face.Reversed() : f.Current());
        }
      }
      if (!closed && (ends[0].IsNull() || ends[1].IsNull())) {
        write_error(error, "a section wall is missing an end face");
        return FC_OCCT_KERNEL;
      }
      if (closed) {
        sides.Closed(true);
        builder.Add(solid, sides);
      } else {
        // Disjoint end wires alone do not guarantee disjoint walls between
        // sections. In particular two Loft holes can exchange places. Sweep
        // and Helix carry one rigid section past a checked clearance, and on
        // a long spring this search takes most of the time.
        if (i && crossing) {
          BRepAlgoAPI_Section common;
          TopTools_ListOfShape arguments, tools;
          arguments.Append(shell);
          tools.Append(sides);
          common.SetArguments(arguments);
          common.SetTools(tools);
          common.SetNonDestructive(true);
          Handle(CancelIndicator) indicator = new CancelIndicator(cancel, cancel_context);
          common.Build(indicator->Start());
          if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
          if (!common.IsDone()) {
            write_error(error, "could not check for intersections between section walls");
            return FC_OCCT_KERNEL;
          }
          if (TopExp_Explorer(common.Shape(), TopAbs_VERTEX).More()) {
            write_error(error, "the section walls intersect or touch, "
                               "draw the holes in the same order in every sketch");
            return FC_OCCT_KERNEL;
          }
        }
        for (TopExp_Explorer f(sides, TopAbs_FACE); f.More(); f.Next())
          builder.Add(shell, f.Current());
      }
    }
    if (!closed) {
      for (const auto &cap : caps) builder.Add(shell, cap);
      shell.Closed(true);
      builder.Add(solid, shell);
    }

    ShapeRecord result;
    result.replace_shape(solid);
    if (checked_result(result, "hollow section", true, error) != FC_OCCT_OK)
      return FC_OCCT_KERNEL;
    prepare_result(result, {}, [&] {
      naming_inventory(result);
      for (size_t i = 0; i < count; ++i) {
        const auto &part = *walls[i];
        for (size_t j = 0; j < part.naming_history.size(); j += 6) {
          const auto *row = part.naming_history.data() + j;
          if (row[2] == 6) continue;
          const auto index = parts[2 * i + 1] + row[1];
          if (row[3] == 3) naming_deleted(result, 0, index, row[2]);
          else naming_link(result, 0, index, row[2], row[3], part.sub_shapes.at(row[4]));
        }
      }
      if (!closed)
        for (int end = 0; end < 2; ++end) naming_link(result, 0, end, 6, 2, caps[end]);
    });
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    const auto id = session->next_shape++;
    session->shapes.emplace(id, std::move(result));
    *out_shape = id;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_revolve(FcOcctSession *session, const FcOcctPlane *plane,
    const FcOcctSegment *segments, size_t segment_count,
    const size_t *loop_segment_counts, size_t loop_count,
    const size_t *region_loop_counts, size_t region_count,
    const double *axis_origin, const double *axis_direction, double angle,
    FcOcctCancelFn cancel, void *cancel_context, uint64_t *out_shape,
    FcOcctError *out_error) noexcept {
  if (!axis_origin || !axis_direction) return FC_OCCT_INVALID_INPUT;
  return sweep_profile(session, plane, segments, segment_count, loop_segment_counts,
                       loop_count, region_loop_counts, region_count, 0, 0,
                       axis_origin, axis_direction, angle, nullptr, false,
                       cancel, cancel_context, out_shape, out_error);
}

FcOcctStatus fc_occt_pattern_axis(FcOcctSession *session, uint64_t shape, uint64_t edge,
    int32_t rotation, double *axis, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !axis) return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    naming_inventory(found->second);
    const auto &subs = found->second.sub_shapes;
    if (edge >= subs.size() || subs[edge].ShapeType() != TopAbs_EDGE) {
      write_error(error, "a pattern reference must name an edge");
      return FC_OCCT_INVALID_INPUT;
    }
    BRepAdaptor_Curve curve(TopoDS::Edge(subs[edge]));
    gp_Ax1 line;
    if (const auto straight = ferritecad::straight_line(curve)) line = *straight;
    else if (rotation && curve.GetType() == GeomAbs_Circle) line = curve.Circle().Axis();
    else {
      write_error(error, rotation ? "a pattern axis needs a straight or circular edge"
                                  : "a pattern direction needs a straight edge");
      return FC_OCCT_INVALID_INPUT;
    }
    line.Location().Coord(axis[0], axis[1], axis[2]);
    line.Direction().Coord(axis[3], axis[4], axis[5]);
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_boolean(FcOcctSession *session, int32_t kind,
                         uint64_t target, const uint64_t *tool_ids, size_t tool_count,
                         int32_t simplify, const FcOcctPattern *pattern,
                         FcOcctCancelFn cancel, void *cancel_context,
                         uint64_t *out_shape, double *out_removed_volume,
                         FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (session == nullptr || out_shape == nullptr ||
        out_removed_volume == nullptr) {
      write_error(out_error, "fc_occt_boolean was given a null argument");
      return FC_OCCT_INVALID_INPUT;
    }
    if (kind < 0 || kind > 2) {
      write_error(out_error, "fc_occt_boolean was given an unknown operation " +
                                 std::to_string(kind));
      return FC_OCCT_INVALID_INPUT;
    }
    const std::string operation = kind == 0 ? "cut" : kind == 1 ? "fuse" : "common";
    if (!tool_ids || tool_count == 0 || (pattern && tool_count != 1)) {
      write_error(out_error, "invalid boolean tool list");
      return FC_OCCT_INVALID_INPUT;
    }
    const uint64_t tool = tool_ids[0];
    if (target == tool && kind == 0) {
      write_error(out_error, "a cut needs two different shapes");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto target_found = session->shapes.find(target);
    if (target_found == session->shapes.end()) {
      write_error(out_error, "shape " + std::to_string(target) +
                                 " was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }
    const auto tool_found = session->shapes.find(tool);
    if (tool_found == session->shapes.end()) {
      write_error(out_error, "shape " + std::to_string(tool) +
                                 " was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }
    if (cancelled(cancel, cancel_context)) {
      write_error(out_error, "the " + operation + " was cancelled before it began");
      return FC_OCCT_CANCELLED;
    }

    // Measured before, so "this removed material" is a difference rather than
    // a guess about what a smaller number means.
    const double before = input_volume(target_found->second, session->input_integral);

    BRepAlgoAPI_BooleanOperation algorithm;
    algorithm.SetOperation(kind == 0 ? BOPAlgo_CUT : kind == 1 ? BOPAlgo_FUSE : BOPAlgo_COMMON);
    // Earlier feature results remain live and may be archived or resolved
    // after this operation. Copy any sub-shape the boolean needs to update.
    algorithm.SetNonDestructive(true);
    TopTools_ListOfShape arguments;
    arguments.Append(target_found->second.shape);
    TopTools_ListOfShape tools;
    std::vector<ShapeRecord> copies;
    std::vector<TopoDS_Shape> inputs{target_found->second.shape};
    if (!pattern) {
      for (size_t i = 0; i < tool_count; ++i) {
        const auto item = session->shapes.find(tool_ids[i]);
        if (item == session->shapes.end()) {
          write_error(out_error, "a boolean tool was released or never existed");
          return FC_OCCT_UNKNOWN_HANDLE;
        }
        tools.Append(item->second.shape);
        inputs.push_back(item->second.shape);
      }
    } else {
      inputs.push_back(tool_found->second.shape);
      const auto centres = pattern->centres;
      const auto columns = pattern->columns;
      if (pattern->count < 2 || pattern->count > 1000u ||
          pattern->kind > 3 || (pattern->kind == 3 && (!centres || pattern->count != 2)) ||
          (centres && (!pattern->translations || !pattern->missing || kind != 0)) ||
          (columns && (columns < 2 || pattern->count % columns != 0 ||
                       pattern->kind != 0 || !finite3(pattern->row_step))) ||
          (pattern->kind == 2 && pattern->count != 2) ||
          !finite3(pattern->origin) || !finite3(pattern->direction) ||
          !std::isfinite(pattern->step) || (pattern->kind != 2 && pattern->step == 0)) {
        write_error(out_error, "invalid pattern placement");
        return FC_OCCT_INVALID_INPUT;
      }
      const auto &p = pattern->origin;
      const auto &v = pattern->direction;
      const gp_Pnt origin(p[0], p[1], p[2]);
      const gp_Dir dir(v[0], v[1], v[2]);
      naming_inventory(tool_found->second);
      const size_t group = centres ? centres : 1;
      const size_t total = group * (pattern->count - 1);
      if (total > 1000) {
        write_error(out_error, "a pattern may place at most 1000 drill tools per source");
        return FC_OCCT_INVALID_INPUT;
      }
      TopTools_IndexedMapOfShape supports;
      if (!tool_found->second.boss_axes.empty())
        TopExp::MapShapes(target_found->second.shape, TopAbs_SOLID, supports);
      copies.resize(total);
      for (size_t i = 0; i < total; ++i) {
        const size_t k = i / group + 1;
        if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
        gp_Trsf move;
        switch (pattern->kind) {
        case 0: {
          const auto &r = pattern->row_step;
          const size_t col = columns ? k % columns : k;
          const size_t row = columns ? k / columns : 0;
          move.SetTranslation(gp_Vec(dir) * (col * pattern->step) +
                              gp_Vec(r[0], r[1], r[2]) * row);
          break;
        }
        case 1: move.SetRotation(gp_Ax1(origin, dir), k * pattern->step); break;
        case 2: move.SetMirror(gp_Ax2(origin, dir)); break;
        case 3: break;
        }
        if (centres) {
          const auto &d = pattern->translations[i % group];
          if (!finite3(d)) {
            write_error(out_error, "non-finite hole translation");
            return FC_OCCT_INVALID_INPUT;
          }
          gp_Trsf point;
          point.SetTranslation(gp_Vec(d[0], d[1], d[2]));
          move.Multiply(point);
        }
        for (const auto &axis : tool_found->second.boss_axes) {
          const auto placed = axis.Transformed(move);
          if (!supports_post(supports, placed.Location(), gp_Vec(placed.Direction()),
                            cancel, cancel_context)) {
            if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
            write_error(out_error, "Boss instance " + std::to_string(k) +
                        " needs a supporting face under each post");
            return FC_OCCT_KERNEL;
          }
        }
        BRepBuilderAPI_Transform transform(tool_found->second.shape, move, true);
        auto &copy = copies[i];
        copy.replace_shape(transform.Shape());
        tools.Append(copy.shape);
        // Preserve source slots through the transform, including reversed mirror faces.
        for (const auto &sub : tool_found->second.sub_shapes) {
          const auto &mapped = transform.ModifiedShape(sub);
          if (mapped.IsNull() || mapped.ShapeType() != sub.ShapeType() ||
              copy.sub_shape_ids.Contains(mapped)) {
            write_error(out_error, "pattern transform lost source history");
            return FC_OCCT_KERNEL;
          }
          copy.remember(mapped);
          // A single compound can contain hundreds of posts. Small tools
          // already poll once per transform before entering this loop.
          if (copy.sub_shapes.size() % 1024 == 0 && cancelled(cancel, cancel_context))
            return FC_OCCT_CANCELLED;
        }
      }
    }
    algorithm.SetArguments(arguments);
    algorithm.SetTools(tools);
    algorithm.SetRunParallel(!session->force_serial_booleans &&
                             ferritecad::parallel_boolean(tools.Extent()));
    if (algorithm.RunParallel()) ++session->pass_counts.parallel_booleans;
    Handle(CancelIndicator) indicator = new CancelIndicator(cancel, cancel_context);
    Message_ProgressRange range = indicator->Start();
    algorithm.Build(range);

    if (cancelled(cancel, cancel_context)) {
      write_error(out_error, "the " + operation + " was cancelled");
      return FC_OCCT_CANCELLED;
    }
    if (!algorithm.IsDone()) {
      std::ostringstream reported;
      algorithm.DumpErrors(reported);
      const std::string detail = reported.str();
      write_error(out_error, detail.empty()
                                 ? "the boolean did not complete"
                                 : "the boolean did not complete: " + detail);
      return FC_OCCT_KERNEL;
    }

    // Remove internal seams between coplanar Body faces before asking
    // for history. SimplifyResult merges its changes into the same history.
    // Merging an old seam of the target also changes the last digits of its
    // integral, so measure what a cut left before that.
    std::optional<double> left;
    if (simplify) {
      if (kind == 0) left = result_properties(algorithm.Shape(), false, true).volume;
      algorithm.SimplifyResult();
    }
    const TopoDS_Shape &produced = algorithm.Shape();
    // Validate the complete result before recording its provenance.
    const TopoDS_Shape &result_shape = produced;

    ShapeRecord record;
    record.replace_shape(result_shape);
    const auto status = checked_result(record,
        kind == 0 ? "cut" : kind == 1 ? "add" : "intersect", true, out_error);
    if (status != FC_OCCT_OK)
      return pattern && status == FC_OCCT_UNSUPPORTED ? FC_OCCT_KERNEL : status;
    const double removed = before - left.value_or(record.properties->volume);
    if (!std::isfinite(removed)) {
      write_error(out_error, "the " + operation + " produced a non-finite volume change");
      return FC_OCCT_KERNEL;
    }
    // Contact alone can split a face of the target. Its integral then
    // differs in the last place without any material removed.
    if (!pattern && kind == 0 && removed <= 1e-14 * before) {
      write_error(out_error,
                  "the tool removed no material, so this is not a cut");
      return FC_OCCT_UNSUPPORTED;
    }

    naming_inventory(target_found->second);
    for (size_t i = 0; i < tool_count; ++i)
      naming_inventory(session->shapes.at(tool_ids[i]));

    prepare_result(record, inputs, [&] {
      naming_inventory(record);
      naming_operation(record, algorithm, target, target_found->second);
      if (!pattern) {
        for (size_t i = 0; i < tool_count; ++i)
          naming_operation(record, algorithm, tool_ids[i], session->shapes.at(tool_ids[i]));
      }
      for (size_t i = 0; i < copies.size(); ++i) {
        if (cancelled(cancel, cancel_context)) return;
        naming_operation(record, algorithm, tool, copies[i], i + 1);
      }
    });
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    if (pattern) {
      std::set<size_t> absent;
      for (size_t i = 1; i <= copies.size(); ++i) absent.insert(i);
      const auto &contacts = tool_found->second.rib_contacts;
      for (size_t i = 0; i < record.naming_history.size(); i += 6) {
        if (i % (6 * 1024) == 0 && cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
        const auto *row = &record.naming_history[i];
        // Every wall-contact face must disappear into the fuse. A kept face
        // or even a trimmed remnant means the web is exposed at that wall.
        if ((row[2] >> 8) && row[3] <= 1 &&
            std::binary_search(contacts.begin(), contacts.end(), row[1])) {
          write_error(out_error, "Rib instance " + std::to_string(row[2] >> 8) +
                      " does not reach the supporting walls across its thickness");
          return FC_OCCT_KERNEL;
        }
        // A tool pointing away can imprint just its entry disk on the stock.
        // Even then roundoff can make the volume difference slightly positive.
        if (pattern->centres && row[1] == pattern->entry_face) continue;
        if (row[3] != 3 && row[5] == 0 && (row[2] & 255) == 0) absent.erase(row[2] >> 8);
      }
      if (!absent.empty()) {
        std::ostringstream message;
        if (pattern->centres) *pattern->missing = *absent.begin();
        message << (absent.size() == 1 ? "instance " : "instances ");
        size_t left = absent.size();
        for (auto k : absent) {
          message << k;
          if (--left) message << (left == 1 ? " and " : ", ");
        }
        message << " of " << pattern->count << (absent.size() == 1 ? " leaves" : " leave")
                << " no face in the result";
        write_error(out_error, message.str());
        return FC_OCCT_KERNEL;
      }
      if (kind == 0 && removed <= 0.0) {
        write_error(out_error, pattern->kind == 3 ? "the holes removed no material"
                                                   : "the pattern removed no material");
        return FC_OCCT_KERNEL;
      }
    }
    const uint64_t id = session->next_shape++;
    session->shapes.emplace(id, std::move(record));
    *out_shape = id;
    *out_removed_volume = std::max(0.0, removed);
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_support_plane(FcOcctSession *session, uint64_t shape,
    const uint64_t *faces, size_t count, double linear, double angular,
    double *out_plane, FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (!session || !faces || !count || !out_plane ||
        !std::isfinite(linear) || !std::isfinite(angular) || linear <= 0 || angular <= 0)
      return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    naming_inventory(found->second);
    gp_Pln common;
    gp_Dir outward;
    for (size_t i = 0; i < count; ++i) {
      double p[3], n[3], area;
      // The exact occurrence in the solid supplies orientation, including indirect U/V frames.
      const auto status = fc_occt_face_plane(session, shape, faces[i], p, n, &area, out_error);
      if (status != FC_OCCT_OK) return status;
      const gp_Pnt point(p[0], p[1], p[2]);
      const gp_Dir normal(n[0], n[1], n[2]);
      if (i == 0) { common = gp_Pln(point, normal); outward = normal; }
      else if (!outward.IsEqual(normal, angular) || common.Distance(point) > linear) {
        write_error(out_error, "face descendants do not lie in one plane with one outward normal");
        return FC_OCCT_INVALID_INPUT;
      }
    }
    const gp_Pnt point = common.Location();
    out_plane[0] = point.X(); out_plane[1] = point.Y(); out_plane[2] = point.Z();
    out_plane[3] = outward.X(); out_plane[4] = outward.Y(); out_plane[5] = outward.Z();
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_section(FcOcctSession *session, const FcOcctDrawingPart *part,
    size_t axis, double offset, double *area, FcOcctLineFn emit, void *output,
    FcOcctCancelFn cancel, void *token, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !part || !area || !emit || !output || axis > 2 || !std::isfinite(offset))
      return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(part->shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    const double *m = part->rows;
    gp_Trsf location;
    location.SetValues(m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7],
                       m[8], m[9], m[10], m[11]);
    const auto solid = found->second.shape.Moved(TopLoc_Location(location));
    const gp_Dir normal(axis == 0, axis == 1, axis == 2);
    const gp_Pnt origin(normal.XYZ() * offset);
    const auto plane = BRepBuilderAPI_MakeFace(gp_Pln(origin, normal)).Face();
    Handle(CancelIndicator) indicator = new CancelIndicator(cancel, token);
    BRepAlgoAPI_Common section;
    NCollection_List<TopoDS_Shape> bodies, tools;
    bodies.Append(solid);
    tools.Append(plane);
    section.SetArguments(bodies);
    section.SetTools(tools);
    section.SetNonDestructive(true);
    section.Build(indicator->Start());
    if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
    if (!section.IsDone() || section.HasErrors()) return FC_OCCT_KERNEL;
    GProp_GProps properties;
    BRepGProp::SurfaceProperties(section.Shape(), properties);
    *area = properties.Mass();
    // Emit each face boundary, including inner wires. Paired internal
    // edges cancel in the even-odd fill. Ignore isolated tangent edges.
    for (TopExp_Explorer f(section.Shape(), TopAbs_FACE); f.More(); f.Next()) {
      for (TopExp_Explorer it(f.Current(), TopAbs_EDGE); it.More(); it.Next()) {
        if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
        const auto edge = TopoDS::Edge(it.Current());
        if (BRep_Tool::Degenerated(edge)) continue;
        const BRepAdaptor_Curve curve(edge);
        const int n = curve.NbIntervals(GeomAbs_C2);
        NCollection_Array1<double> knots(1, n + 1);
        curve.Intervals(knots, GeomAbs_C2);
        for (int i = 1; i <= n; ++i) {
          GCPnts_UniformDeflection span(curve, 0.0005, knots(i), knots(i+1), true);
          if (!span.IsDone() || span.NbPoints() < 2) return FC_OCCT_KERNEL;
          const int u = axis == 0 ? 2 : 1, v = axis == 2 ? 2 : 3;
          for (int j = 2; j <= span.NbPoints(); ++j) {
            const auto a = span.Value(j-1), b = span.Value(j);
            emit(output, 0, 0, a.Coord(u), a.Coord(v), b.Coord(u), b.Coord(v));
          }
        }
      }
    }
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_drawing(FcOcctSession *session, const FcOcctDrawingPart *parts,
    size_t count, uint8_t *omitted, const uint64_t *walls, size_t wall_count, const int32_t *views, size_t view_count, double scale,
    uint8_t sheet, FcOcctProgressFn progress, FcOcctLineFn emit, void *output, FcOcctCancelFn cancel,
    void *token, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !parts || !count || !omitted || !progress || !emit || !output || !views || !view_count ||
        !(scale > 0) || !std::isfinite(scale))
      return FC_OCCT_INVALID_INPUT;
    return drawing_lines(session, parts, count, omitted, walls, wall_count, views, view_count, scale, sheet, progress, emit, output, cancel, token, error);
  });
}

FcOcctStatus fc_occt_body_bounds(FcOcctSession *session, const FcOcctDrawingPart *part,
    uint8_t quick, double *out, FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (!session || !part || !out || quick > 1) return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(part->shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    const auto *m = part->rows;
    gp_Trsf world;
    world.SetValues(m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7],
                    m[8], m[9], m[10], m[11]);
    const auto placed = found->second.shape.Moved(TopLoc_Location(world));
    const auto box = quick ? view_bounds(placed) : measurement_bounds(placed);
    if (box.IsVoid() || box.IsOpen()) {
      write_error(out_error, "the body has no finite bounds");
      return FC_OCCT_KERNEL;
    }
    box.Get(out[0], out[1], out[2], out[3], out[4], out[5]);
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_projected_bounds(FcOcctSession *session, uint64_t shape,
    const double *direction, double *out_bounds, FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (!session || !direction || !out_bounds || !finite3(direction))
      return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    const gp_Ax3 frame(gp_Pnt(0, 0, 0), gp_Dir(direction[0], direction[1], direction[2]));
    gp_Trsf to_frame;
    to_frame.SetTransformation(frame);
    Bnd_Box bounds;
    // Analytic surfaces, without mesh deflection or per-entity tolerance inflation.
    BRepBndLib::AddOptimal(found->second.shape.Moved(TopLoc_Location(to_frame)),
                          bounds, false, false);
    if (bounds.IsVoid() || bounds.IsWhole()) return FC_OCCT_KERNEL;
    double x0, y0, z0, x1, y1, z1;
    bounds.Get(x0, y0, z0, x1, y1, z1);
    out_bounds[0] = z0;
    out_bounds[1] = z1;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_naming_data(FcOcctSession *session, uint64_t shape,
                                  int32_t history, uint64_t *out, size_t capacity,
                                  size_t *count, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !count) {
      write_error(error, "complete naming data requires a session and count");
      return FC_OCCT_INVALID_INPUT;
    }
    auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    auto &record = found->second;
    if (history && record.decoded && record.naming_history.empty()) {
      write_error(error, "the restored B-Rep has no operation provenance");
      return FC_OCCT_UNSUPPORTED;
    }
    naming_inventory(record);
    if (!history && record.naming_topology.empty()) {
      // Visit each face boundary once; the index preserves IsSame identity,
      // including seams with one incident face, without a scan per entity.
      std::vector<std::vector<uint64_t>> incidence(record.sub_shapes.size());
      for (size_t f = 0; f < record.sub_shapes.size(); ++f) {
        const auto &face = record.sub_shapes[f];
        if (face.ShapeType() != TopAbs_FACE) continue;
        for (auto kind : {TopAbs_EDGE, TopAbs_VERTEX}) {
          TopTools_IndexedMapOfShape members;
          TopExp::MapShapes(face, kind, members);
          for (int i = 1; i <= members.Extent(); ++i) {
            const int index = record.sub_shape_ids.FindIndex(members(i));
            if (!index) throw std::runtime_error("face boundary absent from inventory");
            incidence[index - 1].push_back(f);
          }
        }
      }
      for (size_t i = 0; i < record.sub_shapes.size(); ++i) {
        const auto kind = naming_kind(record.sub_shapes[i]);
        record.naming_topology.insert(record.naming_topology.end(), {i, kind, UINT64_MAX});
        for (auto f : incidence[i])
          record.naming_topology.insert(record.naming_topology.end(), {i, kind, f});
      }
    }
    const std::vector<uint64_t> &words =
        history ? record.naming_history : record.naming_topology;
    *count = words.size();
    if (!capacity) return FC_OCCT_OK;
    if (!out || capacity < words.size()) return FC_OCCT_INVALID_INPUT;
    std::copy(words.begin(), words.end(), out);
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_sub_shape_count(FcOcctSession *session, uint64_t shape,
                                     size_t *out_count,
                                     FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (session == nullptr || out_count == nullptr) {
      write_error(out_error, "fc_occt_sub_shape_count was given a null argument");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) {
      write_error(out_error, "shape " + std::to_string(shape) +
                                 " was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }
    *out_count = found->second.sub_shapes.size();
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_between(FcOcctSession *session, const FcOcctElement elements[2],
                             FcOcctCancelFn cancel, void *context, FcOcctBetween *out,
                             FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !elements || !out) return FC_OCCT_INVALID_INPUT;
    *out = {};
    std::vector<TopoDS_Shape> parts[2];
    Support supports[2];
    for (int i = 0; i < 2; ++i) {
      if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
      const auto &e = elements[i];
      const auto found = session->shapes.find(e.shape);
      if (found == session->shapes.end()) {
        write_error(error, "the measured shape is no longer available");
        return FC_OCCT_UNKNOWN_HANDLE;
      }
      const auto &record = found->second;
      TopoDS_Shape shape = record.shape;
      if (e.kind != FC_OCCT_MEASURE_BODY) {
        if (e.index >= record.sub_shapes.size() || (shape = record.sub_shapes[e.index]).IsNull() ||
            !((e.kind == FC_OCCT_MEASURE_FACE && shape.ShapeType() == TopAbs_FACE) ||
              (e.kind == FC_OCCT_MEASURE_EDGE && shape.ShapeType() == TopAbs_EDGE) ||
              (e.kind == FC_OCCT_MEASURE_VERTEX && shape.ShapeType() == TopAbs_VERTEX))) {
          write_error(error, "the measured part is missing or has the wrong kind");
          return FC_OCCT_INVALID_INPUT;
        }
      }
      const double *m = e.world;
      gp_Trsf world;
      world.SetValues(m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8], m[9], m[10], m[11]);
      if (world.Form() != gp_Identity) shape = BRepBuilderAPI_Transform(shape, world).Shape();
      if (e.kind != FC_OCCT_MEASURE_BODY) supports[i] = support_of(shape);
      components(shape, parts[i]);
      if (parts[i].empty()) {
        write_error(error, "the measured element is empty");
        return FC_OCCT_INVALID_INPUT;
      }
    }
    if (supports[0].kind != Support::Other && supports[1].kind != Support::Other) {
      Bnd_Box bounds;
      for (const auto &side : parts)
        for (const auto &part : side) BRepBndLib::Add(part, bounds, false);
      relation_of(supports[0], supports[1], std::sqrt(bounds.SquareExtent()), *out);
    }
    Handle(CancelIndicator) indicator = new CancelIndicator(cancel, context);
    out->distance = std::numeric_limits<double>::infinity();
    for (const auto &a : parts[0]) {
      for (const auto &b : parts[1]) {
        if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
        if (out->relation == FC_OCCT_PLANES) {
          if (plane_witness(a, b, 0, indicator, *out) ||
              plane_witness(b, a, 1, indicator, *out)) return FC_OCCT_OK;
          if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
        }
        BRepExtrema_DistShapeShape search;
        search.SetDeflection(1.e-9);
        search.LoadS1(a);
        search.LoadS2(b);
        const bool done = search.Perform(indicator->Start());
        if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
        if (!done || search.NbSolution() == 0) {
          write_error(error, "no closest points found on the selected geometry");
          return FC_OCCT_KERNEL;
        }
        for (int n = 1; n <= search.NbSolution(); ++n) {
          const auto &p = search.PointOnShape1(n);
          const auto &q = search.PointOnShape2(n);
          const double distance = p.Distance(q);
          if (distance >= out->distance) continue;
          out->distance = distance;
          p.Coord(out->points[0][0], out->points[0][1], out->points[0][2]);
          q.Coord(out->points[1][0], out->points[1][1], out->points[1][2]);
          if (distance == 0) return FC_OCCT_OK;
        }
      }
    }
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_measure(FcOcctSession *session, uint64_t shape,
                            int32_t kind, uint64_t index, FcOcctProperties *out,
                            FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (!session || !out) {
      write_error(out_error, "fc_occt_measure was given a null argument");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) {
      write_error(out_error, "the measured shape was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }
    *out = {};
    const auto &record = found->second;
    if (kind == FC_OCCT_MEASURE_BODY) {
      const auto &body = record.shape;
      const auto box = measurement_bounds(body);
      if (box.IsVoid() || box.IsOpen()) {
        write_error(out_error, "the body has no finite bounds");
        return FC_OCCT_KERNEL;
      }
      double x, y, z, a, b, c;
      box.Get(x, y, z, a, b, c);
      out->dimensions[0] = a - x;
      out->dimensions[1] = b - y;
      out->dimensions[2] = c - z;
      GProp_GProps material;
      const auto patches = smooth_patches(body);
      volume_properties(patches, material);
      material.CentreOfMass().Coord(out->centre[0], out->centre[1], out->centre[2]);
      const auto inertia = material.MatrixOfInertia();
      for (int i = 0; i < 3; ++i) out->moments[i] = inertia.Value(i + 1, i + 1);
      out->volume = material.Mass();
      out->area = measured_area(patches);
      // A through hole shares the outer shell. Only separate inner shells
      // bound sealed voids, and their orientation reverses the signed volume.
      for (TopExp_Explorer it(body, TopAbs_SOLID); it.More(); it.Next()) {
        ++out->solids;
        const auto &solid = TopoDS::Solid(it.Current());
        const auto outer = BRepClass3d::OuterShell(solid);
        if (outer.IsNull()) {
          write_error(out_error, "a solid has no outer shell");
          return FC_OCCT_KERNEL;
        }
        for (TopExp_Explorer sh(solid, TopAbs_SHELL); sh.More(); sh.Next()) {
          if (sh.Current().IsSame(outer)) continue;
          ++out->cavities;
          GProp_GProps enclosed;
          volume_properties(smooth_patches(sh.Current()), enclosed);
          out->cavity_volume += std::abs(enclosed.Mass());
        }
      }
      return FC_OCCT_OK;
    }
    if (index >= record.sub_shapes.size() || record.sub_shapes[index].IsNull()) {
      write_error(out_error, "the measured entity is missing from this shape");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto &part = record.sub_shapes[index];
    GProp_GProps props;
    if (kind == FC_OCCT_MEASURE_EDGE && part.ShapeType() == TopAbs_EDGE) {
      const auto &edge = TopoDS::Edge(part);
      if (BRep_Tool::Degenerated(edge)) {
        write_error(out_error, "this edge is degenerate and has no measurable curve");
        return FC_OCCT_INVALID_INPUT;
      }
      BRepGProp::LinearProperties(edge, props);
      out->length = props.Mass();
      const BRepAdaptor_Curve curve(edge);
      if (curve.GetType() == GeomAbs_Ellipse) out->length = GCPnts_AbscissaPoint::Length(curve, 1.e-11);
      if (curve.GetType() == GeomAbs_Circle) out->radius = curve.Circle().Radius();
      return FC_OCCT_OK;
    }
    if (kind == FC_OCCT_MEASURE_FACE && part.ShapeType() == TopAbs_FACE) {
      out->area = measured_area(smooth_patches(part));
      const BRepAdaptor_Surface surface(TopoDS::Face(part));
      const char *label = "other";
      if (ferritecad::face_plane(surface)) label = "plane";
      else switch (surface.GetType()) {
      case GeomAbs_Cylinder:
        label = "cylinder";
        out->radius = surface.Cylinder().Radius();
        break;
      case GeomAbs_Cone: label = "cone"; break;
      case GeomAbs_Sphere: label = "sphere"; break;
      case GeomAbs_Torus: label = "torus"; break;
      case GeomAbs_BezierSurface: label = "Bezier"; break;
      case GeomAbs_BSplineSurface: label = "B-spline"; break;
      case GeomAbs_SurfaceOfRevolution: label = "surface of revolution"; break;
      case GeomAbs_SurfaceOfExtrusion: label = "surface of extrusion"; break;
      case GeomAbs_OffsetSurface: label = "offset surface"; break;
      default: break;
      }
      std::copy_n(label, std::min(std::strlen(label), sizeof(out->surface) - 1), out->surface);
      return FC_OCCT_OK;
    }
    write_error(out_error, "the measured entity has the wrong kind");
    return FC_OCCT_INVALID_INPUT;
  });
}

FcOcctStatus fc_occt_shape_stats(FcOcctSession *session, uint64_t shape,
                                 uint64_t *out_face_count, double *out_volume,
                                 FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (session == nullptr || out_face_count == nullptr ||
        out_volume == nullptr) {
      write_error(out_error, "fc_occt_shape_stats was given a null argument");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) {
      write_error(out_error, "shape " + std::to_string(shape) +
                                 " was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }

    uint64_t faces = 0;
    for (TopExp_Explorer it(found->second.shape, TopAbs_FACE); it.More();
         it.Next()) {
      ++faces;
    }
    *out_face_count = faces;
    *out_volume = volume_integral(found->second.shape);
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_face_surface(FcOcctSession *session, uint64_t shape,
                                  uint64_t face, int32_t *out_kind,
                                  double *out_radius,
                                  FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (session == nullptr || out_kind == nullptr || out_radius == nullptr) {
      write_error(out_error, "fc_occt_face_surface was given a null argument");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) {
      write_error(out_error, "shape " + std::to_string(shape) +
                                 " was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }
    if (face >= found->second.sub_shapes.size()) {
      write_error(out_error, "sub-shape " + std::to_string(face) +
                                 " was never handed out for this shape");
      return FC_OCCT_INVALID_INPUT;
    }
    const TopoDS_Shape &sub = found->second.sub_shapes[face];
    if (sub.IsNull() || sub.ShapeType() != TopAbs_FACE) {
      write_error(out_error, "sub-shape " + std::to_string(face) +
                                 " is not a face, so it lies on no surface");
      return FC_OCCT_INVALID_INPUT;
    }
    // Asked of the face's own surface rather than inferred from its mesh: a
    // triangulated approximation of a cylinder would answer PLANE many times
    // over, which is exactly the difference this call exists to report.
    const BRepAdaptor_Surface adaptor(TopoDS::Face(sub));
    *out_radius = 0.0;
    if (ferritecad::face_plane(adaptor)) *out_kind = FC_OCCT_SURFACE_PLANE;
    else switch (adaptor.GetType()) {
    case GeomAbs_Cylinder:
      *out_kind = FC_OCCT_SURFACE_CYLINDER;
      *out_radius = adaptor.Cylinder().Radius();
      break;
    case GeomAbs_Cone:
      *out_kind = FC_OCCT_SURFACE_CONE;
      break;
    default:
      *out_kind = FC_OCCT_SURFACE_OTHER;
      break;
    }
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_cylinder_axis(FcOcctSession *session, uint64_t shape,
                                  uint64_t face, double *out_origin,
                                  double *out_direction,
                                  FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (out_origin == nullptr || out_direction == nullptr) {
      write_error(out_error, "cylinder axis needs two length-3 output arrays");
      return FC_OCCT_INVALID_INPUT;
    }
    int32_t kind = FC_OCCT_SURFACE_OTHER;
    double radius = 0.0;
    const auto status = fc_occt_face_surface(session, shape, face, &kind, &radius, out_error);
    if (status != FC_OCCT_OK) return status;
    if (kind != FC_OCCT_SURFACE_CYLINDER) {
      write_error(out_error, "the named face is not cylindrical");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto &sub = session->shapes.at(shape).sub_shapes[face];
    const BRepAdaptor_Surface adaptor(TopoDS::Face(sub));
    const auto axis = adaptor.Cylinder().Axis();
    for (int i = 0; i < 3; ++i) {
      out_origin[i] = axis.Location().Coord(i + 1);
      out_direction[i] = axis.Direction().Coord(i + 1);
    }
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_face_plane(FcOcctSession *session, uint64_t shape,
                                uint64_t face, double *out_origin,
                                double *out_normal, double *out_area,
                                FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (out_origin == nullptr || out_normal == nullptr || out_area == nullptr) {
      write_error(out_error, "face plane needs two length-3 output arrays and an area");
      return FC_OCCT_INVALID_INPUT;
    }
    int32_t kind = FC_OCCT_SURFACE_OTHER;
    double radius = 0.0;
    const auto status =
        fc_occt_face_surface(session, shape, face, &kind, &radius, out_error);
    if (status != FC_OCCT_OK) return status;
    if (kind != FC_OCCT_SURFACE_PLANE) {
      write_error(out_error, "the named face is not planar");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto &record = session->shapes.at(shape);
    const auto &sub = record.sub_shapes[face];
    // A builder's Generated face may have a different orientation from the
    // occurrence in the solid. Recover that occurrence by exact identity,
    // as the named archive reader does, never by location or surface shape.
    TopoDS_Face planar;
    for (TopExp_Explorer it(record.shape, TopAbs_FACE); it.More(); it.Next()) {
      if (it.Current().IsSame(sub)) {
        planar = TopoDS::Face(it.Current());
        break;
      }
    }
    if (planar.IsNull()) {
      write_error(out_error, "the named planar face is not part of its solid");
      return FC_OCCT_KERNEL;
    }
    const BRepAdaptor_Surface adaptor(planar);
    const gp_Pln plane = ferritecad::face_plane(adaptor).value();
    GProp_GProps properties;
    BRepGProp::SurfaceProperties(planar, properties);
    // Face orientation is topological. Its centre of mass can lie in a hole
    // or outside a concave trim, so probing near that point is not a way to
    // tell which side contains material.
    // U/V may form an indirect placement: UReverse/VReverse changes the
    // parametrization without changing gp_Pln's main axis. The surface
    // normal is dP/du cross dP/dv, before applying the face's orientation.
    gp_Dir normal =
        plane.Position().XDirection().Crossed(plane.Position().YDirection());
    if (planar.Orientation() == TopAbs_REVERSED) {
      normal.Reverse();
    } else if (planar.Orientation() != TopAbs_FORWARD) {
      write_error(out_error, "the named planar face has no boundary orientation");
      return FC_OCCT_KERNEL;
    }
    for (int i = 0; i < 3; ++i) {
      out_origin[i] = plane.Location().Coord(i + 1);
      out_normal[i] = normal.Coord(i + 1);
    }
    *out_area = properties.Mass();
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_turn_section(FcOcctSession *session, uint64_t shape,
                                  uint64_t face, double *out, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!out) return FC_OCCT_INVALID_INPUT;
    int32_t kind;
    double radius;
    const auto status = fc_occt_face_surface(session, shape, face, &kind, &radius, error);
    if (status != FC_OCCT_OK) return status;
    const auto &sub = session->shapes.at(shape).sub_shapes[face];
    const BRepAdaptor_Surface surface(TopoDS::Face(sub));
    const double v = (surface.FirstVParameter() + surface.LastVParameter()) / 2.;
    gp_Ax1 axis;
    double angle = 0.;
    if (kind == FC_OCCT_SURFACE_CYLINDER) {
      axis = surface.Cylinder().Axis();
    } else if (kind == FC_OCCT_SURFACE_CONE) {
      const auto cone = surface.Cone();
      axis = cone.Axis();
      angle = cone.SemiAngle();
      radius = cone.RefRadius() + v * std::sin(angle);
      if (radius < 0.) {
        radius = -radius;
        angle = -angle;
      }
    } else {
      write_error(error, "select a cylindrical or conical face for tangency");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto centre = axis.Location().Translated(gp_Vec(axis.Direction()) * (v * std::cos(angle)));
    centre.Coord(out[0], out[1], out[2]);
    axis.Direction().Coord(out[3], out[4], out[5]);
    out[6] = radius;
    out[7] = angle;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_outer_faces(FcOcctSession *session, uint64_t shape,
                                 const uint64_t *faces, size_t count,
                                 FcOcctCancelFn cancel, void *context,
                                 int32_t *out, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !faces || !count || !out) return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    const auto &record = found->second;
    TopTools_IndexedMapOfShape selected;
    for (size_t i = 0; i < count; ++i) {
      if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
      if (faces[i] >= record.sub_shapes.size() ||
          record.sub_shapes[faces[i]].ShapeType() != TopAbs_FACE) return FC_OCCT_INVALID_INPUT;
      selected.Add(record.sub_shapes[faces[i]]);
    }
    *out = 0;
    for (TopExp_Explorer it(record.shape, TopAbs_SOLID); it.More(); it.Next()) {
      if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
      const auto outer = BRepClass3d::OuterShell(TopoDS::Solid(it.Current()));
      if (outer.IsNull()) return FC_OCCT_KERNEL;
      for (TopExp_Explorer f(outer, TopAbs_FACE); f.More(); f.Next()) {
        if (cancelled(cancel, context)) return FC_OCCT_CANCELLED;
        if (selected.Contains(f.Current())) {
          *out = 1;
          return FC_OCCT_OK;
        }
      }
    }
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_surface_axis(FcOcctSession *session, uint64_t shape,
                                  uint64_t face, double *out_origin,
                                  double *out_direction,
                                  FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (out_origin == nullptr || out_direction == nullptr) {
      write_error(out_error, "surface axis needs two length-3 output arrays");
      return FC_OCCT_INVALID_INPUT;
    }
    int32_t kind = FC_OCCT_SURFACE_OTHER;
    double radius = 0.0;
    const auto status =
        fc_occt_face_surface(session, shape, face, &kind, &radius, out_error);
    if (status != FC_OCCT_OK) return status;
    const auto &sub = session->shapes.at(shape).sub_shapes[face];
    const BRepAdaptor_Surface adaptor(TopoDS::Face(sub));
    gp_Ax1 axis;
    if (kind == FC_OCCT_SURFACE_CYLINDER) {
      axis = adaptor.Cylinder().Axis();
    } else if (kind == FC_OCCT_SURFACE_CONE) {
      axis = adaptor.Cone().Axis();
    } else {
      write_error(out_error, "the named face is neither cylindrical nor conical");
      return FC_OCCT_INVALID_INPUT;
    }
    for (int i = 0; i < 3; ++i) {
      out_origin[i] = axis.Location().Coord(i + 1);
      out_direction[i] = axis.Direction().Coord(i + 1);
    }
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_encode_shape(FcOcctSession *session, uint64_t shape,
                                  FcOcctBytes **out_bytes,
                                  FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (out_bytes != nullptr) {
      *out_bytes = nullptr;
    }
    if (session == nullptr || out_bytes == nullptr) {
      write_error(out_error, "fc_occt_encode_shape was given a null argument");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) {
      write_error(out_error, "shape " + std::to_string(shape) +
                                 " was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }

    // No triangulation and no normals: a tessellation is cached separately,
    // under its own deflection, and bundling one here would tie two
    // independent results to a single key.
    std::ostringstream buffer(std::ios::out | std::ios::binary);
    ++session->pass_counts.bintools_writes;
    BinTools::Write(found->second.shape, buffer, false, false,
                    BinTools_FormatVersion_CURRENT);
    if (!buffer.good()) {
      write_error(out_error, "Open CASCADE failed to serialise the shape");
      return FC_OCCT_KERNEL;
    }
    const std::string encoded = buffer.str();
    auto result = std::make_unique<FcOcctBytes>();
    result->data.resize(encoded.size());
    if (!encoded.empty()) {
      std::memcpy(result->data.data(), encoded.data(), encoded.size());
    }
    *out_bytes = result.release();
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_decode_shape(FcOcctSession *session, const uint8_t *bytes,
                                  size_t length, uint64_t *out_shape,
                                  FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (session == nullptr || bytes == nullptr || out_shape == nullptr) {
      write_error(out_error, "fc_occt_decode_shape was given a null argument");
      return FC_OCCT_INVALID_INPUT;
    }
    if (length == 0) {
      write_error(out_error, "a cached shape cannot be empty");
      return FC_OCCT_INVALID_INPUT;
    }

    std::istringstream buffer(
        std::string(reinterpret_cast<const char *>(bytes), length),
        std::ios::in | std::ios::binary);

    TopoDS_Shape restored;
    BinTools::Read(restored, buffer);
    if (restored.IsNull()) {
      write_error(out_error, "the cached bytes did not describe a shape");
      return FC_OCCT_KERNEL;
    }
    if (buffer.peek() != std::char_traits<char>::eof()) {
      write_error(out_error,
                  "the cached shape has trailing bytes after its B-Rep");
      return FC_OCCT_INVALID_INPUT;
    }

    ShapeRecord record;
    record.replace_shape(restored);
    record.decoded = true;

    const uint64_t id = session->next_shape++;
    session->shapes.emplace(id, std::move(record));
    *out_shape = id;
    return FC_OCCT_OK;
  });
}

/// Refuses a result Open CASCADE built but cannot vouch for.
///
/// `IsDone()` is not enough on its own. A fillet just past its geometric limit
/// reports success and produces a shape that fails this check and encloses
/// more volume than it started with; see the note on fc_occt_fillet_all.
bool well_formed(const TopoDS_Shape &shape) {
  if (shape.IsNull()) {
    return false;
  }
  BRepCheck_Analyzer analyzer(shape);
  return analyzer.IsValid() == Standard_True;
}

static FcOcctStatus read_step_document(
    const Handle(TDocStd_Document)& doc, FcOcctSession *session, const uint8_t *bytes,
    size_t length, FcOcctBytes **out_buffer,
    FcOcctError *out_error, bool parts) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    ImportShapes imported_shapes(session);
    ++session->pass_counts.step_transfers;

    std::vector<uint8_t> encoded;
    encoded.reserve(4096);
    encoded.push_back('F');
    encoded.push_back('C');
    encoded.push_back('S');
    encoded.push_back('I');
    put<uint16_t>(encoded, 3);

    // The reader wants a stream, and this is where the caller's bytes become
    // one. Nothing here touches the filesystem.
    std::istringstream source(std::string(reinterpret_cast<const char *>(bytes), length),
                              std::ios::in | std::ios::binary);

    STEPCAFControl_Reader reader;
    // Materials are read from the file below, in their own units.
    reader.SetMatMode(false);
    reader.SetNameMode(Standard_True);
    reader.SetColorMode(Standard_True);

    const IFSelect_ReturnStatus status = reader.ReadStream("memory", source);

    std::vector<uint8_t> diagnostics;
    uint32_t diagnostic_count = 0;
    {
      std::ostringstream report;
      reader.Reader().PrintCheckLoad(report, Standard_False, IFSelect_CountByItem);
      collect_diagnostics(report.str(), 0, diagnostics, diagnostic_count);
    }

    // `keep` is false on a refusal raised after definitions were registered:
    // the buffer still has to reach the caller, and the shapes still have to
    // go. Leaving them to the guard's rollback is what makes that one word
    // rather than a second cleanup path.
    const auto finish = [&](bool keep) -> FcOcctStatus {
      // Everything else is already in `encoded`; the diagnostics go last so a
      // rejected import still carries what was noticed before it stopped.
      put<uint32_t>(encoded, diagnostic_count);
      encoded.insert(encoded.end(), diagnostics.begin(), diagnostics.end());
      auto result = std::make_unique<FcOcctBytes>();
      result->data = std::move(encoded);
      *out_buffer = result.release();
      if (keep) {
        imported_shapes.commit();
      }
      return FC_OCCT_OK;
    };

    if (status != IFSelect_RetDone) {
      encoded.push_back(1);  // rejected
      put_text(encoded, std::string());
      put_text(encoded, std::string());
      put<uint32_t>(encoded, 0);
      put<uint32_t>(encoded, 0);
      return finish(true);
    }

    const bool transferred = reader.Transfer(doc) == Standard_True;
    {
      std::ostringstream report;
      reader.Reader().PrintCheckTransfer(report, Standard_False, IFSelect_CountByItem);
      collect_diagnostics(report.str(), 1, diagnostics, diagnostic_count);
    }
    if (!transferred) {
      encoded.push_back(1);
      put_text(encoded, std::string());
      put_text(encoded, std::string());
      put<uint32_t>(encoded, 0);
      put<uint32_t>(encoded, 0);
      return finish(true);
    }

    encoded.push_back(0);  // imported

    TColStd_SequenceOfAsciiString lengths;
    TColStd_SequenceOfAsciiString angles;
    TColStd_SequenceOfAsciiString solid_angles;
    reader.ChangeReader().FileUnits(lengths, angles, solid_angles);
    put_text(encoded, lengths.IsEmpty() ? std::string()
                                        : std::string(lengths.First().ToCString()));

    std::string schema;
    Handle(StepData_StepModel) model =
        Handle(StepData_StepModel)::DownCast(reader.Reader().Model());
    if (!model.IsNull()) {
      Interface_EntityIterator header = model->Header();
      for (header.Start(); header.More(); header.Next()) {
        Handle(HeaderSection_FileSchema) entity =
            Handle(HeaderSection_FileSchema)::DownCast(header.Value());
        if (entity.IsNull() || entity->SchemaIdentifiers().IsNull()) {
          continue;
        }
        Handle(Interface_HArray1OfHAsciiString) names = entity->SchemaIdentifiers();
        for (int i = names->Lower(); i <= names->Upper(); ++i) {
          if (names->Value(i).IsNull()) {
            continue;
          }
          if (!schema.empty()) {
            schema += " + ";
          }
          schema += names->Value(i)->ToCString();
        }
      }
    }
    put_text(encoded, schema);

    Handle(XCAFDoc_ShapeTool) shapes = XCAFDoc_DocumentTool::ShapeTool(doc->Main());
    Handle(XCAFDoc_ColorTool) colours = XCAFDoc_DocumentTool::ColorTool(doc->Main());

    // Definitions are collected first and instanced afterwards, so a part
    // used four times is one definition and four placements rather than four
    // copies of the same solid.
    //
    // Their bytes are written after the walk rather than during it because the
    // document-wide STEP/XDE association is built once all definition labels
    // have been collected.
    struct DefinitionRecord {
      TDF_Label label;
      ShapeRecord record;
      uint64_t id = 0;
      uint32_t solids = 0;
      uint32_t invalid_solids = 0;
      bool assembly = false;
    };
    std::vector<DefinitionRecord> definitions;

    const auto definition_index = [&](const TDF_Label &label) -> uint32_t {
      for (std::size_t i = 0; i < definitions.size(); ++i) {
        if (definitions[i].label.IsEqual(label)) {
          return static_cast<uint32_t>(i);
        }
      }

      DefinitionRecord entry;
      entry.label = label;
      entry.record.replace_shape(shapes->GetShape(label));
      // Imported geometry has no feature history.
      entry.record.decoded = true;
      entry.assembly = shapes->IsAssembly(label) == Standard_True;
      if (!entry.record.shape.IsNull()) {
        for (TopExp_Explorer it(entry.record.shape, TopAbs_SOLID); it.More(); it.Next()) {
          ++entry.solids;
          // Assembly compounds recursively contain their children's solids;
          // checking them here would duplicate each part finding at every
          // assembly level. A simple definition owns the solid and therefore
          // owns its validation diagnostic.
          if (!entry.assembly &&
              BRepCheck_Analyzer(it.Current()).IsValid() != Standard_True) {
            ++entry.invalid_solids;
          }
        }
      }

      entry.id = session->next_shape++;

      definitions.push_back(std::move(entry));
      return static_cast<uint32_t>(definitions.size() - 1);
    };

    std::vector<uint8_t> instance_bytes;
    uint32_t instance_count = 0;

    std::function<uint32_t(const TDF_Label &, uint32_t, const TopLoc_Location &)> walk =
        [&](const TDF_Label &label, uint32_t parent,
            const TopLoc_Location &placement) -> uint32_t {
          TDF_Label definition = label;
          if (shapes->IsReference(label)) {
            shapes->GetReferredShape(label, definition);
          }

          const uint32_t index = definition_index(definition);
          const uint32_t self = instance_count++;

          put<uint32_t>(instance_bytes, index);
          put<uint32_t>(instance_bytes, parent);
          // The instance's own name when it has one, otherwise the
          // definition's: a component may be named where its definition is
          // not, and losing that would lose the assembly's own vocabulary.
          std::string name = label_name(label);
          if (name.empty()) {
            name = label_name(definition);
          }
          put_text(instance_bytes, name);

          const gp_Trsf transform = placement.Transformation();
          for (int row = 1; row <= 3; ++row) {
            for (int column = 1; column <= 4; ++column) {
              put<double>(instance_bytes, transform.Value(row, column));
            }
          }

          Quantity_Color colour;
          uint8_t source = 0;
          if (colours->GetColor(label, XCAFDoc_ColorSurf, colour)) {
            source = 1;
          } else if (colours->GetColor(definition, XCAFDoc_ColorSurf, colour)) {
            source = 2;
          }
          put<uint8_t>(instance_bytes, source);
          put<double>(instance_bytes, source == 0 ? 0.0 : colour.Red());
          put<double>(instance_bytes, source == 0 ? 0.0 : colour.Green());
          put<double>(instance_bytes, source == 0 ? 0.0 : colour.Blue());

          TDF_LabelSequence children;
          shapes->GetComponents(definition, children);
          for (int i = 1; i <= children.Length(); ++i) {
            walk(children.Value(i), self,
                 shapes->GetShape(children.Value(i)).Location());
          }
          return index;
        };

    TDF_LabelSequence roots;
    shapes->GetFreeShapes(roots);
    for (int i = 1; i <= roots.Length(); ++i) {
      walk(roots.Value(i), 0xFFFFFFFFu, TopLoc_Location());
    }

    // XDE definitions and their placed instances share topology inside this
    // freshly transferred document. Finish all of them before registering any,
    // so a later definition never modifies a published edge. Preparing parts
    // first also preserves the stored representation at their local location.
    for (auto it = definitions.rbegin(); it != definitions.rend(); ++it) {
      if (!it->record.shape.IsNull()) prepare_result(it->record, {}, [] {});
    }

    // What identifies each definition in the file, as opposed to in this
    // reading of it. The temporary labels and shapes query one typed index;
    // only source PRODUCT_DEFINITION identifiers leave this block.
    std::vector<TopoDS_Shape> definition_shapes;
    std::vector<TDF_Label> definition_labels;
    std::vector<bool> definition_assemblies;
    definition_shapes.reserve(definitions.size());
    definition_labels.reserve(definitions.size());
    definition_assemblies.reserve(definitions.size());
    for (const DefinitionRecord &definition : definitions) {
      definition_shapes.push_back(definition.record.shape);
      definition_labels.push_back(definition.label);
      definition_assemblies.push_back(definition.assembly);
    }

    Handle(XSControl_WorkSession) work = reader.Reader().WS();
    Handle(XSControl_TransferReader) transfer =
        work.IsNull() ? Handle(XSControl_TransferReader)() : work->TransferReader();
    std::vector<std::string> keys(definitions.size());
    if (!work.IsNull() && !model.IsNull()) {
      const ferritecad::StepIdentityIndex identity_index(
          model, transfer, reader.GetShapeLabelMap());
      keys = ferritecad::definition_keys(identity_index, definition_shapes,
                                         definition_labels,
                                         definition_assemblies);
    }

    // The scene is not handed over until every definition can be told apart
    // from every other. A caller that stored a scene now and discovered later
    // that two of its parts share a name would have no way back: the handles
    // are gone with the session, and the only thing left to re-attach them by
    // is what was written down here.
    //
    // Both failures are refusals rather than warnings, and both release every
    // shape this import built. A scene with an unidentifiable definition is
    // not a lesser scene; it is one that cannot be reopened.
    const auto refuse = [&](const std::string &entity,
                            const std::string &message) -> FcOcctStatus {
      encoded.resize(7);  // magic, version, and the status byte to overwrite
      encoded[6] = 1;     // rejected
      put_text(encoded, std::string());
      put_text(encoded, std::string());
      put<uint32_t>(encoded, 0);
      put<uint32_t>(encoded, 0);
      put_identity_diagnostic(diagnostics, diagnostic_count, entity, message);
      return finish(false);
    };

    const std::size_t nameless = ferritecad::first_without_key(keys);
    if (nameless < keys.size()) {
      return refuse(label_name(definitions[nameless].label),
                    "this file does not say which product definition this "
                    "shape is, so nothing could name it again after the "
                    "session that read it has gone");
    }
    const std::size_t repeated = ferritecad::first_repeated_key(keys);
    if (repeated < keys.size()) {
      return refuse(keys[repeated],
                    "two definitions in this file carry the same identity, so "
                    "a reference to either would resolve to whichever was "
                    "looked up first");
    }

    for (std::size_t i = 0; i < definitions.size(); ++i) {
      const uint32_t invalid = definitions[i].invalid_solids;
      if (invalid == 0) {
        continue;
      }
      put_validation_diagnostic(
          diagnostics, diagnostic_count, keys[i],
          "Open CASCADE reports " + std::to_string(invalid) + " of " +
              std::to_string(definitions[i].solids) +
              " solid(s) invalid; the definition was retained in the "
              "partial import");
    }

    if (parts && !transfer.IsNull() && !model.IsNull()) {
      // The transfer owns the only exact link to file entities. Model rank,
      // XCAF label and face inventory order are all local to this reading.
      TopTools_IndexedMapOfShape faces;
      std::map<int, std::set<int>> labels;
      const auto process = transfer->TransientProcess();
      for (int i = 1; i <= model->NbEntities(); ++i) {
        const auto entity = model->Value(i);
        if (!entity->IsKind(STANDARD_TYPE(StepShape_AdvancedFace))) continue;
        const auto face = TransferBRep::ShapeResult(process, entity);
        if (!face.IsNull()) labels[faces.Add(face)].insert(model->IdentLabel(entity));
      }
      for (auto &definition : definitions) {
        if (definition.assembly) continue;
        auto &record = definition.record;
        naming_inventory(record);
        for (const auto &face : record.sub_shapes) {
          if (face.ShapeType() != TopAbs_FACE) break;
          auto key = faces.FindIndex(face);
          if (!key) key = faces.FindIndex(face.Located(TopLoc_Location()));
          const auto &ids = labels[key];
          record.step_faces.push_back(ids.size() == 1 ? *ids.begin() : 0);
        }
      }
    }

    const auto materials = ferritecad::step_materials(model);
    put<uint32_t>(encoded, static_cast<uint32_t>(definitions.size()));
    for (std::size_t i = 0; i < definitions.size(); ++i) {
      imported_shapes.remember(definitions[i].id);
      session->shapes.emplace(definitions[i].id, std::move(definitions[i].record));
      put<uint64_t>(encoded, definitions[i].id);
      put_text(encoded, label_name(definitions[i].label));
      put<uint32_t>(encoded, definitions[i].solids);
      put_text(encoded, keys[i]);
      const auto material = materials.find(keys[i]);
      if (material != materials.end() && !material->second.name.empty() &&
          material->second.density_kg_m3 > 0. &&
          std::isfinite(material->second.density_kg_m3)) {
        encoded.push_back(1);
        put_text(encoded, material->second.name);
        put<double>(encoded, material->second.density_kg_m3);
      } else {
        encoded.push_back(0);
      }
    }
    put<uint32_t>(encoded, instance_count);
    encoded.insert(encoded.end(), instance_bytes.begin(), instance_bytes.end());
    return finish(true);
  });
}

} // extern "C"

FcOcctStatus ferritecad::import_step(
    Handle(TDocStd_Application) *observed, FcOcctSession *session, const uint8_t *bytes,
    size_t length, FcOcctBytes **out_buffer,
    FcOcctError *out_error, bool parts) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (out_buffer != nullptr) {
      *out_buffer = nullptr;
    }
    if (session == nullptr || bytes == nullptr || out_buffer == nullptr) {
      write_error(out_error, "fc_occt_import_step was given a null argument");
      return FC_OCCT_INVALID_INPUT;
    }
    if (length == 0) {
      write_error(out_error, "an empty buffer is not a STEP file");
      return FC_OCCT_INVALID_INPUT;
    }

    // The parallel import suite aborted the process on macOS in the pin run,
    // while Linux and Windows completed. Each import touched both the XDE
    // application/document layer and the global messenger, so the observation
    // does not isolate which global caused the abort. Serialise the whole
    // operation at the narrowest common boundary: callers get a safe contract
    // without this comment pretending the evidence distinguishes the cause.
    const std::lock_guard<std::mutex> serialise(ferritecad::step_mutex());

    Handle(TDocStd_Application) app = new TDocStd_Application();
    Handle(TDocStd_Document) doc;
    app->NewDocument("BinXCAF", doc);
    // NewDocument registers the document and the document retains its application.
    // The reader converts every exception to a status before releasing that pair.
    const auto result = read_step_document(doc, session, bytes, length, out_buffer,
                                           out_error, parts);
    app->Close(doc);
    if (observed != nullptr) {
      *observed = app;
    }
    return result;
  });
}

namespace {
struct LinearFillet {
  int contour;
  double first, last, start, end;

  double radius(double t) const { return start + (end - start) * t; }

  bool matches(BRepFilletAPI_MakeFillet &builder, const TopoDS_Edge &edge,
               double tolerance) const {
    // OCCT exposes Radius instead of GetLaw for equal radii.
    const bool constant = builder.IsConstant(contour);
    Handle(Law_Function) law;
    if (!constant) {
      law = builder.GetLaw(contour, edge);
      if (law.IsNull()) return false;
    }
    for (int i = 0; i <= 32; ++i) {
      const double t = i / 32.0;
      const double actual = constant ? builder.Radius(contour)
                                     : law->Value(first + (last - first) * t);
      if (!std::isfinite(actual) || std::abs(actual - radius(t)) > tolerance) return false;
    }
    return true;
  }
};

FcOcctStatus set_linear_fillet(BRepFilletAPI_MakeFillet &builder, const ShapeRecord &source,
                              const std::vector<TopoDS_Edge> &edges, double radius,
                              const FcOcctVariableFillet &variable, LinearFillet &law,
                              FcOcctError *error) {
  const double tolerance = variable.linear_tolerance;
  if (edges.size() != 1 || variable.start >= source.sub_shapes.size() ||
      !std::isfinite(tolerance) || tolerance <= 0 ||
      !std::isfinite(variable.end_radius) || variable.end_radius <= 0) {
    write_error(error, "a variable fillet needs one edge, a start vertex and positive lengths");
    return FC_OCCT_INVALID_INPUT;
  }
  const auto &edge = edges.front();
  const auto &vertex = source.sub_shapes[variable.start];
  const auto first = TopExp::FirstVertex(edge);
  const auto last = TopExp::LastVertex(edge);
  if (!vertex.IsSame(first) && !vertex.IsSame(last)) {
    write_error(error, "the fillet start vertex is not an endpoint of the selected edge");
    return FC_OCCT_INVALID_INPUT;
  }
  if (first.IsSame(last)) {
    write_error(error, "a variable fillet needs an open edge");
    return FC_OCCT_INVALID_INPUT;
  }
  builder.Add(edge);
  const int ic = builder.Contour(edge);
  if (ic <= 0) {
    write_error(error, "Open CASCADE could not build the variable fillet contour");
    return FC_OCCT_KERNEL;
  }
  if (builder.NbEdges(ic) != 1) {
    write_error(error, "a variable fillet cannot follow a tangent chain");
    return FC_OCCT_INVALID_INPUT;
  }
  const auto origin = builder.FirstVertex(ic);
  law = {ic, builder.Abscissa(ic, origin), builder.Abscissa(ic, builder.LastVertex(ic)),
         radius, variable.end_radius};
  if (!vertex.IsSame(origin)) std::swap(law.start, law.end);

  // SetRadius with a function crashes in 8.0.2. Two samples produce a cubic.
  // Separate the extra knots from the endpoints in length units (ADR 0028).
  const double length = law.last - law.first;
  const double offset = 4 * tolerance;
  if (!std::isfinite(length) || length <= 2 * offset + tolerance) {
    write_error(error, "the fillet edge is too short to separate the radius samples");
    return FC_OCCT_KERNEL;
  }
  const double d = offset / length;
  NCollection_Array1<gp_Pnt2d> samples(1, 4);
  int i = 1;
  for (double t : {0.0, d, 1.0 - d, 1.0}) samples(i++) = gp_Pnt2d(t, law.radius(t));
  builder.SetRadius(samples, ic, 1);
  return FC_OCCT_OK;
}

// A valid solid can still have the round clipped by an unrelated wall.
bool fillet_neighbours(BRepFilletAPI_MakeFillet &builder, const TopoDS_Shape &source,
                       const TopoDS_Edge &edge) {
  TopTools_IndexedMapOfShape allowed, rounds;
  const auto first = TopExp::FirstVertex(edge);
  const auto last = TopExp::LastVertex(edge);
  for (TopExp_Explorer f(source, TopAbs_FACE); f.More(); f.Next()) {
    for (TopExp_Explorer v(f.Current(), TopAbs_VERTEX); v.More(); v.Next()) {
      if (!v.Current().IsSame(first) && !v.Current().IsSame(last)) continue;
      allowed.Add(f.Current());
      for (const auto &part : builder.Modified(f.Current())) allowed.Add(part);
      break;
    }
  }
  TopTools_IndexedDataMapOfShapeListOfShape faces;
  TopExp::MapShapesAndUniqueAncestors(builder.Shape(), TopAbs_EDGE, TopAbs_FACE, faces);
  for (const auto &part : builder.Generated(edge))
    if (part.ShapeType() == TopAbs_FACE) rounds.Add(part);
  for (int i = 1; i <= rounds.Extent(); ++i) {
    for (TopExp_Explorer e(rounds(i), TopAbs_EDGE); e.More(); e.Next()) {
      if (!faces.Contains(e.Current())) continue;
      for (const auto &face : faces.FindFromKey(e.Current()))
        if (!rounds.Contains(face) && !allowed.Contains(face)) return false;
    }
  }
  return true;
}
}  // namespace

extern "C" {
FcOcctStatus fc_occt_write_step(FcOcctSession *session,
                                const FcOcctStepProduct *products, size_t count,
                                const FcOcctStepSource *sources, size_t imports,
                                const char *unit, const char *timestamp, const char *system,
                                FcOcctBytes **out_buffer, FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (out_buffer) *out_buffer = nullptr;
    if (!session || !unit || !timestamp || !system || !out_buffer ||
        (count && !products) || (imports && !sources)) {
      write_error(out_error, "invalid STEP output arguments");
      return FC_OCCT_INVALID_INPUT;
    }
    const std::lock_guard<std::mutex> serialise(ferritecad::step_mutex());
    auto result = std::make_unique<FcOcctBytes>();
    result->data = ferritecad::write_step(*session, products, count, sources, imports,
                                           unit, timestamp, system);
    *out_buffer = result.release();
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_import_parts(FcOcctSession *session, const uint8_t *bytes,
                                 size_t length, FcOcctBytes **out_buffer,
                                 FcOcctError *out_error) noexcept {
  return ferritecad::import_step(nullptr, session, bytes, length, out_buffer,
                                 out_error, true);
}

FcOcctStatus fc_occt_part_faces(FcOcctSession *session, uint64_t shape,
                                uint32_t *out, size_t count, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !out || !count) return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end() || found->second.step_faces.size() != count) {
      write_error(error, "no STEP face correspondence for this definition");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto &record = found->second;
    for (size_t i = 0; i < count; ++i) {
      GProp_GProps area;
      BRepGProp::SurfaceProperties(record.sub_shapes[i], area);
      if (!(area.Mass() > 0.0)) {
        write_error(error, "a face has no positive area");
        return FC_OCCT_INVALID_INPUT;
      }
      out[i] = record.step_faces[i];
    }
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_import_step(FcOcctSession *session, const uint8_t *bytes,
                                 size_t length, FcOcctBytes **out_buffer,
                                 FcOcctError *out_error) noexcept {
  return ferritecad::import_step(nullptr, session, bytes, length, out_buffer,
                                 out_error);
}

// Collect history while the single builder for the complete edge set is alive.
static FcOcctStatus edge_operation(bool chamfer, FcOcctSession *session,
                                   uint64_t target, const uint64_t *edges,
                                   size_t edge_count,
                                   double amount, const FcOcctVariableFillet *variable,
                                   FcOcctCancelFn cancel,
                                   void *cancel_context, uint64_t *out_shape,
                                   double *out_removed_volume,
                                   FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    const std::string what = chamfer ? "chamfer" : "fillet";
    const std::string entry =
        chamfer ? "fc_occt_chamfer_edges" : "fc_occt_fillet_edges";
    if (session == nullptr || out_shape == nullptr ||
        out_removed_volume == nullptr || edges == nullptr || edge_count == 0) {
      write_error(out_error, entry + " was given a null argument");
      return FC_OCCT_INVALID_INPUT;
    }
    if (!std::isfinite(amount) || amount <= 0.0) {
      write_error(out_error, chamfer
                                 ? "a chamfer distance must be positive and finite"
                                 : "a fillet radius must be positive and finite");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto found = session->shapes.find(target);
    if (found == session->shapes.end()) {
      write_error(out_error, "shape " + std::to_string(target) +
                                 " was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }
    naming_inventory(found->second);
    ShapeRecord &source = found->second;
    TopTools_IndexedMapOfShape input_solids;
    TopExp::MapShapes(source.shape, TopAbs_SOLID, input_solids);
    TopTools_IndexedDataMapOfShapeListOfShape owners;
    if (input_solids.Extent() > 1)
      TopExp::MapShapesAndUniqueAncestors(source.shape, TopAbs_EDGE, TopAbs_SOLID, owners);
    std::vector<TopoDS_Edge> selected_edges;
    for (size_t i = 0; i < edge_count; ++i) {
      const uint64_t edge = edges[i];
      if (edge >= source.sub_shapes.size()) {
        write_error(out_error, "sub-shape " + std::to_string(edge) +
                                   " was never handed out for shape " +
                                   std::to_string(target));
        return FC_OCCT_INVALID_INPUT;
      }
      const TopoDS_Shape &selected = source.sub_shapes[edge];
      if (selected.IsNull() || selected.ShapeType() != TopAbs_EDGE) {
        write_error(out_error, "sub-shape " + std::to_string(edge) +
                                   " of shape " + std::to_string(target) +
                                   " is not an edge");
        return FC_OCCT_INVALID_INPUT;
      }
      if (owners.Contains(selected) && owners.FindFromKey(selected).Extent() > 1) {
        write_error(out_error, "a selected edge belongs to " +
            std::to_string(owners.FindFromKey(selected).Extent()) +
            " solids; edge operations require one owning solid per edge");
        return FC_OCCT_INVALID_INPUT;
      }
      selected_edges.push_back(TopoDS::Edge(selected));
    }
    if (cancelled(cancel, cancel_context)) {
      write_error(out_error, "the " + what + " was cancelled before it began");
      return FC_OCCT_CANCELLED;
    }

    const double before = input_volume(source, session->input_integral);

    // The chamfer is the symmetric form, which takes no reference face: the
    // two distances are equal by construction and cannot depend on which of
    // the edge's faces a walk meets first.
    LinearFillet law{};
    std::unique_ptr<BRepFilletAPI_LocalOperation> builder;
    if (chamfer) {
      auto made = std::make_unique<BRepFilletAPI_MakeChamfer>(source.shape);
      for (const auto &selected : selected_edges) made->Add(amount, selected);
      builder = std::move(made);
    } else {
      auto made = std::make_unique<BRepFilletAPI_MakeFillet>(source.shape);
      if (variable) {
        const auto status = set_linear_fillet(*made, source, selected_edges, amount,
                                              *variable, law, out_error);
        if (status != FC_OCCT_OK) return status;
      } else {
        for (const auto &selected : selected_edges) made->Add(amount, selected);
      }
      builder = std::move(made);
    }
    BRepFilletAPI_LocalOperation &fillet = *builder;
    Handle(CancelIndicator) indicator = new CancelIndicator(cancel, cancel_context);
    fillet.Build(indicator->Start());

    if (cancelled(cancel, cancel_context)) {
      write_error(out_error, "the " + what + " was cancelled");
      return FC_OCCT_CANCELLED;
    }
    if (!fillet.IsDone()) {
      write_error(out_error, chamfer
                                 ? "Open CASCADE could not chamfer the selected edges "
                                   "at distance " +
                                       std::to_string(amount)
                                 : "Open CASCADE could not round the selected edges at radius " +
                                       std::to_string(amount));
      return FC_OCCT_KERNEL;
    }
    if (variable) {
      auto &round = static_cast<BRepFilletAPI_MakeFillet &>(fillet);
      if (!law.matches(round, selected_edges.front(), variable->linear_tolerance)) {
        write_error(out_error, "the fillet builder did not follow the linear radius law");
        return FC_OCCT_KERNEL;
      }
      if (!fillet_neighbours(round, source.shape, selected_edges.front())) {
        write_error(out_error, "the variable fillet reached a face outside the selected edge's "
                               "endpoint faces");
        return FC_OCCT_KERNEL;
      }
    }
    const TopoDS_Shape produced = fillet.Shape();
    auto facts = result_properties(produced, true, true);
    const auto status = check_result(facts, what, out_error,
        std::string(chamfer ? "chamfering the selected edges at distance "
                            : "rounding the selected edges at radius ") +
            std::to_string(amount) +
            " produced a shape Open CASCADE reports as invalid; it "
            "is refused rather than returned");
    if (status != FC_OCCT_OK) return status;
    const double removed = before - facts.volume;
    if (!std::isfinite(removed)) {
      write_error(out_error, "the " + what + " produced a non-finite volume change");
      return FC_OCCT_KERNEL;
    }
    // IsDone() alone is not trusted: every selected edge must have generated
    // at least one face that lies in the result.
    TopTools_IndexedMapOfShape result_faces;
    TopExp::MapShapes(produced, TopAbs_FACE, result_faces);
    for (const auto &selected : selected_edges) {
      bool generated_face = false;
      const TopTools_ListOfShape &generated = fillet.Generated(selected);
      for (TopTools_ListOfShape::Iterator it(generated); it.More(); it.Next()) {
        generated_face = generated_face ||
                         (it.Value().ShapeType() == TopAbs_FACE &&
                          result_faces.FindIndex(it.Value()) != 0);
      }
      if (!generated_face) {
        write_error(out_error, "the " + what +
                                   " generated no face from a selected edge");
        return FC_OCCT_KERNEL;
      }
    }

    ShapeRecord record;
    record.replace_shape(produced);
    record.properties = std::move(facts);
    record.decoded = true;

    prepare_result(record, {source.shape}, [&] {
      naming_inventory(record);
      naming_operation(record, fillet, target, source);
    });
    const uint64_t id = session->next_shape++;
    session->shapes.emplace(id, std::move(record));
    *out_shape = id;
    *out_removed_volume = removed;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_fillet_edges(FcOcctSession *session, uint64_t target,
                                 const uint64_t *edges, size_t edge_count, double radius,
                                 const FcOcctVariableFillet *variable,
                                 FcOcctCancelFn cancel, void *cancel_context,
                                 uint64_t *out_shape, double *out_removed_volume,
                                 FcOcctError *out_error) noexcept {
  return edge_operation(false, session, target, edges, edge_count, radius, variable, cancel,
                        cancel_context, out_shape, out_removed_volume,
                        out_error);
}

FcOcctStatus fc_occt_chamfer_edges(FcOcctSession *session, uint64_t target,
                                  const uint64_t *edges, size_t edge_count, double distance,
                                  FcOcctCancelFn cancel, void *cancel_context,
                                  uint64_t *out_shape,
                                  double *out_removed_volume,
                                  FcOcctError *out_error) noexcept {
  return edge_operation(true, session, target, edges, edge_count, distance, nullptr, cancel,
                        cancel_context, out_shape, out_removed_volume,
                        out_error);
}

FcOcctStatus fc_occt_fillet_all(FcOcctSession *session, uint64_t shape,
                                double radius, FcOcctCancelFn cancel,
                                void *cancel_context, uint64_t *out_shape,
                                FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (session == nullptr || out_shape == nullptr) {
      write_error(out_error, "fc_occt_fillet_all was given a null argument");
      return FC_OCCT_INVALID_INPUT;
    }
    if (!std::isfinite(radius) || radius <= 0.0) {
      write_error(out_error, "a fillet radius must be positive and finite");
      return FC_OCCT_INVALID_INPUT;
    }

    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) {
      write_error(out_error, "shape " + std::to_string(shape) +
                                 " was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }
    if (cancelled(cancel, cancel_context)) {
      return FC_OCCT_CANCELLED;
    }

    BRepFilletAPI_MakeFillet fillet(found->second.shape);
    size_t edges = 0;
    for (TopExp_Explorer it(found->second.shape, TopAbs_EDGE); it.More();
         it.Next()) {
      fillet.Add(radius, TopoDS::Edge(it.Current()));
      ++edges;
    }
    if (edges == 0) {
      write_error(out_error, "this shape has no edges to round");
      return FC_OCCT_INVALID_INPUT;
    }

    Handle(CancelIndicator) indicator =
        new CancelIndicator(cancel, cancel_context);
    fillet.Build(indicator->Start());

    if (cancelled(cancel, cancel_context)) {
      return FC_OCCT_CANCELLED;
    }
    if (!fillet.IsDone()) {
      write_error(out_error, "Open CASCADE could not round every edge of this "
                             "shape at radius " +
                                 std::to_string(radius));
      return FC_OCCT_KERNEL;
    }

    const TopoDS_Shape result = fillet.Shape();
    if (!well_formed(result)) {
      write_error(out_error,
                  "rounding every edge at radius " + std::to_string(radius) +
                      " produced a shape Open CASCADE reports as invalid; it "
                      "is refused rather than returned");
      return FC_OCCT_KERNEL;
    }

    ShapeRecord record;
    record.replace_shape(result);
    prepare_result(record, {found->second.shape}, [] {});
    // A rounded shape is not the shape it came from: its faces are new and
    // nothing that named the original names this.
    record.decoded = true;
    const uint64_t id = session->next_shape++;
    session->shapes.emplace(id, std::move(record));
    *out_shape = id;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_check_shell_member(size_t solid_count, int32_t opening_kept,
    int32_t require_loss, double volume_before, double removed_volume,
    FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (solid_count != 1) {
      write_error(error, "hollowing a solid must produce exactly one solid");
      return FC_OCCT_KERNEL;
    }
    if (opening_kept) {
      write_error(error, "an opening face remains in the hollowed solid");
      return FC_OCCT_KERNEL;
    }
    // Open CASCADE can return the input unchanged for a wall that is already
    // hollow. The sign of the difference is then arbitrary.
    if (require_loss && !(removed_volume > 1.e-7 * volume_before)) {
      write_error(error, "hollowing did not reduce the volume of the selected solid");
      return FC_OCCT_KERNEL;
    }
    return FC_OCCT_OK;
  });
}

// A trimmed neighbour may extend, but the support must stay put. Most
// extensions share the original surface, including its location.
static bool stationary_face(const TopoDS_Face &from, const TopoDS_Face &to) {
  TopLoc_Location a, b;
  if (BRep_Tool::Surface(from, a) == BRep_Tool::Surface(to, b) && a.IsEqual(b)) return true;
  const BRepAdaptor_Surface first(from), second(to);
  if (first.GetType() != second.GetType()) return false;
  if (first.GetType() == GeomAbs_Plane) {
    const auto p = first.Plane(), q = second.Plane();
    return p.Axis().IsParallel(q.Axis(), 1.e-12) && p.Distance(q.Location()) <= 1.e-7;
  }
  if (first.GetType() == GeomAbs_Cylinder) {
    const auto p = first.Cylinder(), q = second.Cylinder();
    return p.Axis().IsParallel(q.Axis(), 1.e-12) &&
           gp_Lin(p.Axis()).Distance(q.Location()) + std::abs(p.Radius() - q.Radius()) <= 1.e-7;
  }
  return false;
}

// Does any part of the result cross another one? BRepAlgoAPI_Check also looks
// for a surface that crosses itself. A direct edit keeps the surfaces of the
// input or offsets a plane or a cylinder, so there is none, and OCCT spends
// minutes on a single spline face without a way to cancel.
class CrossingWalls final : public BOPAlgo_CheckerSI {
public:
  void Perform(const Message_ProgressRange &range) override {
    try {
      Message_ProgressScope scope(range, "Checking the walls", 5);
      BOPAlgo_PaveFiller::Perform(scope.Next());
      if (UserBreak(scope) || HasErrors()) return;
      // The filler leaves every pair it looked at. PostTreat adds the crossings.
      const_cast<NCollection_Map<BOPDS_Pair> &>(myDS->Interferences()).Clear();
      PerformVZ(scope.Next());
      if (!HasErrors()) PerformEZ(scope.Next());
      if (!HasErrors()) PerformFZ(scope.Next());
      if (!HasErrors()) PerformZZ(scope.Next());
      if (!HasErrors()) PostTreat();
    } catch (const Standard_Failure &) {
      AddError(new BOPAlgo_AlertIntersectionFailed);
    }
  }

  bool found() const {
    if (HasErrors()) return true;
    for (const auto &pair : myDS->Interferences()) {
      int first, second;
      pair.Indices(first, second);
      if (!myDS->IsNewShape(first) && !myDS->IsNewShape(second)) return true;
    }
    return false;
  }
};

static bool direct_body(const TopoDS_Shape &input, const TopoDS_Shape &output,
                        const Handle(CancelIndicator) &indicator) {
  for (const auto kind : {TopAbs_SOLID, TopAbs_SHELL}) {
    TopTools_IndexedMapOfShape before, after;
    TopExp::MapShapes(input, kind, before);
    TopExp::MapShapes(output, kind, after);
    if (before.Extent() != after.Extent()) return false;
  }
  // Opposite walls can intersect even when each face and wire checks out.
  TopTools_ListOfShape arguments;
  arguments.Append(output);
  CrossingWalls walls;
  walls.SetArguments(arguments);
  walls.SetNonDestructive(true);
  walls.Perform(indicator->Start());
  return !walls.found();
}

// Some STEP imports have no continuity flags. Test the two surface
// normals along the shared trim instead of relying on those flags.
static gp_Vec face_normal_at(const TopoDS_Face &face, const TopoDS_Edge &edge, double fraction) {
  double first, last;
  const auto curve = BRep_Tool::CurveOnSurface(edge, face, first, last);
  if (curve.IsNull()) return {};
  const auto uv = curve->Value(first + (last - first) * fraction);
  gp_Pnt point;
  gp_Vec u, v;
  BRepAdaptor_Surface(face).D1(uv.X(), uv.Y(), point, u, v);
  return u.Crossed(v);
}

static bool tangent_edge(const TopoDS_Face &left, const TopoDS_Face &right,
                         const TopoDS_Edge &edge) {
  if (BRep_Tool::Degenerated(edge)) return false;
  for (double t : {0.25, 0.5, 0.75}) {
    const auto a = face_normal_at(left, edge, t);
    const auto b = face_normal_at(right, edge, t);
    if (a.SquareMagnitude() == 0. || b.SquareMagnitude() == 0. || !a.IsParallel(b, 1.e-7))
      return false;
  }
  return true;
}

using FaceNeighbours = TopTools_IndexedDataMapOfShapeListOfShape;

static TopTools_IndexedMapOfShape tangent_neighbours(const FaceNeighbours &adjacent,
                                                     const TopTools_IndexedMapOfShape &faces) {
  TopTools_IndexedMapOfShape neighbours;
  for (int i = 1; i <= faces.Extent(); ++i) {
    const auto &face = TopoDS::Face(faces(i));
    for (TopExp_Explorer it(face, TopAbs_EDGE); it.More(); it.Next()) {
      const auto &edge = TopoDS::Edge(it.Current());
      for (const auto &other : adjacent.FindFromKey(edge)) {
        if (!faces.Contains(other) && tangent_edge(face, TopoDS::Face(other), edge))
          neighbours.Add(other);
      }
    }
  }
  return neighbours;
}

// Extending a closed band of mutually tangent spline patches across
// its end cap can strand FillGap in an edge/surface intersection. The
// band has no sharp continuation to witness a repair. Keep the cap.
static bool spline_band_end(const TopoDS_Face &face, const FaceNeighbours &adjacent,
                            const TopTools_IndexedMapOfShape &selected) {
  if (BRepAdaptor_Surface(face).GetType() != GeomAbs_Plane) return false;
  TopTools_IndexedMapOfShape band;
  for (TopExp_Explorer it(face, TopAbs_EDGE); it.More(); it.Next()) {
    for (const auto &other : adjacent.FindFromKey(it.Current())) {
      if (other.IsSame(face)) continue;
      if (selected.Contains(other) ||
          BRepAdaptor_Surface(TopoDS::Face(other)).GetType() != GeomAbs_BSplineSurface)
        return false;
      band.Add(other);
    }
  }
  if (band.IsEmpty()) return false;
  for (const auto &patch : band) {
    TopTools_IndexedMapOfShape one;
    one.Add(patch);
    int joined = 0;
    for (const auto &other : tangent_neighbours(adjacent, one))
      if (band.Contains(other)) ++joined;
    if (joined < 2) return false;
  }
  return true;
}

FcOcctStatus fc_occt_delete_faces(FcOcctSession *session, uint64_t shape,
                                  const uint64_t *faces, size_t count, FcOcctCancelFn cancel,
                                  void *cancel_context, uint64_t *out_shape,
                                  double *out_removed_volume, FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (!session || !faces || !count || !out_shape || !out_removed_volume) {
      write_error(out_error, "invalid face removal input");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) {
      write_error(out_error, "the input shape was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }
    ShapeRecord &source = found->second;
    naming_inventory(source);
    BRepAlgoAPI_Defeaturing maker;
    maker.SetShape(source.shape);
    TopTools_IndexedMapOfShape selected;
    for (size_t i = 0; i < count; ++i) {
      const auto index = faces[i];
      if (index >= source.sub_shapes.size() || source.sub_shapes[index].ShapeType() != TopAbs_FACE) {
        write_error(out_error, "select faces of the input shape");
        return FC_OCCT_INVALID_INPUT;
      }
      const auto &face = source.sub_shapes[index];
      selected.Add(face);
      maker.AddFaceToRemove(face);
    }
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    FaceNeighbours adjacent;
    TopExp::MapShapesAndUniqueAncestors(source.shape, TopAbs_EDGE, TopAbs_FACE, adjacent);
    for (const auto &face : selected) {
      if (spline_band_end(TopoDS::Face(face), adjacent, selected)) {
        write_error(out_error, "cannot close a smooth band of spline surfaces");
        return FC_OCCT_KERNEL;
      }
    }
    // OCCT extends a spline over a smooth joint onto another surface, so the
    // result is refused below in any case. On a supplier part it never came
    // back from the intersection and could not be cancelled.
    for (const auto &face : tangent_neighbours(adjacent, selected)) {
      if (BRepAdaptor_Surface(TopoDS::Face(face)).GetType() != GeomAbs_BSplineSurface) continue;
      write_error(out_error, "cannot extend a spline surface over a smooth joint");
      return FC_OCCT_KERNEL;
    }
    Handle(CancelIndicator) indicator = new CancelIndicator(cancel, cancel_context);
    maker.Build(indicator->Start());
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    if (!maker.IsDone() || maker.HasErrors() || maker.Shape().IsNull()) {
      write_error(out_error, "the neighbouring faces could not meet");
      return FC_OCCT_KERNEL;
    }
    ShapeRecord result;
    result.replace_shape(maker.Shape());
    naming_inventory(result);
    TopTools_IndexedMapOfShape accounted;
    for (const auto &sub : source.sub_shapes) {
      if (sub.ShapeType() != TopAbs_FACE) continue;
      const auto &face = TopoDS::Face(sub);
      const bool kept = naming_contains(result, face);
      if (selected.Contains(face)) {
        // Defeaturing can succeed on just a subset of the request.
        if (kept || !maker.IsDeleted(face) || !maker.Modified(face).IsEmpty()) {
          write_error(out_error, "a selected face remains");
          return FC_OCCT_KERNEL;
        }
        continue;
      }
      if (kept) accounted.Add(face);
      bool found_face = kept;
      for (TopTools_ListOfShape::Iterator it(maker.Modified(face)); it.More(); it.Next()) {
        const auto &next = it.Value();
        if (next.ShapeType() != TopAbs_FACE || !naming_contains(result, next)) continue;
        if (!stationary_face(face, TopoDS::Face(next))) {
          write_error(out_error, "a neighbouring surface moved");
          return FC_OCCT_KERNEL;
        }
        accounted.Add(next);
        found_face = true;
      }
      if (!found_face) {
        write_error(out_error, "an unselected face disappeared");
        return FC_OCCT_KERNEL;
      }
    }
    TopTools_IndexedMapOfShape output;
    TopExp::MapShapes(result.shape, TopAbs_FACE, output);
    const bool sound = accounted.Extent() == output.Extent() &&
                       direct_body(source.shape, result.shape, indicator);
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    if (!sound) {
      write_error(out_error, "closing the gap would change the solid structure");
      return FC_OCCT_KERNEL;
    }
    if (checked_result(result, "face removal", true, out_error) != FC_OCCT_OK) return FC_OCCT_KERNEL;
    const double removed = input_volume(source, session->input_integral) - result.properties->volume;
    prepare_result(result, {source.shape}, [&] {
      naming_operation(result, maker, shape, source);
    });
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    const auto id = session->next_shape++;
    session->shapes.emplace(id, std::move(result));
    *out_shape = id;
    *out_removed_volume = removed;
    return FC_OCCT_OK;
  });
}

// Draft and face offsets need elementary supports. Their neighbouring faces
// also take part in recomputing the intersections. Work on a topology copy
// and keep the source indices for history, even on an unchanged edge.
static const ShapeRecord &elementary_input(const ShapeRecord &source, ShapeRecord &copy) {
  std::vector<std::pair<TopoDS_Face, gp_Pln>> planes;
  for (TopExp_Explorer it(source.shape, TopAbs_FACE); it.More(); it.Next()) {
    const auto face = TopoDS::Face(it.Current());
    const BRepAdaptor_Surface surface(face);
    if (surface.GetType() == GeomAbs_Plane) continue;
    if (const auto plane = ferritecad::face_plane(surface)) planes.emplace_back(face, *plane);
  }
  if (planes.empty()) return source;
  BRepBuilderAPI_Copy duplicate(source.shape, false);
  copy.replace_shape(duplicate.Shape());
  for (const auto &sub : source.sub_shapes) copy.remember(duplicate.ModifiedShape(sub));
  BRep_Builder builder;
  for (const auto &[original, plane] : planes) {
    const auto face = TopoDS::Face(duplicate.ModifiedShape(original));
    builder.UpdateFace(face, new Geom_Plane(plane), TopLoc_Location(), BRep_Tool::Tolerance(face));
    for (TopExp_Explorer e(face, TopAbs_EDGE); e.More(); e.Next())
      BRepLib::BuildPCurveForEdgeOnPlane(TopoDS::Edge(e.Current()), face);
  }
  return copy;
}

// OCCT reports an offset face as Generated. It is still the same support
// in the history of the part. Keep the one-to-one link for each such face.
using MovedFaces = std::vector<std::pair<size_t, TopoDS_Face>>;

static bool offset_matches(const TopoDS_Face &face, const TopoDS_Face &next, double distance) {
  if (distance == 0.) return stationary_face(face, next);
  const BRepAdaptor_Surface a(face), b(next);
  if (a.GetType() != b.GetType()) return false;
  const bool reversed = face.Orientation() == TopAbs_REVERSED;
  if (a.GetType() == GeomAbs_Plane) {
    auto plane = a.Plane();
    const auto normal = plane.Axis().Direction();
    if (reversed == plane.Direct()) distance = -distance;
    plane.Translate(gp_Vec(normal) * distance);
    return plane.Axis().IsParallel(b.Plane().Axis(), 1.e-12) &&
           plane.Distance(b.Plane().Location()) <= 1.e-7;
  }
  if (a.GetType() == GeomAbs_Cylinder) {
    const auto p = a.Cylinder(), q = b.Cylinder();
    if (reversed == p.Direct()) distance = -distance;
    return p.Axis().IsParallel(q.Axis(), 1.e-12) &&
           gp_Lin(p.Axis()).Distance(q.Location()) +
               std::abs(p.Radius() + distance - q.Radius()) <= 1.e-7;
  }
  return false;
}

static bool move_supports(const ShapeRecord &input, const TopTools_IndexedMapOfShape &selected,
                          double distance, ShapeRecord &result, MovedFaces &links,
                          uint64_t &problem, const Handle(CancelIndicator) &indicator) {
  // Passing a compound from a cut directly to MakeOffset can produce
  // a shell even for one solid. Offset each member as a solid instead.
  TopTools_IndexedMapOfShape solids;
  TopExp::MapShapes(input.shape, TopAbs_SOLID, solids);
  if (solids.IsEmpty()) return false;
  BRep_Builder assemble;
  TopoDS_Compound members;
  assemble.MakeCompound(members);
  std::vector<TopoDS_Shape> images = input.sub_shapes;
  for (const auto &solid : solids) {
    TopTools_IndexedMapOfShape faces;
    TopExp::MapShapes(solid, TopAbs_FACE, faces);
    TopoDS_Shape member = solid;
    if (std::any_of(faces.begin(), faces.end(),
                    [&](const auto &face) { return selected.Contains(face); })) {
      BRepOffset_MakeOffset offset;
      offset.Initialize(solid, 0., 1.e-7, BRepOffset_Skin, false, false, GeomAbs_Intersection);
      for (const auto &face : faces)
        if (selected.Contains(face)) offset.SetOffsetOnFace(TopoDS::Face(face), distance);
      offset.MakeOffsetShape(indicator->Start());
      if (!offset.IsDone() || offset.Shape().IsNull()) return false;
      member = offset.Shape();
      for (const auto &face : faces) {
        const int index = input.sub_shape_ids.FindIndex(face);
        if (!index) return false;
        const auto &generated = offset.Generated(face);
        if (generated.Size() == 1) images[index - 1] = generated.First();
      }
    }
    if (solids.Extent() == 1) result.replace_shape(member);
    else assemble.Add(members, member);
  }
  if (result.shape.IsNull()) result.replace_shape(members);
  naming_inventory(result);
  TopTools_IndexedMapOfShape output, seen;
  TopExp::MapShapes(result.shape, TopAbs_FACE, output);
  for (size_t i = 0; i < input.sub_shapes.size(); ++i) {
    const auto &sub = input.sub_shapes[i];
    if (sub.ShapeType() != TopAbs_FACE) continue;
    const auto &face = TopoDS::Face(sub);
    const auto &next = images[i];
    const int index = output.FindIndex(next);
    if (!index || seen.Contains(next) ||
        !offset_matches(face, TopoDS::Face(output(index)), selected.Contains(face) ? distance : 0.)) {
      problem = i;
      return false;
    }
    seen.Add(next);
    links.emplace_back(i, TopoDS::Face(output(index)));
  }
  return seen.Extent() == output.Extent();
}

// A round has two intersecting supports. An end of a slot has parallel
// walls, even when its radius and tangency look just like a fillet.
struct RollingRound {
  size_t face, a, b;
  double radius;
};

static size_t source_slot(const ShapeRecord &input, const TopoDS_Shape &face) {
  return static_cast<size_t>(input.sub_shape_ids.FindIndex(face) - 1);
}

static TopTools_IndexedMapOfShape neighbours_of(const FaceNeighbours &adjacent,
                                                const TopoDS_Face &face) {
  TopTools_IndexedMapOfShape neighbours;
  for (TopExp_Explorer it(face, TopAbs_EDGE); it.More(); it.Next())
    for (const auto &other : adjacent.FindFromKey(it.Current()))
      if (!other.IsSame(face)) neighbours.Add(other);
  return neighbours;
}

static TopTools_IndexedMapOfShape tangent_planes(const FaceNeighbours &adjacent,
                                                const TopoDS_Face &face) {
  TopTools_IndexedMapOfShape single, planes;
  single.Add(face);
  const auto tangent = tangent_neighbours(adjacent, single);
  for (int i = 1; i <= tangent.Extent(); ++i)
    if (BRepAdaptor_Surface(TopoDS::Face(tangent(i))).GetType() == GeomAbs_Plane)
      planes.Add(tangent(i));
  return planes;
}

static bool rolling_set(const ShapeRecord &input, const FaceNeighbours &adjacent,
                        const TopTools_IndexedMapOfShape &selected,
                        TopTools_IndexedMapOfShape &patch,
                        std::vector<RollingRound> &rounds, uint64_t &problem,
                        bool &parallel) {
  // Follow the rim through its mitres and the spherical patch at a
  // three-way corner. Never extend the selection across a flat face.
  for (int i = 1; i <= patch.Extent(); ++i) {
    const auto face = TopoDS::Face(patch(i));
    problem = source_slot(input, face);
    const BRepAdaptor_Surface surface(face);
    const auto adjacent_faces = neighbours_of(adjacent, face);
    if (surface.GetType() == GeomAbs_Cylinder) {
      const auto planes = tangent_planes(adjacent, face);
      if (planes.Extent() != 2) return false;
      const auto p = BRepAdaptor_Surface(TopoDS::Face(planes(1))).Plane();
      const auto q = BRepAdaptor_Surface(TopoDS::Face(planes(2))).Plane();
      if (p.Axis().IsParallel(q.Axis(), 1.e-10)) {
        parallel = true;
        return false;
      }
      rounds.push_back({source_slot(input, face), source_slot(input, planes(1)),
                        source_slot(input, planes(2)), surface.Cylinder().Radius()});
    } else if (surface.GetType() != GeomAbs_Sphere || adjacent_faces.Extent() != 3) {
      return false;
    }
    for (int j = 1; j <= adjacent_faces.Extent(); ++j) {
      const auto &next = TopoDS::Face(adjacent_faces(j));
      if (selected.Contains(next)) continue;
      const auto type = BRepAdaptor_Surface(next).GetType();
      if (type == GeomAbs_Sphere || type == GeomAbs_Cylinder) patch.Add(next);
    }
  }
  return !rounds.empty();
}

// A support can stay or have a single trim. Refuse a split, a merge,
// a disappearance or a generated patch with no unique edge witness.
static TopoDS_Face unique_face(const TopTools_IndexedMapOfShape &output,
                              const TopTools_ListOfShape &images,
                              const TopoDS_Face &original = {}) {
  int index = original.IsNull() ? 0 : output.FindIndex(original);
  for (const auto &image : images) {
    if (image.ShapeType() != TopAbs_FACE) continue;
    const int next = output.FindIndex(image);
    if (!next) continue;
    if (index && next != index) return {};
    index = next;
  }
  return index ? TopoDS::Face(output(index)) : TopoDS_Face{};
}

static TopoDS_Edge sharp_edge(const TopoDS_Face &a, const TopoDS_Face &b) {
  TopTools_IndexedMapOfShape edges;
  TopExp::MapShapes(a, TopAbs_EDGE, edges);
  TopoDS_Edge found;
  for (TopExp_Explorer it(b, TopAbs_EDGE); it.More(); it.Next()) {
    if (!edges.Contains(it.Current())) continue;
    if (!found.IsNull()) return {};
    found = TopoDS::Edge(it.Current());
  }
  return found;
}

static bool roll_faces(const ShapeRecord &input, const FaceNeighbours &adjacent,
                       const TopTools_IndexedMapOfShape &selected, double distance,
                       TopTools_IndexedMapOfShape &patch, ShapeRecord &result,
                       MovedFaces &links, uint64_t &problem,
                       const Handle(CancelIndicator) &indicator, bool &parallel) {
  std::vector<RollingRound> rounds;
  if (!rolling_set(input, adjacent, selected, patch, rounds, problem, parallel)) return false;
  problem = rounds.front().face;
  BRepAlgoAPI_Defeaturing remove;
  remove.SetShape(input.shape);
  for (int i = 1; i <= patch.Extent(); ++i) remove.AddFaceToRemove(patch(i));
  remove.Build(indicator->Start());
  if (!remove.IsDone() || remove.HasErrors() || remove.Shape().IsNull()) return false;
  for (int i = 1; i <= patch.Extent(); ++i)
    if (!remove.IsDeleted(patch(i))) return false;

  ShapeRecord sharp, moved;
  sharp.replace_shape(remove.Shape());
  TopTools_IndexedMapOfShape faces, to_move;
  TopExp::MapShapes(sharp.shape, TopAbs_FACE, faces);
  std::vector<size_t> roots;
  for (size_t i = 0; i < input.sub_shapes.size(); ++i) {
    const auto &sub = input.sub_shapes[i];
    if (sub.ShapeType() != TopAbs_FACE || patch.Contains(sub)) continue;
    const auto face = unique_face(faces, remove.Modified(sub), TopoDS::Face(sub));
    if (face.IsNull() || !stationary_face(TopoDS::Face(sub), face)) return false;
    if (selected.Contains(sub)) to_move.Add(face);
    if (sharp.remember(face) != roots.size()) return false;
    roots.push_back(i);
  }
  if (roots.size() != static_cast<size_t>(faces.Extent())) return false;
  MovedFaces supports;
  uint64_t issue = UINT64_MAX;
  if (!move_supports(sharp, to_move, distance, moved, supports, issue, indicator)) {
    if (issue < roots.size()) problem = roots[issue];
    return false;
  }
  if (!direct_body(input.shape, moved.shape, indicator)) return false;
  std::vector<TopoDS_Face> current(input.sub_shapes.size());
  for (const auto &[index, face] : supports) current[roots[index]] = face;

  BRepFilletAPI_MakeFillet blend(moved.shape);
  std::vector<TopoDS_Edge> edges;
  for (const auto &r : rounds) {
    problem = r.face;
    auto edge = sharp_edge(current[r.a], current[r.b]);
    if (edge.IsNull()) return false;
    blend.Add(r.radius, edge);
    edges.push_back(edge);
  }
  blend.Build(indicator->Start());
  if (!blend.IsDone() || blend.Shape().IsNull()) return false;
  result.replace_shape(blend.Shape());
  naming_inventory(result);
  TopTools_IndexedMapOfShape final_faces, accounted;
  TopExp::MapShapes(result.shape, TopAbs_FACE, final_faces);
  for (const size_t index : roots) {
    const auto &old = TopoDS::Face(input.sub_shapes[index]);
    auto next = unique_face(final_faces, blend.Modified(current[index]), current[index]);
    if (next.IsNull() || !offset_matches(old, next, selected.Contains(old) ? distance : 0.)) {
      problem = index;
      return false;
    }
    current[index] = next;
    accounted.Add(next);
  }
  FaceNeighbours final_adjacency;
  TopExp::MapShapesAndAncestors(result.shape, TopAbs_EDGE, TopAbs_FACE, final_adjacency);
  for (size_t i = 0; i < rounds.size(); ++i) {
    const auto &r = rounds[i];
    problem = r.face;
    auto next = unique_face(final_faces, blend.Generated(edges[i]));
    if (next.IsNull()) return false;
    const BRepAdaptor_Surface surface(next);
    if (surface.GetType() != GeomAbs_Cylinder ||
        std::abs(surface.Cylinder().Radius() - r.radius) > 1.e-7) return false;
    const auto planes = tangent_planes(final_adjacency, next);
    if (!planes.Contains(current[r.a]) || !planes.Contains(current[r.b])) return false;
    current[r.face] = next;
    accounted.Add(next);
  }

  // The three incident rounds identify a corner even when the builder
  // does not report a vertex-to-sphere link.
  for (int i = 1; i <= patch.Extent(); ++i) {
    const auto &old = TopoDS::Face(patch(i));
    const auto index = source_slot(input, old);
    if (!current[index].IsNull()) continue;
    problem = index;
    const auto neighbours = neighbours_of(adjacent, old);
    const auto radius = BRepAdaptor_Surface(old).Sphere().Radius();
    for (int j = 1; j <= final_faces.Extent(); ++j) {
      const auto &next = TopoDS::Face(final_faces(j));
      const BRepAdaptor_Surface surface(next);
      if (surface.GetType() != GeomAbs_Sphere ||
          std::abs(surface.Sphere().Radius() - radius) > 1.e-7) continue;
      TopTools_IndexedMapOfShape single;
      single.Add(next);
      const auto touch = tangent_neighbours(final_adjacency, single);
      bool match = touch.Extent() == 3;
      for (int n = 1; n <= neighbours.Extent(); ++n)
        match = match && touch.Contains(current[source_slot(input, neighbours(n))]);
      if (!match) continue;
      if (!current[index].IsNull()) return false;
      current[index] = next;
    }
    if (current[index].IsNull()) return false;
    accounted.Add(current[index]);
  }
  if (accounted.Extent() != final_faces.Extent() ||
      accounted.Extent() != faces.Extent() + patch.Extent()) return false;
  for (size_t i = 0; i < current.size(); ++i)
    if (!current[i].IsNull()) links.emplace_back(i, current[i]);
  return true;
}

FcOcctStatus fc_occt_snap(FcOcctSession *session, uint64_t base, uint64_t base_face,
                          uint64_t target, uint64_t target_face, int32_t ledge,
                          const double *d, FcOcctCancelFn cancel, void *token,
                          uint64_t *out_shape, double *removed, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !out_shape || !removed || !d) return FC_OCCT_INVALID_INPUT;
    if (!session->shapes.count(base) || !session->shapes.count(target)) return FC_OCCT_UNKNOWN_HANDLE;
    if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
    const double length = d[3], t = d[4], w = d[5], p = d[6], gap = d[9], n = d[10];
    for (int i = 0; i < 12; ++i)
      if (!std::isfinite(d[i])) return FC_OCCT_INVALID_INPUT;
    if (n < 1. || n > 1000. || n != std::floor(n) || length <= t + gap ||
        t <= 0. || w <= 0. || p <= gap || gap < 0. || d[7] <= 0. || d[8] <= 0. ||
        d[7] >= std::acos(0.) || d[8] >= std::acos(0.) || d[11] <= 0. ||
        (n > 1. && d[11] <= w + 2. * gap)) return FC_OCCT_INVALID_INPUT;
    auto &source = session->shapes.at(base), &stock = session->shapes.at(target);
    naming_inventory(source);
    naming_inventory(stock);
    try {
      detail::Frame frame(detail::face(source, base_face));
      const auto start = frame.at(d[0], d[1]);
      frame.origin = start;
      frame.x.Rotate(gp_Ax1(start, frame.z), d[2]);
      frame.y = frame.z.Crossed(frame.x);
      const auto support = detail::face(stock, target_face);
      const bool mate = base != target;
      if (mate && (lip::outward(support).Dot(frame.x) > -1. + 1.e-12 ||
                   BRepAdaptor_Surface(support).Plane().Distance(start) > detail::eps))
        throw std::invalid_argument("Place the point on the inner wall plane and aim the hook into that wall.");
      const double peak = length + p / std::tan(d[8]);
      const double end = peak + p / std::tan(d[7]);
      if (!std::isfinite(end) || end <= peak || peak <= length)
        throw std::invalid_argument("Use less extreme hook angles.");
      detail::Tools tools;
      IntCurvesFace_ShapeIntersector ray;
      if (mate && !ledge) ray.Load(stock.shape, detail::eps);
      for (int i = 0; i < n; ++i) {
        if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
        const double y = i * d[11], half = w / 2. + gap;
        const uint64_t key = 16 * i;
        if (!mate) {
          const double front = -gap - (ledge ? p : 0.);
          const auto pt = [&](double x, double z) { return frame.at(x, y - w / 2., z); };
          tools.polygon(key, {pt(front - t, 0.), pt(front, 0.), pt(front, length),
                              pt(front + p, peak), pt(front, end), pt(front - t, end)},
                        gp_Vec(frame.y) * w);
          tools.footprint += t * w;
          tools.volume += w * (t * end + p * (end - length) / 2.);
        } else {
          const double lo = length - gap - (ledge ? t : 0.);
          const double hi = ledge ? length - gap : end + gap;
          const double depth = ledge ? -p : detail::depth(ray, frame.at(0., y, peak), frame.x);
          tools.polygon(key, {frame.at(0., y - half, lo), frame.at(0., y + half, lo),
                              frame.at(0., y + half, hi), frame.at(0., y - half, hi)},
                        gp_Vec(frame.x) * depth);
          tools.footprint += 2. * half * (hi - lo);
          tools.volume += 2. * half * (hi - lo) * std::abs(depth);
        }
      }
      return detail::apply(session, base, target, support, tools, mate && !ledge,
                           cancel, token, out_shape, removed, error);
    } catch (const std::invalid_argument &e) {
      write_error(error, e.what());
      return FC_OCCT_INVALID_INPUT;
    }
  });
}

FcOcctStatus fc_occt_joint(FcOcctSession *session, uint64_t base, uint64_t base_face,
                           uint64_t target, uint64_t target_face, const double *dimensions,
                           FcOcctCancelFn cancel, void *token, uint64_t *out_shape,
                           double *removed, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !out_shape || !removed || !dimensions) return FC_OCCT_INVALID_INPUT;
    if (!session->shapes.count(base) || !session->shapes.count(target)) return FC_OCCT_UNKNOWN_HANDLE;
    if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
    auto &first = session->shapes.at(base);
    auto &part = session->shapes.at(target);
    naming_inventory(first);
    naming_inventory(part);
    try {
      const bool cut = target != base;
      const joint::End end(detail::face(first, base_face));
      const auto support = detail::face(part, target_face);
      if (cut) {
        const joint::End mate(support);
        if (end.center.Distance(mate.center) > detail::eps ||
            std::abs(end.span - mate.span) > detail::eps ||
            std::abs(end.thickness - mate.thickness) > detail::eps ||
            end.normal.Dot(mate.normal) > -1. + 1.e-12 ||
            std::abs(end.along.Dot(mate.along)) < 1. - 1.e-12)
          throw std::invalid_argument("Choose matching plate ends that meet face to face.");
      }
      const double n = dimensions[0], w = dimensions[1], gap = dimensions[2], r = dimensions[3];
      if (!std::isfinite(n + w + gap + r) || n < 0. || w < 0. || (n == 0.) == (w == 0.) ||
          gap < 0. || r < 0. || std::floor(n) != n) return FC_OCCT_INVALID_INPUT;
      const double count = n > 0. ? n : std::floor(end.span / (2. * w) + 1.e-12);
      if (count < 1. || count > 1000.)
        throw std::invalid_argument("Fit between one and 1000 fingers along the plate end.");
      const double width = n > 0. ? end.span / (2. * n) : w;
      const double reach = std::sqrt(2.) * r;
      if (width <= 2. * gap + (2. - std::sqrt(2.)) * r + detail::eps ||
          reach >= std::min(width / 2. + gap, end.thickness + gap) - detail::eps)
        throw std::invalid_argument("Reduce the joint clearance or cutter radius, or use wider fingers.");
      detail::Tools tools;
      tools.joint_axis = end.along;
      for (uint64_t i = 0; i < static_cast<uint64_t>(count); ++i) {
        if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
        const double offset = (2. * i + 1. - count) * width;
        const double play = cut ? gap : 0.;
        joint::profile(tools, end, i, offset, width + 2. * play, end.thickness + play, cut ? r : 0.);
      }
      return detail::apply(session, base, target, support, tools, cut, cancel, token,
                           out_shape, removed, error);
    } catch (const std::invalid_argument &e) {
      write_error(error, e.what());
      return FC_OCCT_INVALID_INPUT;
    }
  });
}

FcOcctStatus fc_occt_grid(FcOcctSession *session, uint64_t stock, uint64_t face,
                          uint32_t sides, double size, double wall, double margin, double depth,
                          FcOcctCancelFn cancel, void *token, uint64_t *out_shape,
                          double *removed, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !out_shape || !removed || !std::isfinite(size + wall + margin + depth) ||
        size <= 0. || wall <= 0. || margin < 0. || depth < 0. ||
        (sides != 0 && sides != 3 && sides != 4 && sides != 6)) return FC_OCCT_INVALID_INPUT;
    if (!session->shapes.count(stock)) return FC_OCCT_UNKNOWN_HANDLE;
    if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
    auto &part = session->shapes.at(stock);
    naming_inventory(part);
    try {
      const auto support = detail::face(part, face);
      const grid::Layout layout(support, sides, size);
      const auto &frame = layout.frame;
      const gp_Dir inward = frame.z.Reversed();
      gp_Trsf local;
      local.SetTransformation(gp_Ax3(frame.origin, frame.z, frame.x));
      Bnd_Box box;
      BRepBndLib::AddOptimal(support.Moved(TopLoc_Location(local)), box, false, false);
      double x0, y0, z0, x1, y1, z1;
      box.Get(x0, y0, z0, x1, y1, z1);
      const double pitch = size + wall, root = std::sqrt(3.);
      const double dx = sides == 3 ? root * pitch : pitch;
      const double dy = sides == 3 ? 1.5 * pitch : sides == 4 ? pitch : root * pitch / 2.;
      const auto index = [](double x) {
        if (!std::isfinite(x) || std::abs(x) > 9999998.)
          throw std::invalid_argument("The grid is too fine or too far from the origin.");
        return static_cast<int>(std::floor(x));
      };
      const int r0 = index(y0 / dy) - 1, r1 = index(y1 / dy) + 1;
      const int c0 = index(x0 / dx) - 1, c1 = index(x1 / dx) + 1;
      if (int64_t(r1 - r0 + 1) * (c1 - c0 + 1) > 50000 || wall <= detail::eps || size <= detail::eps)
        throw std::invalid_argument("Increase the cell size or wall to reduce the grid.");
      detail::Tools tools;
      IntCurvesFace_ShapeIntersector ray;
      ray.Load(part.shape, detail::eps);
      for (int row = r0; row <= r1; ++row) {
        for (int col = c0; col <= c1; ++col) {
          for (unsigned half = 0; half <= (sides == 3 ? 1u : 0u); ++half) {
            if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
            const bool stagger = sides != 4 && row % 2 != 0;
            const double x = dx * (col + (stagger ? 0.5 : 0.) + 0.5 * half);
            const double y = dy * row + pitch * (sides == 3 ? 0.5 * half : 0.);
            const auto center = frame.at(x, y);
            if (BRepClass_FaceClassifier(support, center, detail::eps).State() != TopAbs_IN) continue;
            const auto wire = layout.opening(center, half);
            if (!layout.fits(wire, margin)) continue;
            if (tools.solids.Extent() >= 1000)
              throw std::invalid_argument("More than 1000 cells fit. Increase cell size, wall or margin.");
            const double travel = depth ? depth : detail::depth(ray, center, inward);
            if (depth) {
              ray.Perform(gp_Lin(center, inward), detail::eps, depth + detail::eps);
              if (!ray.IsDone() || ray.NbPnt() > 0)
                throw std::invalid_argument("Reduce the depth to leave a floor or choose Through.");
            }
            tools.prism(grid::address(row, col, half), wire, gp_Vec(inward) * travel);
            tools.footprint += layout.area;
            tools.volume += layout.area * travel;
          }
        }
      }
      if (tools.solids.IsEmpty())
        throw std::invalid_argument("No complete cell fits. Reduce the cell size or margin.");
      return detail::apply(session, stock, stock, support, tools, true, cancel, token,
                           out_shape, removed, error);
    } catch (const std::invalid_argument &e) {
      write_error(error, e.what());
      return FC_OCCT_INVALID_INPUT;
    }
  });
}

FcOcctStatus fc_occt_lip(FcOcctSession *session, uint64_t rim, uint64_t rim_face,
                         uint64_t target, uint64_t target_face, double height, double thickness,
                         double clearance, double draft, double fillet, FcOcctCancelFn cancel,
                         void *token, uint64_t *out_shape, double *removed, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !out_shape || !removed || !std::isfinite(height + thickness + clearance + draft + fillet)
        || height <= 0. || thickness <= 0. || clearance < 0. || draft < 0. || draft >= std::acos(0.)
        || fillet < 0. || thickness <= 2. * (height * std::tan(draft) + fillet))
      return FC_OCCT_INVALID_INPUT;
    if (!session->shapes.count(rim) || !session->shapes.count(target)) return FC_OCCT_UNKNOWN_HANDLE;
    if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
    auto &source = session->shapes.at(rim), &stock = session->shapes.at(target);
    naming_inventory(source);
    naming_inventory(stock);
    const auto face = [](const ShapeRecord &s, uint64_t i) {
      if (i >= s.sub_shapes.size() || s.sub_shapes[i].ShapeType() != TopAbs_FACE)
        throw std::invalid_argument("Choose a planar wall end.");
      return TopoDS::Face(s.sub_shapes[i]);
    };
    const auto wall = face(source, rim_face), support = face(stock, target_face);
    const auto normal = lip::outward(wall);
    const bool groove = rim != target;
    if (groove && (normal.Dot(lip::outward(support)) > -1. + 1.e-12 ||
        BRepAdaptor_Surface(wall).Plane().Distance(BRepAdaptor_Surface(support).Plane().Location()) > lip::eps)) {
      write_error(error, "The lid and rim must meet in one plane with opposite normals.");
      return FC_OCCT_INVALID_INPUT;
    }
    lip::Tool tool;
    try {
      tool = lip::section(wall, normal, height + (groove ? clearance : 0.), thickness,
                          groove ? clearance : 0., draft, groove ? 0. : fillet);
    } catch (const std::invalid_argument &e) {
      write_error(error, e.what());
      return FC_OCCT_INVALID_INPUT;
    }
    if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
    TopTools_ListOfShape objects, tools;
    objects.Append(stock.shape);
    tools.Append(tool.solid);
    BRepAlgoAPI_BooleanOperation operation;
    operation.SetNonDestructive(true);
    operation.SetArguments(objects);
    operation.SetTools(tools);
    operation.SetOperation(groove ? BOPAlgo_CUT : BOPAlgo_FUSE);
    Handle(CancelIndicator) indicator = new CancelIndicator(cancel, token);
    operation.Build(indicator->Start());
    if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
    if (!operation.IsDone() || operation.Modified(support).IsEmpty()) {
      write_error(error, "The lip and groove must fit on the selected wall ends.");
      return FC_OCCT_KERNEL;
    }
    ShapeRecord result;
    result.replace_shape(operation.Shape());
    if (checked_result(result, groove ? "Groove" : "Lip", true, error) != FC_OCCT_OK)
      return FC_OCCT_KERNEL;
    *removed = input_volume(stock, session->input_integral) - result.properties->volume;
    const double expected = volume_integral(tool.solid);
    double contact = measured_area(support);
    for (const auto &remaining : operation.Modified(support)) contact -= measured_area(remaining);
    if (std::abs(contact - tool.footprint) > lip::eps * std::max(1., tool.footprint) ||
        (groove && operation.IsDeleted(tool.links.back().second))) {
      write_error(error, "The groove needs a complete floor and the full profile must fit on the selected face.");
      return FC_OCCT_KERNEL;
    }
    if (result.properties->count != stock.properties->count ||
        std::abs((groove ? *removed : -*removed) - expected) > lip::eps * std::max(1., expected)) {
      write_error(error, "The full profile does not fit. Check the wall width and lid depth.");
      return FC_OCCT_KERNEL;
    }
    naming_inventory(result);
    prepare_result(result, {stock.shape}, [&] {
      naming_operation(result, operation, target, stock);
      if (groove) {
        for (size_t i = 0; i < source.sub_shapes.size(); ++i)
          naming_deleted(result, rim, i, naming_kind(source.sub_shapes[i]));
      }
      for (const auto &[from, part] : tool.links) {
        const auto index = source_slot(source, from);
        naming_link(result, rim, index, naming_kind(from), 2, part);
        for (const auto &out : operation.Modified(part))
          naming_link(result, rim, index, naming_kind(from), 2, out);
      }
    });
    if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
    *out_shape = session->next_shape++;
    session->shapes.emplace(*out_shape, std::move(result));
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_thread_cylinder(FcOcctSession *session, uint64_t shape, uint64_t face,
                                     double *geometry, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !geometry) return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    const auto &subs = found->second.sub_shapes;
    thread_wall::Cylinder wall;
    if (face >= subs.size() || subs[face].ShapeType() != TopAbs_FACE ||
        !wall.read(TopoDS::Face(subs[face]), false)) {
      write_error(error, "Thread needs a full cylinder with two circular rims.");
      return FC_OCCT_INVALID_INPUT;
    }
    for (int i = 0; i < 3; ++i) {
      geometry[i] = wall.frame.Location().Coord(i + 1);
      geometry[i + 3] = wall.frame.Direction().Coord(i + 1);
    }
    geometry[6] = wall.radius * 2.;
    geometry[7] = wall.length;
    geometry[8] = wall.inside ? 1. : 0.;
    // An opening is an inner boundary on the adjoining end face. A
    // bottom or a reducing shoulder has the rim on its outer wire.
    int openings = 0;
    if (wall.inside) {
      auto &inner = found->second.inner_edges;
      if (!inner) {
        // A perforated face can border hundreds of rims. Classify its
        // wires once instead of searching the entire solid for every rim.
        TopTools_IndexedMapOfShape edges;
        for (TopExp_Explorer it(found->second.shape, TopAbs_FACE); it.More(); it.Next()) {
          const auto &adjacent = TopoDS::Face(it.Current());
          const auto outer = BRepTools::OuterWire(adjacent);
          if (outer.IsNull()) continue;
          for (TopExp_Explorer w(adjacent, TopAbs_WIRE); w.More(); w.Next()) {
            if (!w.Current().IsSame(outer)) TopExp::MapShapes(w.Current(), TopAbs_EDGE, edges);
          }
        }
        inner.emplace(std::move(edges));
      }
      for (const auto &rim : wall.rims)
        if (inner->Contains(rim)) ++openings;
    }
    geometry[9] = openings == 2 ? 1. : 0.;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_thread(FcOcctSession *session, uint64_t shape, uint64_t face, double size,
                            double pitch, double length, double gap, int32_t left, int32_t reverse,
                            int32_t chamfer, int32_t cosmetic, FcOcctCancelFn cancel, void *token,
                            uint64_t *out_shape, double *removed, FcOcctError *error) noexcept {
  return guarded(error, [&]() -> FcOcctStatus {
    if (!session || !out_shape || !removed || !std::isfinite(size) || size <= 0. ||
        !std::isfinite(pitch) || pitch <= 0. || !std::isfinite(length) || length <= 0. ||
        !std::isfinite(gap) || gap < 0.)
      return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    auto &source = found->second;
    naming_inventory(source);
    thread_wall::Cylinder wall;
    if (face >= source.sub_shapes.size() || source.sub_shapes[face].ShapeType() != TopAbs_FACE ||
        !wall.read(TopoDS::Face(source.sub_shapes[face]), reverse) ||
        length > wall.length + 1.e-7) {
      write_error(error, "Select a full cylinder and keep the thread within its length.");
      return FC_OCCT_INVALID_INPUT;
    }
    if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
    ShapeRecord result;
    if (cosmetic) {
      result.replace_shape(source.shape);
      result.properties = source.properties;
      naming_inventory(result);
      for (size_t i = 0; i < source.sub_shapes.size(); ++i) {
        const auto &sub = source.sub_shapes[i];
        naming_link(result, shape, i, naming_kind(sub), 0, sub);
      }
      *removed = 0.;
    } else {
      if (length > 100. * pitch + 1.e-7 || length < 1.e-5) {
        write_error(error, "Use a positive length up to 100 turns or choose designation only.");
        return FC_OCCT_INVALID_INPUT;
      }
      // Sewing may adjust shared edge tolerances. Isolate the source topology.
      BRepBuilderAPI_Copy copy(source.shape, false);
      const auto target = TopoDS::Face(copy.ModifiedShape(source.sub_shapes[face]));
      TopoDS_Shell owner;
      for (TopExp_Explorer it(copy.Shape(), TopAbs_SHELL); it.More(); it.Next())
        if (thread_wall::owns(it.Current(), target)) owner = TopoDS::Shell(it.Current());
      if (owner.IsNull()) return FC_OCCT_INVALID_INPUT;
      const bool partial = length < wall.length - 1.e-7;
      TopoDS_Edge rims[2];
      TopoDS_Face adjacent[2];
      for (int i = 0; i < 2; ++i) {
        rims[i] = TopoDS::Edge(copy.ModifiedShape(wall.rims[i]));
        for (TopExp_Explorer it(owner, TopAbs_FACE); it.More(); it.Next())
          if (!it.Current().IsSame(target) && thread_wall::owns(it.Current(), rims[i]))
            adjacent[i] = TopoDS::Face(it.Current());
        if (adjacent[i].IsNull()) return FC_OCCT_INVALID_INPUT;
      }
      const bool tip =
          !partial && wall.inside && BRepAdaptor_Surface(adjacent[1]).GetType() == GeomAbs_Cone;
      thread_wall::SurfaceSet pieces;
      if (!thread_wall::build(pieces, wall.frame, size, wall.radius, pitch, length, wall.inside,
                              left, gap, chamfer, partial || tip, cancel, token))
        return FC_OCCT_CANCELLED;
      auto &sew = pieces.sew;
      TopoDS_Face replacement[2], remainder;
      for (int i = 0; i < 2; ++i) {
        // The wire builder expects a nonempty list even for a failed trim.
        if (pieces.rims[i].IsEmpty()) {
          write_error(error, "The thread does not meet the end of the selected wall.");
          return FC_OCCT_KERNEL;
        }
        BRepBuilderAPI_MakeWire join;
        join.Add(pieces.rims[i]);
        if (!join.IsDone() || !join.Wire().Closed()) {
          write_error(error, "Thread end does not close.");
          return FC_OCCT_KERNEL;
        }
        if (i && (partial || tip)) {
          auto end = wall.frame;
          end.Translate(gp_Vec(end.Direction()) * length);
          BRepBuilderAPI_MakeWire circle(rims[1]);
          if (partial) {
            Handle(Geom_CylindricalSurface) surface =
                new Geom_CylindricalSurface(gp_Ax3(end), wall.radius);
            remainder = BRepBuilderAPI_MakeFace(surface, 0., 2. * std::acos(-1.), 0.,
                                                wall.length - length, 1.e-7)
                            .Face();
            sew.Add(remainder);
            circle =
                BRepBuilderAPI_MakeWire(BRepBuilderAPI_MakeEdge(gp_Circ(end, wall.radius)).Edge());
          }
          pieces.add(wall.inside ? thread_wall::shoulder(end, join.Wire(), circle.Wire())
                                 : thread_wall::shoulder(end, circle.Wire(), join.Wire()),
                     5);
        } else {
          if (BRepAdaptor_Surface(adjacent[i]).GetType() != GeomAbs_Plane) {
            write_error(error, "Thread needs a flat entry. Try the other end or a shorter length.");
            return FC_OCCT_INVALID_INPUT;
          }
          replacement[i] = thread_wall::end_face(adjacent[i], rims[i], join.Wire());
          sew.Add(replacement[i]);
        }
      }
      for (TopExp_Explorer it(owner, TopAbs_FACE); it.More(); it.Next()) {
        const auto &f = it.Current();
        if (!f.IsSame(target) && !f.IsSame(adjacent[0]) &&
            (replacement[1].IsNull() || !f.IsSame(adjacent[1])))
          sew.Add(f);
      }
      Handle(CancelIndicator) indicator = new CancelIndicator(cancel, token);
      sew.Perform(indicator->Start());
      if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
      if (sew.SewedShape().ShapeType() != TopAbs_SHELL || sew.NbFreeEdges()) {
        write_error(error, "Thread leaves an open boundary.");
        return FC_OCCT_KERNEL;
      }
      auto solid = BRepBuilderAPI_MakeSolid(TopoDS::Shell(sew.SewedShape())).Solid();
      if (!BRepLib::OrientClosedSolid(solid)) return FC_OCCT_KERNEL;
      const auto shell = TopoDS_Iterator(solid).Value();
      Handle(BRepTools_ReShape) change = new BRepTools_ReShape;
      change->Replace(owner, shell);
      result.replace_shape(change->Apply(copy.Shape()));
      if (checked_result(result, "Thread", true, error) != FC_OCCT_OK) return FC_OCCT_KERNEL;
      *removed = input_volume(source, session->input_integral) - result.properties->volume;
      if (*removed <= 0.) {
        write_error(error, "Thread must remove material from the selected wall.");
        return FC_OCCT_KERNEL;
      }
      naming_inventory(result);
      prepare_result(result, {source.shape}, [&] {
        auto after = [&](const TopoDS_Shape &s) {
          return !s.IsNull() && sew.IsModifiedSubShape(s) ? sew.ModifiedSubShape(s) : s;
        };
        for (size_t i = 0; i < source.sub_shapes.size(); ++i) {
          const auto &sub = source.sub_shapes[i];
          auto part = copy.ModifiedShape(sub);
          if (i == face) part = remainder;
          for (int k = 0; k < 2; ++k)
            if (!replacement[k].IsNull() && part.IsSame(adjacent[k])) part = replacement[k];
          part = after(part);
          if (naming_contains(result, part))
            naming_link(result, shape, i, naming_kind(sub), 1, part);
          else
            naming_deleted(result, shape, i, naming_kind(sub));
        }
        for (const auto &[part, section] : pieces.generated) {
          naming_link(result, shape, face, 0, 2, after(part));
          naming_link(result, 0, section, 13, 2, after(part));
        }
      });
    }
    if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
    *out_shape = session->next_shape++;
    session->shapes.emplace(*out_shape, std::move(result));
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_move_faces(FcOcctSession *session, uint64_t shape,
                                const uint64_t *faces, size_t count, double distance,
                                FcOcctCancelFn cancel, void *cancel_context, uint64_t *out_shape,
                                double *out_removed_volume, uint64_t *out_problem_face,
                                FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (!session || !faces || !count || !out_shape || !out_removed_volume || !out_problem_face ||
        !std::isfinite(distance) || distance == 0.) {
      write_error(out_error, "invalid face offset input");
      return FC_OCCT_INVALID_INPUT;
    }
    *out_problem_face = UINT64_MAX;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) {
      write_error(out_error, "the input shape was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }
    ShapeRecord &source = found->second;
    naming_inventory(source);
    ShapeRecord copy;
    const auto &input = elementary_input(source, copy);
    TopTools_IndexedMapOfShape selected;
    for (size_t i = 0; i < count; ++i) {
      const auto index = faces[i];
      if (index >= input.sub_shapes.size() || input.sub_shapes[index].ShapeType() != TopAbs_FACE) {
        write_error(out_error, "select faces of the input shape");
        return FC_OCCT_INVALID_INPUT;
      }
      const auto &face = TopoDS::Face(input.sub_shapes[index]);
      const auto type = BRepAdaptor_Surface(face).GetType();
      if (type != GeomAbs_Plane && type != GeomAbs_Cylinder) {
        *out_problem_face = index;
        write_error(out_error, "select a plane or a cylinder");
        return FC_OCCT_KERNEL;
      }
      selected.Add(face);
    }
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    ShapeRecord result;
    MovedFaces links;
    FaceNeighbours adjacent;
    TopExp::MapShapesAndUniqueAncestors(input.shape, TopAbs_EDGE, TopAbs_FACE, adjacent);
    // MakeOffset intersects the entire shell, including unchanged trims.
    // Rebuilding a spline intersection on a STEP part can fault in OCCT
    // while reconstructing its 3D curve. Reject it before entering the builder.
    for (int i = 1; i <= adjacent.Extent(); ++i) {
      const auto &edge = TopoDS::Edge(adjacent.FindKey(i));
      const auto &uses = adjacent.FindFromIndex(i);
      // A periodic seam can be stored as a spline but joins no two faces.
      if (uses.Size() < 2 || BRep_Tool::Degenerated(edge)) continue;
      const auto type = BRepAdaptor_Curve(edge).GetType();
      if (type != GeomAbs_BSplineCurve && type != GeomAbs_BezierCurve) continue;
      // Name the curved neighbour, including a variable-radius blend,
      // when it trims a plane.
      *out_problem_face = source_slot(input, uses.First());
      for (const auto &other : uses) {
        if (selected.Contains(other)) continue;
        *out_problem_face = source_slot(input, other);
        if (BRepAdaptor_Surface(TopoDS::Face(other)).GetType() != GeomAbs_Plane) break;
      }
      write_error(out_error, "cannot safely rebuild a spline intersection");
      return FC_OCCT_KERNEL;
    }
    Handle(CancelIndicator) indicator = new CancelIndicator(cancel, cancel_context);
    auto tangent = tangent_neighbours(adjacent, selected);
    if (!tangent.IsEmpty()) {
      bool parallel = false;
      if (!roll_faces(input, adjacent, selected, distance, tangent, result, links,
                      *out_problem_face, indicator, parallel)) {
        if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
        write_error(out_error, parallel ? "the parallel walls cannot meet at an edge"
                                        : "cannot keep the radius and both tangencies");
        return FC_OCCT_KERNEL;
      }
    } else if (!move_supports(input, selected, distance, result, links,
                              *out_problem_face, indicator)) {
      if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
      write_error(out_error, "the offset cannot keep the neighbouring surfaces in place");
      return FC_OCCT_KERNEL;
    }
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    const bool sound = direct_body(source.shape, result.shape, indicator);
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    if (!sound) {
      write_error(out_error, "the offset would cross another wall or change the solid structure");
      return FC_OCCT_KERNEL;
    }
    if (checked_result(result, "face offset", true, out_error) != FC_OCCT_OK) return FC_OCCT_KERNEL;
    const double removed = input_volume(source, session->input_integral) - result.properties->volume;
    if (!(removed * distance < 0.)) {
      write_error(out_error, "the volume changed in the wrong direction");
      return FC_OCCT_KERNEL;
    }
    prepare_result(result, {input.shape}, [&] {
      for (const auto &[index, face] : links) naming_link(result, shape, index, 0, 1, face);
      for (size_t i = 0; i < source.sub_shapes.size(); ++i) {
        const auto &sub = source.sub_shapes[i];
        if (sub.ShapeType() != TopAbs_FACE) naming_deleted(result, shape, i, naming_kind(sub));
      }
    });
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    const auto id = session->next_shape++;
    session->shapes.emplace(id, std::move(result));
    *out_shape = id;
    *out_removed_volume = removed;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_draft(FcOcctSession *session, uint64_t shape,
                           const uint64_t *faces, size_t count, const FcOcctPlane *plane,
                           int32_t reversed, double angle, FcOcctCancelFn cancel,
                           void *cancel_context, uint64_t *out_shape, double *out_removed_volume,
                           uint64_t *out_problem_face, FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (!session || !faces || !count || !plane || !out_shape || !out_removed_volume ||
        !out_problem_face || !finite3(plane->origin) || !finite3(plane->normal) ||
        !std::isfinite(angle) || angle <= 0. || angle >= std::acos(0.)) {
      write_error(out_error, "invalid draft input");
      return FC_OCCT_INVALID_INPUT;
    }
    *out_problem_face = UINT64_MAX;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) {
      write_error(out_error, "the input shape was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }
    ShapeRecord &source = found->second;
    naming_inventory(source);
    const gp_Pnt origin(plane->origin[0], plane->origin[1], plane->origin[2]);
    const gp_Dir normal(plane->normal[0], plane->normal[1], plane->normal[2]);
    const gp_Pln neutral(origin, normal);
    const gp_Dir pull = reversed ? normal.Reversed() : normal;
    ShapeRecord copy;
    const auto &input = elementary_input(source, copy);
    BRepOffsetAPI_DraftAngle maker(input.shape);
    auto failure = [&]() {
      const auto &problem = maker.ProblematicShape();
      if (!problem.IsNull() && problem.ShapeType() == TopAbs_FACE) {
        const int index = input.sub_shape_ids.FindIndex(problem);
        if (index > 0) *out_problem_face = static_cast<uint64_t>(index - 1);
      }
      const char *message = "the draft builder failed";
      switch (maker.Status()) {
      case Draft_FaceRecomputation: message = "could not recompute a face"; break;
      case Draft_EdgeRecomputation: message = "could not recompute an edge"; break;
      case Draft_VertexRecomputation: message = "could not recompute a vertex"; break;
      case Draft_NoError: break;
      }
      write_error(out_error, message);
      return FC_OCCT_KERNEL;
    };
    for (size_t i = 0; i < count; ++i) {
      if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
      const auto index = faces[i];
      if (index >= input.sub_shapes.size() || input.sub_shapes[index].ShapeType() != TopAbs_FACE) {
        write_error(out_error, "the selected handle is not a face of the input shape");
        return FC_OCCT_INVALID_INPUT;
      }
      maker.Add(TopoDS::Face(input.sub_shapes[index]), pull, angle, neutral);
      if (!maker.AddDone()) return failure();
    }
    maker.Build();
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    if (!maker.IsDone()) return failure();
    ShapeRecord result;
    result.replace_shape(maker.Shape());
    if (checked_result(result, "draft", true, out_error) != FC_OCCT_OK) return FC_OCCT_KERNEL;
    const double removed = input_volume(source, session->input_integral) - result.properties->volume;
    prepare_result(result, {input.shape}, [&] {
      naming_inventory(result);
      naming_operation(result, maker, shape, input);
    });
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    const auto id = session->next_shape++;
    session->shapes.emplace(id, std::move(result));
    *out_shape = id;
    *out_removed_volume = removed;
    return FC_OCCT_OK;
  });
}

// With no openings MakeThickSolidByJoin returns just the offset boundary.
// Keep the original shell too, reversing the one that bounds the void.
static FcOcctStatus enclose_cavity(const TopoDS_Shape &input, const TopoDS_Shape &offset,
    bool outward, double original_volume, TopoDS_Shape &result, FcOcctError *error) {
  TopTools_IndexedMapOfShape original, shifted;
  TopExp::MapShapes(input, TopAbs_SHELL, original);
  TopExp::MapShapes(offset, TopAbs_SHELL, shifted);
  if (original.Extent() != 1 || shifted.Extent() != 1) {
    write_error(error, "a closed wall needs one original shell and one offset shell");
    return FC_OCCT_KERNEL;
  }
  const auto &outer = TopoDS::Shell(outward ? shifted(1) : original(1));
  auto inner = TopoDS::Shell(outward ? original(1) : shifted(1));
  inner.Reverse();
  result = BRepBuilderAPI_MakeSolid(outer, inner).Solid();
  TopTools_IndexedMapOfShape shells;
  TopExp::MapShapes(result, TopAbs_SHELL, shells);
  const double volume = volume_integral(shifted(1));
  if (!ferritecad::closed_wall_offset(shells.Extent(), outward, original_volume, volume)) {
    write_error(error, "the offset shell does not enclose a valid cavity in this direction");
    return FC_OCCT_KERNEL;
  }
  return FC_OCCT_OK;
}

static bool reversed_walls(const TopoDS_Shape &input,
                           const TopTools_IndexedMapOfShape &remaining) {
  TopTools_IndexedMapOfShape original;
  TopExp::MapShapes(input, TopAbs_FACE, original);
  for (const auto &face : original) {
    const int index = remaining.FindIndex(face);
    if (index && !face.Reversed().IsEqual(remaining(index))) return false;
  }
  return true;
}

FcOcctStatus fc_occt_shell(FcOcctSession *session, uint64_t shape,
                           double thickness, int32_t outward, const uint64_t *open_faces,
                           size_t open_face_count, FcOcctCancelFn cancel,
                           void *cancel_context, uint64_t *out_shape,
                           double *out_removed_volume, FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (!session || !out_shape || !out_removed_volume || (open_face_count && !open_faces) ||
        !std::isfinite(thickness) || thickness <= 0.) {
      write_error(out_error, "a shell needs a positive finite wall thickness and valid opening data");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) {
      write_error(out_error, "the input shape was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }
    ShapeRecord &source = found->second;
    naming_inventory(source);
    TopTools_IndexedMapOfShape solids;
    TopExp::MapShapes(source.shape, TopAbs_SOLID, solids);
    const bool closed = open_face_count == 0;
    if (closed && solids.Extent() != 1) {
      write_error(out_error, "a closed shell needs exactly one solid, found " +
                             std::to_string(solids.Extent()));
      return FC_OCCT_TOPOLOGY;
    }
    const double distance = outward ? thickness : -thickness;
    const auto join = outward ? GeomAbs_Intersection : GeomAbs_Arc;
    TopTools_IndexedDataMapOfShapeListOfShape owners;
    TopExp::MapShapesAndUniqueAncestors(source.shape, TopAbs_FACE, TopAbs_SOLID, owners);
    std::vector<TopTools_ListOfShape> openings(solids.Extent());
    for (size_t i = 0; i < open_face_count; ++i) {
      const auto id = open_faces[i];
      if (id >= source.sub_shapes.size() || source.sub_shapes[id].ShapeType() != TopAbs_FACE) {
        write_error(out_error, "the selected handle is not a face of the input shape");
        return FC_OCCT_INVALID_INPUT;
      }
      const auto &face = source.sub_shapes[id];
      if (!owners.Contains(face) || owners.FindFromKey(face).Extent() != 1) {
        write_error(out_error, "a shell opening must belong to exactly one solid");
        return FC_OCCT_TOPOLOGY;
      }
      openings[solids.FindIndex(owners.FindFromKey(face).First()) - 1].Append(face);
    }

    ShapeRecord result;
    ResultProperties members_facts;
    members_facts.volumes_checked = true;
    members_facts.geometry_checked = true;
    members_facts.minimum_volume = std::numeric_limits<double>::infinity();
    const auto remember_member = [&](double volume) {
      ++members_facts.count;
      members_facts.volume += volume;
      members_facts.minimum_volume = std::min(members_facts.minimum_volume, volume);
      members_facts.member_volumes.push_back(volume);
    };
    BRep_Builder assemble;
    TopoDS_Compound members;
    assemble.MakeCompound(members);
    BRepTools_History history;
    double removed = 0.;
    Handle(CancelIndicator) indicator = new CancelIndicator(cancel, cancel_context);
    for (int i = 1; i <= solids.Extent(); ++i) {
      if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
      const auto &input = solids(i);
      const auto &faces = openings[i - 1];
      if (!closed && faces.IsEmpty()) {
        assemble.Add(members, input);
        remember_member(input_volume(source, session->input_integral, i));
        members_facts.geometry_checked = false;
        continue;
      }
      BRepOffsetAPI_MakeOffsetShape offset;
      BRepOffsetAPI_MakeThickSolid wall;
      BRepOffsetAPI_MakeOffsetShape &maker = closed ? offset : wall;
      if (closed) {
        offset.PerformByJoin(input, distance, Precision::Confusion(), BRepOffset_Skin,
                             false, false, join, false, indicator->Start());
      } else {
        wall.MakeThickSolidByJoin(input, faces, distance, Precision::Confusion(),
                                  BRepOffset_Skin, false, false, join, false,
                                  indicator->Start());
      }
      if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
      if (!maker.IsDone() || maker.Shape().IsNull()) {
        write_error(out_error, outward ? "Open CASCADE could not build the outward wall"
                                       : "Open CASCADE could not build the inward wall");
        return FC_OCCT_KERNEL;
      }
      const double before = input_volume(source, session->input_integral, i);
      TopoDS_Shape hollow;
      if (closed) {
        const auto status = enclose_cavity(input, maker.Shape(), outward, before, hollow, out_error);
        if (status != FC_OCCT_OK) return status;
      } else {
        hollow = maker.Shape();
      }
      const auto facts = result_properties(hollow, true, true);
      const double change = before - facts.volume;
      TopTools_IndexedMapOfShape remaining;
      TopExp::MapShapes(hollow, TopAbs_FACE, remaining);
      bool opening_kept = false;
      for (const auto &face : faces) opening_kept |= remaining.Contains(face);
      const auto member = fc_occt_check_shell_member(facts.count, opening_kept,
                                                     !closed && !outward, before, change, out_error);
      if (member != FC_OCCT_OK) return member;
      // A retained exterior face must now bound the inside of the wall.
      // Flipping a negative result could also hide a folded wall.
      if (outward && !closed && !reversed_walls(input, remaining)) {
        write_error(out_error, "the outward wall has a retained face with the wrong orientation");
        return FC_OCCT_KERNEL;
      }
      const auto status = check_result(facts, "shell", out_error);
      if (status != FC_OCCT_OK) return status;
      removed += change;
      // Members are hollowed independently. Collect only this member's native
      // relations; the common collector checks membership in the final set.
      for (auto kind : {TopAbs_FACE, TopAbs_EDGE, TopAbs_VERTEX}) {
        TopTools_IndexedMapOfShape inputs;
        TopExp::MapShapes(input, kind, inputs);
        for (const auto &sub : inputs) {
          for (const auto &out : maker.Modified(sub)) history.AddModified(sub, out);
          for (const auto &out : maker.Generated(sub)) history.AddGenerated(sub, out);
        }
      }
      remember_member(facts.volume);
      if (solids.Extent() == 1) {
        result.replace_shape(hollow);
      } else {
        assemble.Add(members, hollow);
      }
    }
    if (result.shape.IsNull()) result.replace_shape(members);
    result.properties = std::move(members_facts);
    prepare_result(result, {source.shape}, [&] {
      naming_inventory(result);
      naming_operation(result, history, shape, source);
    });
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    const auto id = session->next_shape++;
    session->shapes.emplace(id, std::move(result));
    *out_shape = id;
    *out_removed_volume = removed;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_shape_is_valid(FcOcctSession *session, uint64_t shape,
                                    uint8_t *out_valid,
                                    FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (session == nullptr || out_valid == nullptr) {
      write_error(out_error, "fc_occt_shape_is_valid was given a null argument");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) {
      write_error(out_error, "shape " + std::to_string(shape) +
                                 " was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }
    *out_valid = well_formed(found->second.shape) ? 1 : 0;
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_tessellate(
    FcOcctSession *session, uint64_t shape, double linear_deflection,
    double angular_deflection, uint8_t relative, uint8_t viewport,
    FcOcctCancelFn cancel,
    void *cancel_context, FcOcctMesh **out_mesh,
    FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (out_mesh != nullptr) {
      *out_mesh = nullptr;
    }
    if (session == nullptr || out_mesh == nullptr) {
      write_error(out_error, "fc_occt_tessellate was given a null argument");
      return FC_OCCT_INVALID_INPUT;
    }
    if (!std::isfinite(linear_deflection) || linear_deflection <= 0.0 ||
        !std::isfinite(angular_deflection) || angular_deflection <= 0.0) {
      write_error(out_error,
                  "tessellation needs positive, finite deflections");
      return FC_OCCT_INVALID_INPUT;
    }
    if (viewport > 1) {
      write_error(out_error, "viewport tessellation must be encoded as 0 or 1");
      return FC_OCCT_INVALID_INPUT;
    }
    if (relative > 1) {
      write_error(out_error, "relative tessellation must be encoded as 0 or 1");
      return FC_OCCT_INVALID_INPUT;
    }

    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) {
      write_error(out_error, "shape " + std::to_string(shape) +
                                 " was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }
    if (cancelled(cancel, cancel_context)) {
      return FC_OCCT_CANCELLED;
    }

    ShapeRecord &record = found->second;
    Handle(CancelIndicator) indicator = new CancelIndicator(cancel, cancel_context);

    // A triangulation is transient derived data attached to the B-Rep. OCCT
    // reuses an existing fine mesh for a later coarse request; without this
    // clean, identical parameters can produce 632 triangles after a fine call
    // and 28 on a fresh shape. Every request must depend on its own parameters,
    // not on which picture happened to be drawn first.
    BRepTools::Clean(record.shape);
    // Clean transient triangulation on every exit path (success, error,
    // cancellation, or exception) so drawing cannot affect later serialisation
    // or a subsequent tessellation.
    struct CleanGuard {
      TopoDS_Shape &shape;
      ~CleanGuard() noexcept {
        try {
          BRepTools::Clean(shape);
        } catch (...) {
        }
      }
    } clean_on_exit{record.shape};

    // The three public controls are explicit. Face discretisation runs in
    // parallel because each face is meshed independently, while TopExp_Explorer
    // below packs faces in fixed topological order. On each platform, tests check
    // that parallel and serial runs produce bit-identical meshes. The remaining OCCT
    // defaults are covered by the kernel build identity and therefore by every
    // mesh cache key.
    IMeshTools_Parameters parameters;
    parameters.Deflection = linear_deflection;
    parameters.Angle = angular_deflection;
    parameters.Relative = relative != 0;
    parameters.InParallel = !session->force_serial_mesh;
    const Standard_Integer bad_status =
        IMeshData_OpenWire | IMeshData_SelfIntersectingWire |
        IMeshData_Failure | IMeshData_UnorientedWire | IMeshData_TooFewPoints;
    auto perform = [&](bool batch) {
      BRepMesh_IncrementalMesh mesher;
      mesher.SetShape(record.shape);
      mesher.ChangeParameters() = parameters;
      ++session->pass_counts.mesh_performs;
      if (parameters.InParallel) ++session->pass_counts.mesh_in_parallel;
      auto context = mesh_context(batch);
      mesher.Perform(context, indicator->Start());
      return mesher.GetStatusFlags() | (mesher.IsDone() ? 0 : IMeshData_Failure);
    };
    bool batch = false;
    for (TopExp_Explorer it(record.shape, TopAbs_FACE); viewport && !batch && it.More(); it.Next())
      batch = perforated_plane(TopoDS::Face(it.Current()));
    const bool grid = viewport && !relative && linear_deflection > 0.01 &&
                      angular_deflection <= 0.2 &&
                      round_view(record.shape, linear_deflection, angular_deflection,
                                 cancel, cancel_context);
    if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
    auto mesh_status = grid ? 0 : perform(batch);
    if ((mesh_status & IMeshData_UserBreak) || cancelled(cancel, cancel_context))
      return FC_OCCT_CANCELLED;
    if (batch && session->after_batch_mesh) session->after_batch_mesh(record.shape);
    if (batch && ((mesh_status & bad_status) ||
                  !complete_view(record.shape, cancel, cancel_context))) {
      if (cancelled(cancel, cancel_context)) return FC_OCCT_CANCELLED;
      BRepTools::Clean(record.shape);
      mesh_status = perform(false);
      if ((mesh_status & IMeshData_UserBreak) || cancelled(cancel, cancel_context))
        return FC_OCCT_CANCELLED;
    }
    if ((mesh_status & bad_status) != 0) {
      write_error(out_error, "Open CASCADE could not tessellate every face; status " +
                                 std::to_string(mesh_status));
      return FC_OCCT_INCOMPLETE_FACE_TESSELLATION;
    }

    auto result = std::make_unique<FcOcctMesh>();
    auto &positions = result->positions;
    auto &normals = result->normals;
    auto &indices = result->indices;
    auto &face_shapes = result->face_shapes;
    auto &face_first = result->face_first;
    auto &face_index_count = result->face_index_count;

    // What each face contributed to the packed vertices, kept so an edge's
    // polyline of face-local nodes can be resolved to the same vertices the
    // triangles use. The triangulation and location are held rather than
    // looked up again: BRep_Tool::PolygonOnTriangulation selects a polygon by
    // exactly this pair, and asking a second time risks asking differently.
    struct MeshedFace {
      TopoDS_Face face;
      uint32_t base;
      Handle(Poly_Triangulation) triangulation;
      TopLoc_Location location;
    };
    std::vector<MeshedFace> meshed;

    for (TopExp_Explorer it(record.shape, TopAbs_FACE); it.More(); it.Next()) {
      const TopoDS_Face face = TopoDS::Face(it.Current());
      TopLoc_Location location;
      const Handle(Poly_Triangulation) triangulation =
          BRep_Tool::Triangulation(face, location);
      if (triangulation.IsNull() || triangulation->NbTriangles() == 0) {
        // Omitting this face would return a plausible mesh with a hole in it.
        // There is no honest successful representation of that result.
        write_error(out_error,
                    "Open CASCADE produced no triangles for one of the shape's faces");
        return FC_OCCT_INCOMPLETE_FACE_TESSELLATION;
      }

      const gp_Trsf transform = location.Transformation();
      const TopAbs_Orientation orientation = face.Orientation();
      if (orientation != TopAbs_FORWARD && orientation != TopAbs_REVERSED) {
        write_error(out_error,
                    "a meshed face has neither FORWARD nor REVERSED orientation");
        return FC_OCCT_KERNEL;
      }
      const bool reversed = orientation == TopAbs_REVERSED;
      const int node_count = triangulation->NbNodes();
      const size_t vertex_count = positions.size() / 3;
      const size_t max_index =
          static_cast<size_t>(std::numeric_limits<uint32_t>::max());
      if (node_count < 0 || static_cast<size_t>(node_count) > max_index - vertex_count) {
        write_error(out_error, "the tessellation has more vertices than uint32 can index");
        return FC_OCCT_KERNEL;
      }
      const uint32_t base = static_cast<uint32_t>(positions.size() / 3);

      std::vector<gp_Pnt> nodes;
      nodes.reserve(static_cast<size_t>(node_count));
      for (int i = 1; i <= node_count; ++i) {
        nodes.push_back(triangulation->Node(i).Transformed(transform));
      }

      // Accumulated from the triangles meeting at each node, which is exact
      // for a plane and smooth across a cylinder. The triangulation itself
      // carries no normals on the versions this bridge is built against.
      std::vector<gp_Vec> accumulated(static_cast<size_t>(node_count),
                                      gp_Vec(0.0, 0.0, 0.0));
      const uint32_t first_index = static_cast<uint32_t>(indices.size());

      for (int t = 1; t <= triangulation->NbTriangles(); ++t) {
        if ((t & 1023) == 0 && cancelled(cancel, cancel_context)) {
          return FC_OCCT_CANCELLED;
        }
        int a = 0;
        int b = 0;
        int c = 0;
        triangulation->Triangle(t).Get(a, b, c);
        if (a < 1 || a > node_count || b < 1 || b > node_count || c < 1 ||
            c > node_count) {
          write_error(out_error, "Open CASCADE produced a triangle with an invalid node");
          return FC_OCCT_KERNEL;
        }
        if (indices.size() > max_index - 3) {
          write_error(out_error, "the tessellation has more indices than uint32 can address");
          return FC_OCCT_KERNEL;
        }
        if (reversed) {
          std::swap(b, c);
        }

        const gp_Vec edge1(nodes[a - 1], nodes[b - 1]);
        const gp_Vec edge2(nodes[a - 1], nodes[c - 1]);
        const gp_Vec cross = edge1.Crossed(edge2);
        // The corners as they will be stored, widened back to double: the same
        // arithmetic the STL writer applies to the stored mesh, so a triangle
        // kept here is one it can write.
        const auto stored = [&nodes](int node) {
          const gp_Pnt &point = nodes[static_cast<size_t>(node - 1)];
          return gp_Pnt(static_cast<float>(point.X()), static_cast<float>(point.Y()),
                        static_cast<float>(point.Z()));
        };
        const gp_Vec stored1(stored(a), stored(b));
        const gp_Vec stored2(stored(a), stored(c));
        // Products are compared, not subtracted. On arm64 the compiler fuses
        // the subtraction in gp_Vec::Crossed with one of its products, and a
        // vector crossed with itself then keeps that product's rounding error.
        const bool collapsed = stored1.Y() * stored2.Z() == stored1.Z() * stored2.Y() &&
                               stored1.Z() * stored2.X() == stored1.X() * stored2.Z() &&
                               stored1.X() * stored2.Y() == stored1.Y() * stored2.X();
        // §27C: where a solid closes on an axis — the apex of a cone — Open
        // CASCADE meshes the degenerate edge as several nodes at one point,
        // and the triangles fanning into it have two corners there. Such a
        // triangle covers no surface and has no direction: STL cannot write
        // it, and nothing can light it. It is dropped wherever it occurs, so
        // a shape rebuilt cold and the same shape restored from an archive
        // (which does not know it was revolved) tessellate identically. A
        // mesh that never had one is unchanged. If an entire face collapses,
        // the mesh validator rejects its empty face range before export. The
        // apex nodes need not coincide in double (on macOS they can differ in
        // the last bits and still narrow to one float point), so the test is
        // made on the stored float corners.
        if (collapsed) {
          continue;
        }
        if (cross.SquareMagnitude() > 1.0e-24) {
          accumulated[a - 1] += cross;
          accumulated[b - 1] += cross;
          accumulated[c - 1] += cross;
        }

        indices.push_back(base + static_cast<uint32_t>(a - 1));
        indices.push_back(base + static_cast<uint32_t>(b - 1));
        indices.push_back(base + static_cast<uint32_t>(c - 1));
      }

      for (int i = 0; i < node_count; ++i) {
        const gp_Pnt &point = nodes[static_cast<size_t>(i)];
        positions.push_back(static_cast<float>(point.X()));
        positions.push_back(static_cast<float>(point.Y()));
        positions.push_back(static_cast<float>(point.Z()));

        gp_Vec normal = accumulated[static_cast<size_t>(i)];
        if (normal.SquareMagnitude() > 1.0e-24) {
          normal.Normalize();
        } else {
          // Every triangle at this node was degenerate. Say so with a zero
          // rather than inventing a direction that would light it wrongly.
          normal = gp_Vec(0.0, 0.0, 0.0);
        }
        normals.push_back(static_cast<float>(normal.X()));
        normals.push_back(static_cast<float>(normal.Y()));
        normals.push_back(static_cast<float>(normal.Z()));
      }

      face_shapes.push_back(record.remember(face));
      face_first.push_back(first_index);
      face_index_count.push_back(static_cast<uint32_t>(indices.size()) -
                                 first_index);
      meshed.push_back(MeshedFace{face, base, triangulation, location});
    }

    // Which topological edge draws which segments.
    //
    // The keys of this map are consolidated by IsSame, so the two faces that
    // meet at an edge name one key and not two, and an edge that appears
    // FORWARD in one face and REVERSED in the other is still one edge. That is
    // the same rule ShapeRecord::remember applies, which is what keeps the
    // identifier handed to the caller single as well.
    auto &edge_segments = result->edge_segments;
    auto &edge_shapes = result->edge_shapes;
    auto &edge_first = result->edge_first;
    auto &edge_segment_count = result->edge_segment_count;

    TopTools_IndexedMapOfShape meshed_index;
    for (const MeshedFace &entry : meshed) {
      meshed_index.Add(entry.face);
    }

    TopTools_IndexedDataMapOfShapeListOfShape edge_faces;
    TopExp::MapShapesAndAncestors(record.shape, TopAbs_EDGE, TopAbs_FACE,
                                  edge_faces);

    for (int e = 1; e <= edge_faces.Extent(); ++e) {
      if ((e & 255) == 0 && cancelled(cancel, cancel_context)) {
        return FC_OCCT_CANCELLED;
      }
      const TopoDS_Edge edge = TopoDS::Edge(edge_faces.FindKey(e));

      // The faces this edge lies on, as positions in the packed order. A seam
      // edge names its face twice, once per parametric side, so the sides are
      // collected into a set: one polyline per face, drawn once.
      std::set<size_t> sides;
      const TopTools_ListOfShape &adjacent = edge_faces.FindFromIndex(e);
      for (TopTools_ListOfShape::Iterator fit(adjacent); fit.More();
           fit.Next()) {
        const int found = meshed_index.FindIndex(fit.Value());
        if (found > 0) {
          sides.insert(static_cast<size_t>(found - 1));
        }
      }
      if (sides.empty()) {
        // An edge belonging to no meshed face draws no part of any surface —
        // a free wire in a compound, say. There is nothing to associate.
        continue;
      }

      const size_t first_segment = edge_segments.size() / 2;
      for (const size_t side : sides) {
        const MeshedFace &owner = meshed[side];
        const Handle(Poly_PolygonOnTriangulation) &polyline =
            BRep_Tool::PolygonOnTriangulation(edge, owner.triangulation,
                                              owner.location);
        if (polyline.IsNull()) {
          // Measured to happen on none of the shapes this bridge is built
          // for. If it ever does, the honest answer is that this mesh cannot
          // say where its edges are, not a wireframe with a piece missing.
          write_error(out_error,
                      "Open CASCADE meshed a face without recording where one "
                      "of its edges runs across the triangulation");
          return FC_OCCT_KERNEL;
        }

        const int nodes = polyline->NbNodes();
        const int node_total = owner.triangulation->NbNodes();
        uint32_t previous = 0;
        for (int n = 1; n <= nodes; ++n) {
          const int node = polyline->Nodes().Value(polyline->Nodes().Lower() +
                                                   n - 1);
          if (node < 1 || node > node_total) {
            write_error(out_error,
                        "an edge polyline names a node outside the "
                        "triangulation of the face it lies on");
            return FC_OCCT_KERNEL;
          }
          const uint32_t vertex = owner.base + static_cast<uint32_t>(node - 1);
          if (n > 1) {
            if (edge_segments.size() > std::numeric_limits<size_t>::max() - 2) {
              write_error(out_error, "the tessellation has more edge segments "
                                     "than can be addressed");
              return FC_OCCT_KERNEL;
            }
            edge_segments.push_back(previous);
            edge_segments.push_back(vertex);
          }
          previous = vertex;
        }
      }

      const size_t count = edge_segments.size() / 2 - first_segment;
      if (count == 0) {
        write_error(out_error,
                    "Open CASCADE recorded an edge polyline with no segment in "
                    "it, so that edge is named but nowhere");
        return FC_OCCT_KERNEL;
      }
      const size_t max_u32 =
          static_cast<size_t>(std::numeric_limits<uint32_t>::max());
      if (first_segment > max_u32 || count > max_u32) {
        write_error(out_error,
                    "the tessellation has more edge segments than uint32 can "
                    "count");
        return FC_OCCT_KERNEL;
      }

      edge_shapes.push_back(record.remember(edge));
      edge_first.push_back(static_cast<uint32_t>(first_segment));
      edge_segment_count.push_back(static_cast<uint32_t>(count));
    }

    // Which packed positions are which corner.
    //
    // Read from topology: an edge's run of nodes across a face begins and ends
    // at that edge's two topological ends, so the ends name the nodes. The
    // vertices are consolidated by the same `remember` the faces and edges use,
    // so one corner shared by three faces is one identifier and not three.
    //
    // `Oriented(TopAbs_FORWARD)` is not decoration. The run follows the edge's
    // own sense, not the face's use of it, and measurement on 7.9.3 found that
    // of every edge use that is REVERSED in its face, reading the ends
    // face-relative puts the first node at the wrong end - in all 12 such uses
    // on a plate, all 48 on a filleted plate, and every one of the rest.
    //
    // The location is equally load-bearing: asked without it, both assembly
    // files in the STEP corpus lose every association they have.
    std::map<uint64_t, std::vector<uint32_t>> corner_nodes;
    for (const MeshedFace &owner : meshed) {
      for (TopExp_Explorer et(owner.face, TopAbs_EDGE); et.More(); et.Next()) {
        const TopoDS_Edge edge = TopoDS::Edge(et.Current());
        const Handle(Poly_PolygonOnTriangulation) polyline =
            BRep_Tool::PolygonOnTriangulation(edge, owner.triangulation,
                                              owner.location);
        if (polyline.IsNull()) {
          continue;
        }
        const int nodes = polyline->NbNodes();
        if (nodes < 1) {
          continue;
        }
        TopoDS_Vertex first_vertex, last_vertex;
        TopExp::Vertices(TopoDS::Edge(edge.Oriented(TopAbs_FORWARD)),
                         first_vertex, last_vertex);
        const int node_total = owner.triangulation->NbNodes();
        const std::pair<TopoDS_Vertex, int> ends[2] = {
            {first_vertex, polyline->Nodes().Value(polyline->Nodes().Lower())},
            {last_vertex,
             polyline->Nodes().Value(polyline->Nodes().Lower() + nodes - 1)}};
        for (const auto &end : ends) {
          if (end.first.IsNull()) {
            continue;
          }
          if (end.second < 1 || end.second > node_total) {
            write_error(out_error,
                        "an edge polyline names a node outside the "
                        "triangulation of the face it lies on");
            return FC_OCCT_KERNEL;
          }
          const uint32_t at =
              owner.base + static_cast<uint32_t>(end.second - 1);
          std::vector<uint32_t> &into = corner_nodes[record.remember(end.first)];
          if (std::find(into.begin(), into.end(), at) == into.end()) {
            into.push_back(at);
          }
        }
      }
    }

    auto &corner_occurrences = result->vertex_occurrences;
    auto &corner_shapes = result->vertex_shapes;
    auto &corner_first = result->vertex_first;
    auto &corner_count = result->vertex_occurrence_count;
    for (const auto &entry : corner_nodes) {
      if (entry.second.empty()) {
        continue;
      }
      const size_t first = corner_occurrences.size();
      if (first > static_cast<size_t>(std::numeric_limits<uint32_t>::max()) ||
          entry.second.size() >
              static_cast<size_t>(std::numeric_limits<uint32_t>::max())) {
        write_error(out_error, "the tessellation has more vertex occurrences "
                               "than uint32 can count");
        return FC_OCCT_KERNEL;
      }
      corner_occurrences.insert(corner_occurrences.end(), entry.second.begin(),
                                entry.second.end());
      corner_shapes.push_back(entry.first);
      corner_first.push_back(static_cast<uint32_t>(first));
      corner_count.push_back(static_cast<uint32_t>(entry.second.size()));
    }

    *out_mesh = result.release();
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_encode_shape_named(FcOcctSession *session, uint64_t shape,
                                        const uint64_t *sub_shapes,
                                        size_t sub_shape_count,
                                        uint32_t *out_slots,
                                        FcOcctBytes **out_bytes,
                                        FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (out_bytes != nullptr) {
      *out_bytes = nullptr;
    }
    if (session == nullptr || out_bytes == nullptr ||
        (sub_shape_count > 0 && (sub_shapes == nullptr || out_slots == nullptr))) {
      write_error(out_error,
                  "fc_occt_encode_shape_named was given a null argument");
      return FC_OCCT_INVALID_INPUT;
    }
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) {
      write_error(out_error, "shape " + std::to_string(shape) +
                                 " was released or never existed");
      return FC_OCCT_UNKNOWN_HANDLE;
    }

    // Build one membership index of the shape's current sub-shapes so each
    // requested sub-shape is verified in O(1) by IsSame identity rather than
    // scanning the whole shape per entry.
    TopTools_IndexedMapOfShape owned;
    if (sub_shape_count > 0) {
      TopExp::MapShapes(found->second.shape, owned);
    }

    // The archive is written down deliberately rather than discovered: the
    // shape, then each requested sub-shape, in the order asked for.
    BRep_Builder builder;
    TopoDS_Compound archive;
    builder.MakeCompound(archive);
    builder.Add(archive, found->second.shape);

    for (size_t i = 0; i < sub_shape_count; ++i) {
      const uint64_t sub_id = sub_shapes[i];
      if (sub_id >= found->second.sub_shapes.size()) {
        write_error(out_error, "sub-shape " + std::to_string(sub_id) +
                                   " does not belong to shape " +
                                   std::to_string(shape));
        return FC_OCCT_UNKNOWN_HANDLE;
      }
      const TopoDS_Shape &sub_shape = found->second.sub_shapes[sub_id];

      // A stale identifier could name a sub-shape of some earlier result. An
      // archive whose entries are not part of the shape it archives would
      // hand back faces of the wrong solid.
      if (sub_shape.IsNull() || !owned.Contains(sub_shape)) {
        write_error(out_error, "sub-shape " + std::to_string(sub_id) +
                                   " is not part of the shape being archived");
        return FC_OCCT_INVALID_INPUT;
      }

      builder.Add(archive, sub_shape);
      out_slots[i] = static_cast<uint32_t>(i + 1);
    }

    std::ostringstream buffer(std::ios::out | std::ios::binary);
    ++session->pass_counts.bintools_writes;
    BinTools::Write(archive, buffer, false, false,
                    BinTools_FormatVersion_CURRENT);
    if (!buffer.good()) {
      write_error(out_error, "Open CASCADE failed to serialise the archive");
      return FC_OCCT_KERNEL;
    }
    const std::string encoded = buffer.str();
    auto result = std::make_unique<FcOcctBytes>();
    result->data.resize(encoded.size());
    if (!encoded.empty()) {
      std::memcpy(result->data.data(), encoded.data(), encoded.size());
    }
    *out_bytes = result.release();
    return FC_OCCT_OK;
  });
}

FcOcctStatus fc_occt_decode_shape_named(FcOcctSession *session,
                                        const uint8_t *bytes, size_t length,
                                        const uint32_t *slots,
                                        size_t slot_count, uint64_t *out_shape,
                                        uint64_t *out_sub_shapes,
                                        int32_t *out_sub_kinds,
                                        FcOcctError *out_error) noexcept {
  return guarded(out_error, [&]() -> FcOcctStatus {
    if (session == nullptr || bytes == nullptr || out_shape == nullptr ||
        (slot_count > 0 && (slots == nullptr || out_sub_shapes == nullptr ||
                            out_sub_kinds == nullptr))) {
      write_error(out_error,
                  "fc_occt_decode_shape_named was given a null argument");
      return FC_OCCT_INVALID_INPUT;
    }
    if (length == 0) {
      write_error(out_error, "a cached archive cannot be empty");
      return FC_OCCT_INVALID_INPUT;
    }

    std::istringstream buffer(
        std::string(reinterpret_cast<const char *>(bytes), length),
        std::ios::in | std::ios::binary);

    TopoDS_Shape restored;
    BinTools::Read(restored, buffer);
    if (restored.IsNull() || restored.ShapeType() != TopAbs_COMPOUND) {
      write_error(out_error,
                  "the cached bytes are not an archive written by this bridge");
      return FC_OCCT_KERNEL;
    }
    if (buffer.peek() != std::char_traits<char>::eof()) {
      write_error(out_error,
                  "the cached archive has trailing bytes after its B-Rep");
      return FC_OCCT_INVALID_INPUT;
    }

    std::vector<TopoDS_Shape> entries;
    for (TopoDS_Iterator it(restored); it.More(); it.Next()) {
      entries.push_back(it.Value());
    }
    if (entries.empty()) {
      write_error(out_error, "the archive holds no shape");
      return FC_OCCT_KERNEL;
    }

    ShapeRecord record;
    record.replace_shape(entries[0]);
    // Still decoded: an archive carries the sub-shapes that were named, not
    // the history of the operation that made them.
    record.decoded = true;

    // Every entry after the root must be a sub-shape of that root, even if the
    // caller's table does not request it. A valid archive written above has no
    // unrelated padding entries, so accepting one would make the decoder a
    // parser for a looser and undocumented format. Keep the root's own
    // occurrence rather than the separately archived copy so orientation also
    // comes from the restored shape.
    TopTools_IndexedMapOfShape members;
    TopExp::MapShapes(record.shape, members);
    std::vector<TopoDS_Shape> canonical(entries.size());
    canonical[0] = record.shape;
    for (size_t entry = 1; entry < entries.size(); ++entry) {
      const TopoDS_Shape &sub_shape = entries[entry];
      // Faces, edges and vertices: an extrusion names all three, and an
      // archive that could carry only some of them would drop the rest
      // silently on the way back. Nothing else, because nothing else has a
      // name to restore, and a kind this list does not mention has no
      // FcOcctSubShapeKind to be reported as.
      const TopAbs_ShapeEnum kind = sub_shape.ShapeType();
      if (kind != TopAbs_FACE && kind != TopAbs_EDGE && kind != TopAbs_VERTEX) {
        write_error(out_error, "archive entry " + std::to_string(entry) +
                                   " is not a face, an edge or a vertex");
        return FC_OCCT_INVALID_INPUT;
      }

      const int member = members.FindIndex(sub_shape);
      if (member) canonical[entry] = members(member);
      if (!member) {
        write_error(out_error, "archive entry " + std::to_string(entry) +
                                   " is not part of the archived shape");
        return FC_OCCT_INVALID_INPUT;
      }
    }

    std::vector<uint64_t> resolved(slot_count, 0);
    // Filled with a value no FcOcctSubShapeKind uses, so a slot this loop
    // somehow failed to answer for cannot leave as a plausible face.
    std::vector<int32_t> kinds(slot_count, -1);
    for (size_t i = 0; i < slot_count; ++i) {
      const uint32_t slot = slots[i];
      if (slot == 0) {
        write_error(out_error,
                    "slot 0 is the archived shape itself, not a sub-shape");
        return FC_OCCT_INVALID_INPUT;
      }
      if (static_cast<size_t>(slot) >= entries.size()) {
        write_error(out_error, "slot " + std::to_string(slot) +
                                   " is outside an archive of " +
                                   std::to_string(entries.size() - 1) +
                                   " sub-shapes");
        return FC_OCCT_INVALID_INPUT;
      }
      resolved[i] = record.remember(canonical[slot]);
      // What it actually is, taken from the restored shape rather than
      // assumed: an archive carries faces, edges and vertices alike, and a
      // caller told the wrong kind would hand a vertex back under a face's
      // name. Written out per kind rather than as "edge or else", which is how
      // a third kind becomes silently the first.
      switch (canonical[slot].ShapeType()) {
      case TopAbs_FACE:
        kinds[i] = FC_OCCT_SUB_SHAPE_FACE;
        break;
      case TopAbs_EDGE:
        kinds[i] = FC_OCCT_SUB_SHAPE_EDGE;
        break;
      case TopAbs_VERTEX:
        kinds[i] = FC_OCCT_SUB_SHAPE_VERTEX;
        break;
      default:
        // Unreachable: the loop above refused every other kind before any
        // shape was registered. Refused again rather than defaulted, because a
        // default here is exactly the wrong name being handed back.
        write_error(out_error, "slot " + std::to_string(slot) +
                                   " restored something that is not a face, an "
                                   "edge or a vertex");
        return FC_OCCT_INVALID_INPUT;
      }
    }

    const uint64_t id = session->next_shape++;
    session->shapes.emplace(id, std::move(record));
    *out_shape = id;
    for (size_t i = 0; i < slot_count; ++i) {
      out_sub_shapes[i] = resolved[i];
      out_sub_kinds[i] = kinds[i];
    }
    return FC_OCCT_OK;
  });
}

void fc_occt_release_shape(FcOcctSession *session, uint64_t shape) noexcept {
  if (session != nullptr) {
    session->shapes.erase(shape);
  }
}

#ifdef FCAD_MEMORY_STRESS
size_t fc_occt_process_shape_count() noexcept {
  return ferritecad::live_records.load(std::memory_order_relaxed);
}
#endif

size_t fc_occt_live_shape_count(const FcOcctSession *session) noexcept {
  return session == nullptr ? 0 : session->shapes.size();
}

} // extern "C"
