// SPDX-License-Identifier: MIT
#pragma once

#include "independent.h"

namespace {

// A large pointer jump can drive a short tangent through its own joint.
// A floating component can absorb translation without changing any of its
// equations. Limit local deformation smoothly to a fraction of its shortest
// joint span. The projection still has to reach the original pointer.
struct Preview {
  std::vector<FcGcsCircle> circles;
  std::vector<FcGcsArc> arcs;
  std::vector<FcGcsConstraint> rules;
  std::vector<double> reference;
  std::vector<int> carried;
  double span = std::numeric_limits<double>::infinity();

  void component(size_t points, size_t pin) {
    std::vector<std::vector<int>> adjacent(points);
    const auto link = [&](const auto &ids) {
      if (ids[0] < 0) return;
      for (int p : ids) {
        if (p < 0 || p == ids[0]) continue;
        adjacent[p].push_back(ids[0]);
        adjacent[ids[0]].push_back(p);
      }
    };
    for (const auto &arc : arcs) link(arc.points);
    const Supports support{circles.data(), static_cast<int>(circles.size()), arcs.data(),
                           static_cast<int>(points * 2), reference.data()};
    for (const auto &rule : rules) {
      link(rule.points);
      if (rule.kind == FC_GCS_TANGENT_ELLIPSE) {
        const int a = rule.points[3], b = rule.circles[0];
        adjacent[a].push_back(b);
        adjacent[b].push_back(a);
      }
      if (rule.kind == FC_GCS_TANGENT_LINE || rule.kind == FC_GCS_POINT_ON_CIRCLE ||
          rule.kind == FC_GCS_TANGENT_CIRCLES) {
        const int from = support.centre(rule.circles[0]);
        const int to = rule.kind == FC_GCS_TANGENT_CIRCLES
            ? support.centre(rule.circles[1]) : rule.points[0];
        adjacent[from].push_back(to);
        adjacent[to].push_back(from);
      }
    }
    std::vector<bool> reached(points);
    carried.push_back(rules[pin].points[0]);
    reached[carried.front()] = true;
    for (size_t i = 0; i < carried.size(); ++i) {
      for (int p : adjacent[carried[i]]) {
        if (reached[p]) continue;
        reached[p] = true;
        carried.push_back(p);
      }
    }
    const auto length = [&](int p, int q) {
      return std::hypot(reference[2*p] - reference[2*q],
                        reference[2*p+1] - reference[2*q+1]);
    };
    for (const auto &rule : rules) {
      const auto *p = rule.points;
      if (rule.temporary || p[0] < 0 || !reached[p[0]]) continue;
      if (rule.kind == FC_GCS_FIXED) {
        carried.clear();
        return;
      }
      if (rule.kind == FC_GCS_JOINT_PERPENDICULAR || rule.kind == FC_GCS_JOINT_PARALLEL ||
          rule.kind == FC_GCS_EQUAL_LENGTH || rule.kind == FC_GCS_DIRECTED_ANGLE ||
          rule.kind == FC_GCS_PERPENDICULAR) {
        span = std::min(span, std::max(length(p[0],p[1]), length(p[2],p[3])));
      }
    }
  }

  void seed(size_t pin, double x, double y, double *out) const {
    std::copy(reference.begin(), reference.end(), out);
    if (carried.empty() || !std::isfinite(span) || span <= 0.) return;
    const int p = rules[pin].points[0] * 2;
    const double dx = x - out[p], dy = y - out[p+1];
    const double local = 0.15 * span;
    const double fraction = 1. - local / std::hypot(local, std::hypot(dx, dy));
    for (int i : carried) {
      out[2*i] += fraction * dx;
      out[2*i+1] += fraction * dy;
    }
  }
};

}  // namespace
