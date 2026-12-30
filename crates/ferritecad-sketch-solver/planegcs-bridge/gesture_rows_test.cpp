// SPDX-License-Identifier: MIT
#include "gesture_rows.h"
#include <array>
#include <random>

namespace {
using Drawing = std::array<double, 12>;

struct Equations {
  int count = 0;
  double value[2]{};
  Drawing jacobian[2]{};
};

Equations evaluate(const FcGcsConstraint &rule, const Drawing &state, const Supports &circles) {
  Equations equations;
  gesture_rows(rule, state.data(), circles,
               [&](int i, double v) { equations.jacobian[equations.count][i] += v; },
               [&](double v) { equations.value[equations.count++] = v; });
  return equations;
}
}  // namespace

// Return the first failing ABI kind, or -1 on success. Exercise a circle
// and an arc, both choices of outer circle, and both sides of a line.
extern "C" int check_gesture_rows() noexcept {
  std::mt19937 rng(47381);
  std::uniform_real_distribution<double> jitter(-.75, .75);
  const FcGcsCircle circle{2, 1.};
  FcGcsArc arc{};
  arc.points[0] = 3;
  for (int sample = 0; sample < 120; ++sample) {
    Drawing x{1., 1., 8., 2., 4., sample % 2 ? 6. : -4., 9., 7., 2., 3., 0., 1.};
    for (double &v : x) v += jitter(rng);
    if (sample % 3 != 0) x[8 + (sample / 2) % 2] += 18.;
    const Supports support{&circle, 1, &arc, 8, x.data()};
    for (int kind : {FC_GCS_EQUAL_LENGTH, FC_GCS_PERPENDICULAR, FC_GCS_DIRECTED_ANGLE,
                     FC_GCS_COLLINEAR, FC_GCS_TANGENT_LINE, FC_GCS_TANGENT_CIRCLES,
                     FC_GCS_SYMMETRIC, FC_GCS_MIDPOINT, FC_GCS_POINT_ON_CIRCLE,
                     FC_GCS_RADIUS_DIFFERENCE}) {
      FcGcsConstraint rule{};
      rule.kind = kind;
      rule.value = .31;
      for (int i = 0; i < 4; ++i) rule.points[i] = i;
      rule.circles[0] = (sample / 4) % 2;
      rule.circles[1] = 1 - rule.circles[0];
      const auto rows = evaluate(rule, x, support);
      if (rows.count != (kind == FC_GCS_MIDPOINT || kind == FC_GCS_SYMMETRIC ||
                         kind == FC_GCS_COLLINEAR ? 2 : 1)) return kind;
      for (size_t j = 0; j < x.size(); ++j) {
        constexpr double h = 1.e-5;
        auto plus = x, minus = x;
        plus[j] += h;
        minus[j] -= h;
        const auto upper = evaluate(rule, plus, support), lower = evaluate(rule, minus, support);
        for (int k = 0; k < rows.count; ++k) {
          const double numerical = (upper.value[k] - lower.value[k]) / (2. * h);
          if (!(std::abs(rows.jacobian[k][j] - numerical) < 1.e-7)) return kind;
        }
      }
    }
  }
  return -1;
}
