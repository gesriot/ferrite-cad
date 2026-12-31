// SPDX-License-Identifier: MIT
#include "../src/face_plane.hpp"
#include "../src/pcurve_knots.hpp"
#include "../src/shape_session.hpp"
#include <BRepAdaptor_Surface.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakePolygon.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BRep_Builder.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <Geom2d_Curve.hxx>
#include <BinTools.hxx>
#include <Geom_Plane.hxx>
#include <Precision.hxx>
#include <Poly_Triangulation.hxx>
#include <TopoDS_Compound.hxx>
#include <cstring>
#include <gp_Pln.hxx>
#include <gp_Vec2d.hxx>
#include <memory>
#include <sstream>
#include <BRepGProp.hxx>
#include <BRep_Tool.hxx>
#include <GProp_GProps.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>

namespace {
thread_local size_t input_integrals;

double count_input(const TopoDS_Shape &shape) {
  ++input_integrals;
  GProp_GProps properties;
  BRepGProp::VolumeProperties(shape, properties);
  return properties.Mass();
}
}

// These observers are linked only by native tests. Count live uses before
// entering an archive writer, which would otherwise mask late preparation.
extern "C" int fc_test_planar_uses(const FcOcctSession *session, uint64_t id,
                                    size_t *stored, size_t *total) noexcept {
  try {
    const auto &shape = session->shapes.at(id).shape;
    *stored = *total = 0;
    for (TopExp_Explorer f(shape, TopAbs_FACE); f.More(); f.Next()) {
      const auto face = TopoDS::Face(f.Current());
      if (BRepAdaptor_Surface(face).GetType() != GeomAbs_Plane) continue;
      for (TopExp_Explorer e(face, TopAbs_EDGE); e.More(); e.Next()) {
        bool present = false;
        double first, last;
        if (BRep_Tool::CurveOnSurface(TopoDS::Edge(e.Current()), face, first, last,
                                      &present).IsNull()) return -1;
        *stored += present;
        ++*total;
      }
    }
    return 0;
  } catch (...) {
    return -1;
  }
}

// A repeated triangle leaves three links missing their usual neighbours
// without changing OCCT's success flag, array lengths or node indices.
extern "C" void fc_test_break_rim(FcOcctSession *session) noexcept {
  session->after_batch_mesh = [](const TopoDS_Shape &shape) {
    for (TopExp_Explorer f(shape, TopAbs_FACE); f.More(); f.Next()) {
      const auto &face = TopoDS::Face(f.Current());
      if (BRepAdaptor_Surface(face).GetType() != GeomAbs_Plane) continue;
      TopLoc_Location location;
      const auto &mesh = BRep_Tool::Triangulation(face, location);
      if (mesh.IsNull() || mesh->NbTriangles() < 3) continue;
      mesh->SetTriangle(1, mesh->Triangle(2));
      return;
    }
  };
}

extern "C" int fc_test_parallel_boolean(int tools) noexcept {
  return ferritecad::parallel_boolean(tools);
}

extern "C" void fc_test_set_booleans_serial(FcOcctSession *session, int serial) noexcept {
  session->force_serial_booleans = serial != 0;
}

extern "C" size_t fc_test_parallel_booleans(const FcOcctSession *session) noexcept {
  return session->pass_counts.parallel_booleans;
}

// Break agreement between an edge and its pcurves without breaking connectivity.
// A topology-only check must still succeed for this to isolate GeomControls.
extern "C" int fc_test_shift_edge_curve(FcOcctSession *session, uint64_t id) noexcept {
  try {
    auto &record = session->shapes.at(id);
    TopExp_Explorer faces(record.shape, TopAbs_FACE);
    const auto face = TopoDS::Face(faces.Current());
    TopExp_Explorer edges(face, TopAbs_EDGE);
    const auto edge = TopoDS::Edge(edges.Current());
    double first, last;
    const auto curve = BRep_Tool::CurveOnSurface(edge, face, first, last);
    auto shifted = Handle(Geom2d_Curve)::DownCast(curve->Translated(gp_Vec2d(1, 2)));
    BRep_Builder().UpdateEdge(edge, shifted, face, BRep_Tool::Tolerance(edge));
    record.properties.reset();
    return BRepCheck_Analyzer(record.shape, Standard_False, Standard_True).IsValid();
  } catch (...) {
    return -1;
  }
}

