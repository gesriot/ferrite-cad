// SPDX-License-Identifier: MIT
#include "ferritecad_scale.h"
#include "shape_session.hpp"

#include <BRepBuilderAPI_GTransform.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <Standard_Failure.hxx>
#include <TopExp.hxx>
#include <gp_GTrsf.hxx>
#include <gp_Trsf.hxx>
#include <cstdio>
#include <stdexcept>

namespace {
using ferritecad::ShapeRecord;

void inventory(ShapeRecord &record) {
  if (record.inventory_complete) return;
  for (const auto kind : {TopAbs_FACE, TopAbs_EDGE, TopAbs_VERTEX}) {
    decltype(record.sub_shape_ids) shapes;
    TopExp::MapShapes(record.shape, kind, shapes);
    for (int i = 1; i <= shapes.Extent(); ++i) record.remember(shapes(i));
  }
  record.inventory_complete = true;
}

template <typename Operation>
void publish(Operation &op, ShapeRecord &source, uint64_t target, ShapeRecord &result) {
  if (!op.IsDone()) throw std::runtime_error("Failed to scale this body.");
  result.replace_shape(op.Shape());
  inventory(source);
  inventory(result);
  for (size_t i = 0; i < source.sub_shapes.size(); ++i) {
    const auto &sub = source.sub_shapes[i];
    const uint64_t kind = sub.ShapeType() == TopAbs_FACE ? 0 : sub.ShapeType() == TopAbs_EDGE ? 1 : 2;
    const auto transformed = op.ModifiedShape(sub);
    if (transformed.IsNull() || !result.sub_shape_ids.Contains(transformed))
      throw std::runtime_error("Scale lost a named element of the source body.");
    result.naming_history.insert(result.naming_history.end(),
                                 {target, i, kind, 0, result.remember(transformed), kind});
  }
}
}

FcOcctStatus fc_occt_scale(FcOcctSession *session, uint64_t target,
    const double *m, uint64_t *out_shape, FcOcctError *error) noexcept {
  auto message = [error](const char *text) {
    if (error) std::snprintf(error->message, sizeof(error->message), "%s",
                             text ? text : "Cannot scale this body.");
  };
  try {
    if (!session || !m || !out_shape) return FC_OCCT_INVALID_INPUT;
    for (size_t i = 0; i < 12; ++i) {
      if (!std::isfinite(m[i]) || (i % 4 != 3 && (i % 5 == 0 ? m[i] <= 0. : m[i] != 0.))) {
        message("Scale needs positive factors and a finite centre.");
        return FC_OCCT_INVALID_INPUT;
      }
    }
    const auto found = session->shapes.find(target);
    if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
    auto &source = found->second;
    ShapeRecord result;
    const gp_XYZ translation(m[3], m[7], m[11]);
    if (m[0] == m[5] && m[5] == m[10]) {
      // A similarity preserves analytic planes and cylinders.
      gp_Trsf motion;
      motion.SetScale(gp_Pnt(0., 0., 0.), m[0]);
      motion.SetTranslationPart(gp_Vec(translation));
      BRepBuilderAPI_Transform op(source.shape, motion, true);
      publish(op, source, target, result);
    } else {
      const gp_Mat factors(m[0], 0., 0., 0., m[5], 0., 0., 0., m[10]);
      const gp_GTrsf motion(factors, translation);
      BRepBuilderAPI_GTransform op(source.shape, motion, true);
      publish(op, source, target, result);
    }
    const auto id = session->next_shape++;
    session->shapes.emplace(id, std::move(result));
    *out_shape = id;
    return FC_OCCT_OK;
  } catch (const Standard_Failure &failure) {
    message(failure.what());
  } catch (const std::exception &failure) {
    message(failure.what());
  } catch (...) {
    message("Unexpected error while scaling.");
    return FC_OCCT_INTERNAL;
  }
  return FC_OCCT_KERNEL;
}
