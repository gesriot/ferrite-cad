// SPDX-License-Identifier: MIT
#pragma once

#include "planegcs_shim.h"
#include "gesture_rows.h"
#include <Eigen/SparseCholesky>
#include <cmath>
#include <limits>
#include <algorithm>
#include <cstring>
#include <vector>

namespace {

using Matrix = Eigen::SparseMatrix<double>;

// Columns are driving equations in native order, rows the parameters.
// Only a preview asks for the right hand side and pins the grabbed point.
// Extra gesture rows do not widen the document diagnosis shortcut.
int linearize(const double *state, size_t point_count, size_t circle_count,
                     const FcGcsArc *arcs, size_t arc_count,
                     const FcGcsConstraint *rules, size_t count,
                     Matrix &jt, const Supports *gesture, std::vector<double> *errors = nullptr) {
  const size_t first_radius = 2 * point_count;
  const size_t first_arc = first_radius + circle_count;
  const size_t n = first_arc + 3 * arc_count;
  if (n < 64 || n > std::numeric_limits<int>::max() / 8 ||
      count > n || arc_count * 4 + count > n + 1) {
    return -1;
  }
  std::vector<Eigen::Triplet<double>> entries;
  entries.reserve(4 * n);
  int cols = 0;
  const auto add = [&](int index, double value) {
    if (value != 0.) entries.emplace_back(index, cols, value);
  };
  const auto row = [&](double error) {
    if (errors) errors->push_back(error);
    ++cols;
  };
  const auto equal = [&](int a, int b) {
    add(a, 1.);
    add(b, -1.);
    row(state[a] - state[b]);
  };
  const auto fixed = [&](int a, double target) {
    add(a, 1.);
    row(state[a] - target);
  };

  for (size_t i = 0; i < arc_count; ++i) {
    const auto &arc = arcs[i];
    const int centre = 2 * arc.points[0];
    const int r = static_cast<int>(first_arc + 3 * i);
    for (int end : {1, 2}) {
      const int at = 2 * arc.points[end];
      const double c = std::cos(state[r + end]);
      const double s = std::sin(state[r + end]);
      if (at == centre) return -1;
      add(at, 1.);
      add(centre, -1.);
      add(r, -c);
      add(r + end, state[r] * s);
      row(state[at] - state[centre] - state[r] * c);
      add(at + 1, 1.);
      add(centre + 1, -1.);
      add(r, -s);
      add(r + end, -state[r] * c);
      row(state[at + 1] - state[centre + 1] - state[r] * s);
    }
  }
  for (size_t i = 0; i < count; ++i) {
    const auto &rule = rules[i];
    if (rule.temporary && !errors) continue;
    const auto *p = rule.points;
    const auto coord = [&](int slot) { return p[slot] * 2; };
    switch (rule.kind) {
      case FC_GCS_FIXED:
        fixed(coord(0), rule.value);
        fixed(coord(0) + 1, rule.value2);
        break;
      case FC_GCS_COINCIDENT:
        equal(coord(0), coord(1));
        equal(coord(0) + 1, coord(1) + 1);
        break;
      case FC_GCS_HORIZONTAL:
        equal(coord(0) + 1, coord(1) + 1);
        break;
      case FC_GCS_VERTICAL:
        equal(coord(0), coord(1));
        break;
      case FC_GCS_CIRCLE_RADIUS:
        fixed(static_cast<int>(first_radius) + rule.circles[0], rule.value);
        break;
      case FC_GCS_ARC_RADIUS:
        fixed(static_cast<int>(first_arc) + 3 * rule.circles[0], rule.value);
        break;
      case FC_GCS_POINT_LINE_DISTANCE:
        if (!gesture) return -1;
        [[fallthrough]];
      case FC_GCS_POINT_ON_LINE: {
        const int q = coord(0), a = coord(1), b = coord(2);
        const double dx = state[b] - state[a], dy = state[b + 1] - state[a + 1];
        const double l2 = dx * dx + dy * dy, length = std::sqrt(l2);
        if (!(length > 0.) || q == a || q == b) return -1;
        const double area = -state[q] * dy + state[q + 1] * dx
                            + state[a] * state[b + 1] - state[b] * state[a + 1];
        // Differentiate signed area divided by line length.
        add(q, -dy / length);
        add(q + 1, dx / length);
        const double tx = dx / length * area, ty = dy / length * area;
        add(a, ((state[b + 1] - state[q + 1]) * length + tx) / l2);
        add(a + 1, ((state[q] - state[b]) * length + ty) / l2);
        add(b, ((state[q + 1] - state[a + 1]) * length - tx) / l2);
        add(b + 1, ((state[a] - state[q]) * length - ty) / l2);
        row(area / length - (rule.kind == FC_GCS_POINT_LINE_DISTANCE ? rule.value : 0.));
        break;
      }
      case FC_GCS_DISTANCE: {
        const int a = coord(0), b = coord(1);
        const double x = state[a] - state[b], y = state[a + 1] - state[b + 1];
        const double d = std::sqrt(x * x + y * y);
        if (!(d > 0.)) return -1;
        add(a, x / d);
        add(b, -x / d);
        add(a + 1, y / d);
        add(b + 1, -y / d);
        row(d - rule.value);
        break;
      }
      case FC_GCS_PARALLEL:
        if (!gesture) return -1;
        [[fallthrough]];
      case FC_GCS_JOINT_PERPENDICULAR:
      case FC_GCS_JOINT_PARALLEL: {
        const int a = coord(0), b = coord(1), c = coord(2), d = coord(3);
        if (rule.kind != FC_GCS_PARALLEL) {
          equal(a, c);
          equal(a + 1, c + 1);
        }
        const double u = state[a] - state[b], v = state[a + 1] - state[b + 1];
        const double x = state[c] - state[d], y = state[c + 1] - state[d + 1];
        const double scale = 1. / std::sqrt((u * u + v * v) * (x * x + y * y));
        const auto vector = [&](int from, int to, double dx, double dy) {
          add(from, scale * dx);
          add(to, -scale * dx);
          add(from + 1, scale * dy);
          add(to + 1, -scale * dy);
        };
        if (rule.kind == FC_GCS_JOINT_PERPENDICULAR) {
          vector(a, b, x, y);
          vector(c, d, u, v);
          row(scale * (u * x + v * y));
        } else {
          vector(a, b, y, -x);
          vector(c, d, -v, u);
          row(scale * (u * y - v * x));
        }
        break;
      }
      default:
        if (!gesture || !gesture_rows(rule, state, *gesture, add, row)) return -1;
        break;
    }
  }
  if (cols == 0 || static_cast<size_t>(cols) > n) return -1;
  for (const auto &entry : entries) if (!std::isfinite(entry.value())) return -1;
  jt.resize(n, cols);
  jt.setFromTriplets(entries.begin(), entries.end());
  jt.prune(0.);
  return cols;
}

int independent_dofs(const double *state, size_t point_count, size_t circle_count,
                     const FcGcsArc *arcs, size_t arc_count,
                     const FcGcsConstraint *rules, size_t count, const Supports *gesture) {
  Matrix jt;
  const int cols = linearize(state, point_count, circle_count, arcs, arc_count, rules, count, jt, gesture);
  if (cols < 0) return -1;
  const int n = static_cast<int>(jt.rows());
  // A successful Cholesky factorization of J J^T - margin I certifies
  // independence. The square root of the shift is deliberately much
  // larger than the native QR pivot threshold. Avoid inferring any
  // rank from a failed or nearly singular factorization.
  Matrix gram = jt.transpose() * jt;
  const double scale = gram.diagonal().maxCoeff();
  if (!std::isfinite(scale) || scale < 1.e-100 || scale > 1.e100) return -1;
  const double margin = 64. * std::numeric_limits<double>::epsilon() * (n + cols) * scale;
  Eigen::SimplicialLLT<Matrix> test;
  test.setShift(-margin);
  test.compute(gram);
  if (test.info() != Eigen::Success) return -1;
  return static_cast<int>(n) - cols;
}

// After equality reduction a component already within DL_tolf takes zero
// iterations. Only shortcut disjoint pairs. For a joint both ends occur in
// the remaining angle equation. SubSystem::redirectParams writes the shared
// scalar in pointer order, so the later slot in our parameter block wins.
// For other equalities require identical bits, including the sign of zero.
bool at_reference(GCS::System &system, std::vector<double> &state, size_t n,
                  const FcGcsConstraint *rules, size_t count, size_t arcs) {
  std::vector<bool> paired(n);
  std::vector<double> candidate(state.begin(), state.begin() + n);
  const auto pair = [&](int a, int b, bool joint) {
    if (paired[a] || paired[b]) return false;
    paired[a] = paired[b] = true;
    if (joint) {
      candidate[std::min(a, b)] = state[std::max(a, b)];
      return true;
    }
    return std::memcmp(&state[a], &state[b], sizeof(double)) == 0;
  };
  for (size_t i = 0; i < count; ++i) {
    const auto &rule = rules[i];
    const bool joint = rule.kind == FC_GCS_JOINT_PERPENDICULAR ||
                       rule.kind == FC_GCS_JOINT_PARALLEL;
    if (!joint && rule.kind != FC_GCS_COINCIDENT && rule.kind != FC_GCS_HORIZONTAL &&
        rule.kind != FC_GCS_VERTICAL) continue;
    const int a = 2 * rule.points[0];
    const int b = 2 * rule.points[joint ? 2 : 1];
    if (joint || rule.kind == FC_GCS_COINCIDENT) {
      if (!pair(a, b, joint) || !pair(a + 1, b + 1, joint)) return false;
    } else if (rule.kind == FC_GCS_HORIZONTAL) {
      if (!pair(a + 1, b + 1, false)) return false;
    } else if (rule.kind == FC_GCS_VERTICAL) {
      if (!pair(a, b, false)) return false;
    }
  }
  std::swap_ranges(candidate.begin(), candidate.end(), state.begin());

  // calculateConstraintErrorByTag returns a signed error or RMS. Bound
  // each individual error by the Euclidean norm of its whole tag.
  for (int tag = arcs ? 0 : 1; tag <= static_cast<int>(count); ++tag) {
    const double err = std::abs(system.calculateConstraintErrorByTag(tag));
    const size_t rows = tag ? 3 : 4 * arcs;
    if (!(err * std::sqrt(static_cast<double>(rows)) <= system.DL_tolf * 0.5)) {
      std::copy(candidate.begin(), candidate.end(), state.begin());
      return false;
    }
  }
  return true;
}

}  // namespace