extern "C" void fc_test_count_input_integrals(FcOcctSession *session) noexcept {
  input_integrals = 0;
  session->input_integral = count_input;
}

extern "C" size_t fc_test_input_integrals() noexcept { return input_integrals; }

extern "C" int fc_test_replace_shape(FcOcctSession *session, uint64_t id,
                                      uint64_t replacement) noexcept {
  try {
    auto &record = session->shapes.at(id);
    record.replace_shape(session->shapes.at(replacement).shape);
    return 0;
  } catch (...) {
    return -1;
  }
}

// Restore a prism with implicit planar representations, as can arrive from a
// native B-Rep archive. A derived result shares its TShapes until detached.
extern "C" uint64_t fc_test_restore_unprepared_prism(FcOcctSession *session) noexcept {
  try {
    BRepBuilderAPI_MakePolygon polygon(gp_Pnt(0, 0, 0), gp_Pnt(10, 0, 0),
                                       gp_Pnt(10, 5, 0), gp_Pnt(0, 5, 0), true);
    const auto face = BRepBuilderAPI_MakeFace(gp_Pln(gp::XOY()), polygon.Wire()).Face();
    const auto prism = BRepPrimAPI_MakePrism(face, gp_Vec(0, 0, 5)).Shape();
    std::ostringstream stream(std::ios::out | std::ios::binary);
    BinTools::Write(prism, stream, false, false, BinTools_FormatVersion_CURRENT);
    const auto bytes = stream.str();
    uint64_t result = 0;
    FcOcctError error{};
    const auto status = fc_occt_decode_shape(session,
        reinterpret_cast<const uint8_t *>(bytes.data()), bytes.size(), &result, &error);
    return status == FC_OCCT_OK ? result : 0;
  } catch (...) {
    return 0;
  }
}

extern "C" int fc_test_placed_parts(const FcOcctSession *session, uint64_t assembly,
                                     uint64_t part) noexcept {
  try {
    TopExp_Explorer member(session->shapes.at(part).shape, TopAbs_SOLID);
    if (!member.More()) return -1;
    int count = 0;
    for (TopExp_Explorer it(session->shapes.at(assembly).shape, TopAbs_SOLID);
         it.More(); it.Next()) {
      if (it.Current().IsPartner(member.Current())) ++count;
    }
    return count;
  } catch (...) {
    return -1;
  }
}

extern "C" void fc_test_reset_pass_counts(FcOcctSession *session) noexcept {
  if (session != nullptr) {
    session->pass_counts = ferritecad::PassCounts{};
  }
}

extern "C" void fc_test_pass_counts(const FcOcctSession *session,
                                    size_t *mesh_performs,
                                    size_t *mesh_in_parallel,
                                    size_t *bintools_writes,
                                    size_t *step_transfers) noexcept {
  const ferritecad::PassCounts counts =
      session == nullptr ? ferritecad::PassCounts{} : session->pass_counts;
  if (mesh_performs != nullptr) *mesh_performs = counts.mesh_performs;
  if (mesh_in_parallel != nullptr) *mesh_in_parallel = counts.mesh_in_parallel;
  if (bintools_writes != nullptr) *bintools_writes = counts.bintools_writes;
  if (step_transfers != nullptr) *step_transfers = counts.step_transfers;
}

extern "C" void fc_test_set_mesh_serial(FcOcctSession *session,
                                        int32_t serial) noexcept {
  if (session != nullptr) {
    session->force_serial_mesh = serial != 0;
  }
}

extern "C" int64_t fc_test_live_buffers() noexcept {
  return ferritecad::thread_live_buffers;
}

// Registers a face that Open CASCADE cannot tessellate completely: either an
// unbounded planar face with no triangles (open_wire == 0) or a planar face
// bounded by an open single-edge wire (open_wire != 0, IMeshData_OpenWire).
extern "C" int32_t fc_test_has_triangulation(const FcOcctSession *session,
                                             uint64_t id) noexcept {
  try {
    if (session == nullptr) return -1;
    const auto &shape = session->shapes.at(id).shape;
    for (TopExp_Explorer f(shape, TopAbs_FACE); f.More(); f.Next()) {
      TopLoc_Location loc;
      if (!BRep_Tool::Triangulation(TopoDS::Face(f.Current()), loc).IsNull()) {
        return 1;
      }
    }
    return 0;
  } catch (...) {
    return -1;
  }
}

