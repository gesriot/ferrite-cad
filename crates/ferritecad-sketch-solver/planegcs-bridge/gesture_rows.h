// SPDX-License-Identifier: MIT
#pragma once

#include "planegcs_shim.h"
#include <Eigen/Core>
#include <algorithm>
#include <cmath>

namespace {

// Circle references include arcs after the ordinary circles. The signs for
// tangencies belong to the button-down geometry, not to the current iterate.
struct Supports {
  const FcGcsCircle *circles;
  int count;
  const FcGcsArc *arcs;
  int first_radius;
  const double *reference;

  int centre(int i) const {
    return i < count ? circles[i].center : arcs[i - count].points[0];
  }
  int radius(int i) const {
    return first_radius + (i < count ? i : count + 3 * (i - count));
  }
};

using XY = Eigen::Vector2d;
XY normal(const XY &v) { return {-v.y(), v.x()}; }

// Shared residual and partials for the native solve and gesture projection.
// For a tangent the signed support is |(n.u,n.v)| on the original side.
template<class Point, class Grad>
double ellipse_row(Point point, Grad grad, double side) {
  const XY u = point(1) - point(0), v = point(2) - point(0);
  const XY p = point(3) - point(0);
  if (!side) {
    const double x = p.dot(u) / u.squaredNorm(), y = p.dot(v) / v.squaredNorm();
    const XY a = (x / u.squaredNorm()) * (p - 2. * x * u);
    const XY b = (y / v.squaredNorm()) * (p - 2. * y * v);
    const XY d = x * u / u.squaredNorm() + y * v / v.squaredNorm();
    grad(0, -a - b - d);
    grad(1, a);
    grad(2, b);
    grad(3, d);
    return .5 * (x * x + y * y - 1.);
  }
  const XY line = point(4) - point(3), n = normal(line) / line.norm();
  const double a = u.dot(n), b = v.dot(n), h = side * std::hypot(a, b);
  const XY contact = (a * u + b * v) / h;
  const double t = (contact - p).dot(line) / line.squaredNorm();
  grad(0, ((a + b) / h - 1.) * n);
  grad(1, (-a / h) * n);
  grad(2, (-b / h) * n);
  grad(3, (1. - t) * n);
  grad(4, t * n);
  return p.dot(n) - h;
}

// Add a gradient for every occurrence, even if several operands name the
// same point. setFromTriplets sums the contributions to each coordinate.
template<class Add, class Row>
bool gesture_rows(const FcGcsConstraint &rule, const double *state,
                  const Supports &support, Add add, Row row) {
  const auto point = [&](int p) { return XY(state + 2 * p); };
  const auto initial = [&](int p) { return XY(support.reference + 2 * p); };
  const auto grad = [&](int p, const XY &v) {
    add(2 * p, v.x());
    add(2 * p + 1, v.y());
  };
  const auto delta = [&](int a, int b, const XY &v) {
    grad(a, -v);
    grad(b, v);
  };
  const auto *p = rule.points;
  const int a = p[0], b = p[1], c = p[2], d = p[3];
  const int i = rule.circles[0], j = rule.circles[1];
  // Signed height of q above u -> v. The foot's barycentric coordinates
  // give the two endpoint derivatives, including rotation of the normal.
  const auto height = [&](int q, int u, int v) {
    const XY line = point(v) - point(u), offset = point(q) - point(u);
    const XY n = normal(line) / line.norm();
    const double t = offset.dot(line) / line.squaredNorm();
    grad(q, n);
    grad(u, (t - 1.) * n);
    grad(v, -t * n);
    return offset.dot(n);
  };
  switch (rule.kind) {
    case FC_GCS_POINT_ON_ELLIPSE:
    case FC_GCS_TANGENT_ELLIPSE: {
      const auto index = [&](int k) { return k == 4 ? i : p[k]; };
      const double side = i < 0 ? 0. : std::copysign(1.,
          normal(initial(i) - initial(d)).dot(initial(d) - initial(a)));
      row(ellipse_row([&](int k) { return point(index(k)); },
                      [&](int k, const XY &v) { grad(index(k), v); }, side));
      break;
    }
    case FC_GCS_EQUAL_LENGTH: {
      const XY x = point(b) - point(a), y = point(d) - point(c);
      delta(a, b, x / x.norm());
      delta(c, d, -y / y.norm());
      row(x.norm() - y.norm());
      break;
    }
    case FC_GCS_PERPENDICULAR:
    case FC_GCS_DIRECTED_ANGLE: {
      const XY x = point(b) - point(a), y = point(d) - point(c);
      const double angle = std::atan2(normal(x).dot(y), x.dot(y));
      const bool right = rule.kind == FC_GCS_PERPENDICULAR;
      // Either right angle is valid. A directed angle has just one
      // branch modulo a full turn, including at the negative real axis.
      const double scale = right ? -std::sin(angle) : 1.;
      delta(a, b, -scale * normal(x) / x.squaredNorm());
      delta(c, d, scale * normal(y) / y.squaredNorm());
      row(right ? std::cos(angle) : std::remainder(angle - rule.value, 2. * std::acos(-1.)));
      break;
    }
    case FC_GCS_COLLINEAR:
      row(height(a, c, d));
      row(height(b, c, d));
      break;
    case FC_GCS_MIDPOINT:
      for (int k : {0, 1}) {
        add(2 * a + k, 1.);
        add(2 * b + k, -.5);
        add(2 * c + k, -.5);
        row(state[2*a+k] - .5 * (state[2*b+k] + state[2*c+k]));
      }
      break;
    case FC_GCS_SYMMETRIC: {
      const XY line = point(d) - point(c), u = line / line.norm(), n = normal(u);
      const XY gap = point(b) - point(a);
      const XY mid = .5 * (point(a) + point(b)) - point(c);
      // The joining segment is normal to the axis, its middle on the axis.
      delta(a, b, u);
      delta(c, d, n * (gap.dot(n) / line.norm()));
      row(gap.dot(u));
      grad(a, .5 * n);
      grad(b, .5 * n);
      grad(c, -n);
      delta(c, d, -n * (mid.dot(u) / line.norm()));
      row(mid.dot(n));
      break;
    }
    case FC_GCS_RADIUS_DIFFERENCE: {
      const int r = support.radius(i), s = support.radius(j);
      add(s, 1.);
      add(r, -1.);
      row(state[s] - state[r] - rule.value);
      break;
    }
    case FC_GCS_TANGENT_LINE: {
      const int q = support.centre(i), r = support.radius(i);
      const XY axis = initial(b) - initial(a);
      const double side = std::copysign(1., normal(axis).dot(initial(q) - initial(a)));
      add(r, -side);
      row(height(q, a, b) - side * state[r]);
      break;
    }
    case FC_GCS_POINT_ON_CIRCLE:
    case FC_GCS_TANGENT_CIRCLES: {
      const int q = support.centre(i), r = support.radius(i);
      const bool pair = rule.kind == FC_GCS_TANGENT_CIRCLES;
      const int t = pair ? support.centre(j) : a;
      const XY gap = point(q) - point(t);
      delta(t, q, gap / gap.norm());
      double length = state[r], sign = 1.;
      if (pair) {
        const int s = support.radius(j);
        const double ra = support.reference[r], rb = support.reference[s];
        const bool inside = (initial(t) - initial(q)).norm() < std::max(ra, rb);
        sign = inside && ra < rb ? -1. : 1.;
        const double other = inside ? -sign : sign;
        add(s, -other);
        length = sign * state[r] + other * state[s];
      }
      add(r, -sign);
      row(gap.norm() - length);
      break;
    }
    default: return false;
  }
  return true;
}

}  // namespace
