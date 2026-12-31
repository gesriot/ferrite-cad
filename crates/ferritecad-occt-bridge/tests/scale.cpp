// SPDX-License-Identifier: MIT
#include "../src/shape_session.hpp"
#include "ferritecad_scale.h"
#include <BRepAdaptor_Surface.hxx>
#include <BRepBndLib.hxx>
#include <BRepGProp.hxx>
#include <BRepPrimAPI_MakeBox.hxx>
#include <BRepPrimAPI_MakeCylinder.hxx>
#include <Bnd_Box.hxx>
#include <GProp_GProps.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <array>
#include <cmath>
#include <fstream>
#include <memory>
#include <iostream>
#include <random>
#include <stdexcept>

namespace {
using XYZ = std::array<double, 3>;
void close(double actual, double expected) {
  if (std::abs(actual - expected) > 1.e-7 * std::max(std::abs(expected), 1.))
    throw std::runtime_error("Incorrect scaled dimension or volume");
}

uint64_t scale(FcOcctSession &session, uint64_t target, XYZ factors, XYZ center) {
  double rows[12] = {};
  for (int i = 0; i < 3; ++i) {
    rows[5 * i] = factors[i];
    rows[4 * i + 3] = (1. - factors[i]) * center[i];
  }
  uint64_t result = 0;
  FcOcctError error = {};
  if (fc_occt_scale(&session, target, rows, &result, &error) != FC_OCCT_OK)
    throw std::runtime_error(error.message);
  const auto &source = session.shapes.at(target);
  const auto &output = session.shapes.at(result);
  if (source.sub_shapes.size() * 6 != output.naming_history.size())
    throw std::runtime_error("Missing source history");
  return result;
}

void exchange(FcOcctSession &session, uint64_t id, const char *path) {
  const FcOcctStepProduct product{"", 0., id, "Scale", "Scale", SIZE_MAX,
      {1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.}, {-1., 0., 0.}};
  FcOcctError error{};
  FcOcctBytes *bytes = nullptr;
  if (fc_occt_write_step(&session, &product, 1, nullptr, 0, "mm",
      "2026-01-01T00:00:00Z", "FerriteCAD", &bytes, &error) != FC_OCCT_OK)
    throw std::runtime_error(error.message);
  const std::unique_ptr<FcOcctBytes> output(bytes);
  if (bytes->data.empty()) throw std::runtime_error("Empty STEP");
  if (path) {
    std::ofstream file(path, std::ios::binary);
    file.write(reinterpret_cast<const char *>(bytes->data.data()), bytes->data.size());
    if (!file) throw std::runtime_error("Could not save STEP");
  }
  FcOcctSession reopened{};
  FcOcctBytes *report = nullptr;
  if (fc_occt_import_step(&reopened, bytes->data.data(), bytes->data.size(),
                          &report, &error) != FC_OCCT_OK)
    throw std::runtime_error(error.message);
  const std::unique_ptr<FcOcctBytes> input(report);
  if (reopened.shapes.empty()) throw std::runtime_error("No shape after STEP import");
  GProp_GProps mass;
  BRepGProp::VolumeProperties(reopened.shapes.begin()->second.shape, mass);
  close(mass.Mass(), std::acos(-1.) * 64. * 20.);

  FcOcctDrawingPart part{id, {}};
  std::copy_n(product.placement, 12, part.rows);
  uint8_t omitted = 0;
  const int32_t views[] = {0, 1, 2};
  std::array<int, 3> lines{};
  auto emit = [](void *data, size_t view, int32_t, double, double, double, double) {
    if (view < 3) ++static_cast<int *>(data)[view];
  };
  if (fc_occt_drawing(&session, &part, 1, &omitted, views, 3, 1., 1,
      [](void *, double) {}, emit, lines.data(), nullptr, nullptr, &error) != FC_OCCT_OK)
    throw std::runtime_error(error.message);
  if (omitted || !lines[0] || !lines[1] || !lines[2])
    throw std::runtime_error("Empty view in drawing");
  std::cout << bytes->data.size() << " STEP bytes, drawing segments "
            << lines[0] << ", " << lines[1] << ", " << lines[2] << '\n';
}

void verify(const TopoDS_Shape &shape, XYZ k) {
  GProp_GProps props;
  BRepGProp::VolumeProperties(shape, props, 1.e-10);
  close(props.Mass(), 6000. * k[0] * k[1] * k[2]);
  Bnd_Box bounds;
  BRepBndLib::AddOptimal(shape, bounds, false, false);
  const auto lo = bounds.CornerMin(), hi = bounds.CornerMax();
  for (int i = 0; i < 3; ++i) {
    close(hi.Coord(i + 1) - lo.Coord(i + 1), 10. * (i + 1) * k[i]);
    close(props.CentreOfMass().Coord(i + 1), 5. * (i + 1));
  }
}
}

int main(int argc, char **argv) {
  try {
    std::mt19937 random(6142);
    std::uniform_real_distribution<double> factor(0.25, 4.);
    const XYZ center = {5., 10., 15.};
    for (int i = 0; i < 200; ++i) {
      FcOcctSession session{};
      session.shapes[0].replace_shape(BRepPrimAPI_MakeBox(10., 20., 30.).Shape());
      const double x = factor(random);
      const XYZ k = {x, i % 2 ? x : factor(random), i % 2 ? x : factor(random)};
      auto a = scale(session, 0, k, center);
      verify(session.shapes.at(a).shape, k);
      auto b = scale(session, a, {1./k[0], 1./k[1], 1./k[2]}, center);
      verify(session.shapes.at(b).shape, {1., 1., 1.});
    }
    FcOcctSession session{};
    session.shapes[0].replace_shape(BRepPrimAPI_MakeCylinder(4., 10.).Shape());
    const auto cylinder = scale(session, 0, {2., 2., 2.}, {0., 0., 0.});
    int planes = 0, cylinders = 0;
    for (TopExp_Explorer faces(session.shapes.at(cylinder).shape, TopAbs_FACE);
         faces.More(); faces.Next()) {
      BRepAdaptor_Surface surface(TopoDS::Face(faces.Current()));
      planes += surface.GetType() == GeomAbs_Plane;
      cylinders += surface.GetType() == GeomAbs_Cylinder;
    }
    if (planes != 2 || cylinders != 1) throw std::runtime_error("Lost analytic surfaces");
    exchange(session, cylinder, argc > 1 ? argv[1] : nullptr);
    scale(session, 0, {1., 1.5, 2.}, {0., 0., 0.});
    std::cout << "200 scale and inverse pairs, analytic cylinder and unequal factors passed\n";
    return 0;
  } catch (const std::exception &failure) {
    std::cerr << failure.what() << '\n';
    return 1;
  }
}