extern "C" uint64_t fc_test_unmeshable_face(FcOcctSession *session,
                                            int32_t open_wire) noexcept {
  try {
    if (session == nullptr) return 0;
    BRep_Builder builder;
    TopoDS_Face face;
    Handle(Geom_Plane) plane = new Geom_Plane(gp::XOY());
    builder.MakeFace(face, plane, Precision::Confusion());
    if (open_wire != 0) {
      const TopoDS_Edge edge =
          BRepBuilderAPI_MakeEdge(gp_Pnt(0, 0, 0), gp_Pnt(10, 0, 0)).Edge();
      const TopoDS_Wire wire = BRepBuilderAPI_MakeWire(edge).Wire();
      builder.Add(face, wire);
    }
    ferritecad::ShapeRecord record;
    record.replace_shape(face);
    record.decoded = true;
    const uint64_t id = session->next_shape++;
    session->shapes.emplace(id, std::move(record));
    return id;
  } catch (...) {
    return 0;
  }
}

// Legacy reference encoders kept strictly in tests to check byte-for-byte
// identity against the single-pass bridge on every CI platform.
extern "C" FcOcctStatus fc_test_legacy_encode_shape(
    FcOcctSession *session, uint64_t shape, FcOcctBytes **out_bytes) noexcept {
  try {
    if (out_bytes != nullptr) *out_bytes = nullptr;
    if (session == nullptr || out_bytes == nullptr) return FC_OCCT_INVALID_INPUT;
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;

    std::ostringstream measure(std::ios::out | std::ios::binary);
    BinTools::Write(found->second.shape, measure, false, false,
                    BinTools_FormatVersion_CURRENT);
    if (!measure.good()) return FC_OCCT_KERNEL;
    const size_t measured = measure.str().size();

    std::ostringstream fill(std::ios::out | std::ios::binary);
    BinTools::Write(found->second.shape, fill, false, false,
                    BinTools_FormatVersion_CURRENT);
    if (!fill.good()) return FC_OCCT_KERNEL;
    const std::string encoded = fill.str();
    if (encoded.size() != measured) return FC_OCCT_KERNEL;

    auto result = std::make_unique<FcOcctBytes>();
    result->data.resize(encoded.size());
    if (!encoded.empty()) {
      std::memcpy(result->data.data(), encoded.data(), encoded.size());
    }
    *out_bytes = result.release();
    return FC_OCCT_OK;
  } catch (...) {
    return FC_OCCT_KERNEL;
  }
}

extern "C" FcOcctStatus fc_test_legacy_encode_shape_named(
    FcOcctSession *session, uint64_t shape, const uint64_t *sub_shapes,
    size_t sub_shape_count, uint32_t *out_slots,
    FcOcctBytes **out_bytes) noexcept {
  try {
    if (out_bytes != nullptr) *out_bytes = nullptr;
    if (session == nullptr || out_bytes == nullptr ||
        (sub_shape_count > 0 && (sub_shapes == nullptr || out_slots == nullptr))) {
      return FC_OCCT_INVALID_INPUT;
    }
    const auto found = session->shapes.find(shape);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;

    const auto encode_once = [&]() -> std::pair<FcOcctStatus, std::string> {
      BRep_Builder builder;
      TopoDS_Compound archive;
      builder.MakeCompound(archive);
      builder.Add(archive, found->second.shape);
      for (size_t i = 0; i < sub_shape_count; ++i) {
        const uint64_t sub_id = sub_shapes[i];
        if (sub_id >= found->second.sub_shapes.size()) {
          return {FC_OCCT_UNKNOWN_HANDLE, {}};
        }
        const TopoDS_Shape &sub_shape = found->second.sub_shapes[sub_id];
        bool contained = false;
        for (TopExp_Explorer it(found->second.shape, sub_shape.ShapeType());
             it.More(); it.Next()) {
          if (it.Current().IsSame(sub_shape)) {
            contained = true;
            break;
          }
        }
        if (!contained) return {FC_OCCT_INVALID_INPUT, {}};
        builder.Add(archive, sub_shape);
        out_slots[i] = static_cast<uint32_t>(i + 1);
      }
      std::ostringstream buffer(std::ios::out | std::ios::binary);
      BinTools::Write(archive, buffer, false, false,
                      BinTools_FormatVersion_CURRENT);
      if (!buffer.good()) return {FC_OCCT_KERNEL, {}};
      return {FC_OCCT_OK, buffer.str()};
    };

    const auto first = encode_once();
    if (first.first != FC_OCCT_OK) return first.first;
    const auto second = encode_once();
    if (second.first != FC_OCCT_OK) return second.first;
    if (second.second.size() != first.second.size()) return FC_OCCT_KERNEL;

    auto result = std::make_unique<FcOcctBytes>();
    result->data.resize(second.second.size());
    if (!second.second.empty()) {
      std::memcpy(result->data.data(), second.second.data(),
                  second.second.size());
    }
    *out_bytes = result.release();
    return FC_OCCT_OK;
  } catch (...) {
    return FC_OCCT_KERNEL;
  }
}

