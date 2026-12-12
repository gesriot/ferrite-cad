// SPDX-License-Identifier: MIT
#include "../src/shape_session.hpp"
#include <BRepAdaptor_Surface.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakePolygon.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BinTools.hxx>
#include <gp_Pln.hxx>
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