extern "C" int fc_test_closed_wall_offset(int shells, int outward,
                                           double original, double offset) noexcept {
  return ferritecad::closed_wall_offset(shells, outward, original, offset);
}

// Observe the actual oriented solid before tessellation or serialization.
extern "C" int fc_test_shell_boundary(const FcOcctSession *session, uint64_t id,
                                     const double *point, int *inside) noexcept {
  try {
    const auto &shape = session->shapes.at(id).shape;
    TopExp_Explorer solid(shape, TopAbs_SOLID);
    if (!solid.More()) return -1;
    BRepClass3d_SolidClassifier classifier(solid.Current(),
        gp_Pnt(point[0], point[1], point[2]), Precision::Confusion());
    *inside = classifier.State() == TopAbs_IN ? 1 : classifier.State() == TopAbs_OUT ? 0 : -1;
    int count = 0;
    for (TopExp_Explorer shell(solid.Current(), TopAbs_SHELL); shell.More(); shell.Next()) ++count;
    solid.Next();
    return solid.More() ? -1 : count;
  } catch (...) {
    return -1;
  }
}

// A flat boundary conceals a single lifted interior pole.
extern "C" int fc_test_planar_patch(double lift) noexcept {
  try {
    NCollection_Array2<gp_Pnt> poles(1, 3, 1, 3);
    for (int i = 1; i <= 3; ++i)
      for (int j = 1; j <= 3; ++j)
        poles(i, j) = gp_Pnt(i, j, i == 2 && j == 2 ? lift : 0.);
    Handle(Geom_BezierSurface) surface = new Geom_BezierSurface(poles);
    const auto face = BRepBuilderAPI_MakeFace(surface, Precision::Confusion()).Face();
    return ferritecad::face_plane(BRepAdaptor_Surface(face)) ? 1 : 0;
  } catch (...) {
    return -1;
  }
}

// A cubic with a real break at 0.9 and eighteen knots that change nothing.
extern "C" int fc_test_split_pcurve(int trimmed, double *at) noexcept {
  try {
    NCollection_Array1<gp_Pnt2d> poles(1, 5);
    const double y[] = {0., 2., -1., 3., 0.};
    for (int i = 1; i <= 5; ++i) poles(i) = gp_Pnt2d(i, y[i - 1]);
    NCollection_Array1<double> values(1, 3);
    NCollection_Array1<int> counts(1, 3);
    values(1) = 0., values(2) = 0.9, values(3) = 1.;
    counts(1) = 4, counts(2) = 1, counts(3) = 4;
    Handle(Geom2d_BSplineCurve) spline = new Geom2d_BSplineCurve(poles, values, counts, 3);
    for (int i = 1; i < 20; ++i)
      if (i != 18) spline->InsertKnot(i / 20.);
    Handle(Geom2d_Curve) curve = spline;
    if (trimmed) curve = new Geom2d_TrimmedCurve(spline, 0., 1.);
    Handle(ferritecad::SplitPcurve) split = new ferritecad::SplitPcurve;
    split->Init(curve, 0., 1.);
    split->Compute();
    const auto &found = split->SplitValues();
    *at = found->Length() > 1 ? found->Value(2) : 0.;
    return found->Length();
  } catch (...) {
    return -1;
  }
}
