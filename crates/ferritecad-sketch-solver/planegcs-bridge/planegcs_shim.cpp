// SPDX-License-Identifier: MIT
//
// FerriteCAD's own code. planegcs stays behind this boundary and behind a
// shared library that can be replaced; nothing of its API crosses into Rust.

#include "planegcs_shim.h"

#include <cmath>
#include <cstdint>
#include <cstddef>
#include <cstring>
#include <exception>
#include <memory>
#include <vector>

#include "GCS.h"
#include "preview.h"

// The Rust side declares these same structs and asserts the same numbers.
// A header that still lists every field cannot detect a reorder or a different
// compiler layout; these can.
static_assert(sizeof(FcGcsConstraint) == 48, "FcGcsConstraint ABI size changed");
static_assert(alignof(FcGcsConstraint) == 8, "FcGcsConstraint ABI alignment changed");
static_assert(offsetof(FcGcsConstraint, kind) == 0, "FcGcsConstraint.kind moved");
static_assert(offsetof(FcGcsConstraint, points) == 4, "FcGcsConstraint.points moved");
static_assert(offsetof(FcGcsConstraint, circles) == 20, "FcGcsConstraint.circles moved");
static_assert(offsetof(FcGcsConstraint, temporary) == 28, "FcGcsConstraint.temporary moved");
static_assert(offsetof(FcGcsConstraint, value) == 32, "FcGcsConstraint.value moved");
static_assert(offsetof(FcGcsConstraint, value2) == 40, "FcGcsConstraint.value2 moved");
static_assert(sizeof(FcGcsArc) == 40, "FcGcsArc ABI size changed");
static_assert(alignof(FcGcsArc) == 8, "FcGcsArc ABI alignment changed");
static_assert(offsetof(FcGcsArc, points) == 0, "FcGcsArc.points moved");
static_assert(offsetof(FcGcsArc, parameters) == 16, "FcGcsArc.parameters moved");
static_assert(sizeof(FcGcsCircle) == 16, "FcGcsCircle ABI size changed");
static_assert(alignof(FcGcsCircle) == 8, "FcGcsCircle ABI alignment changed");
static_assert(offsetof(FcGcsCircle, center) == 0, "FcGcsCircle.center moved");
static_assert(offsetof(FcGcsCircle, radius) == 8, "FcGcsCircle.radius moved");

namespace {

// PlaneGCS P2LDistance uses absolute area. A signed equation has a single
// branch and stays differentiable when a drag starts across the line.
class SignedDistance final : public GCS::Constraint {
 public:
  SignedDistance(GCS::Point p, GCS::Point a, GCS::Point b, double target, int id)
      : target_(target) {
    origpvec = {p.x, p.y, a.x, a.y, b.x, b.y};
    pvec = origpvec;
    setTag(id);
    setDriving(true);
  }

  double error() override {
    const auto f = frame();
    return scale * (f.x * f.nx + f.y * f.ny - target_);
  }

  double grad(double *param) override {
    const auto f = frame();
    // The foot is (1-t)A + tB. Its motion along the line contributes
    // nothing to the normal distance. Sum aliases after solver redirection.
    const double t = (f.x * f.ny - f.y * f.nx) / f.length;
    const auto normal = [&](size_t i) {
      return (param == pvec[i] ? f.nx : 0.) + (param == pvec[i + 1] ? f.ny : 0.);
    };
    return scale * (normal(0) - (1. - t) * normal(2) - t * normal(4));
  }

 private:
  const double target_;
  struct Frame {
    double x, y, nx, ny, length;
  };
  Frame frame() const {
    const double dx = *pvec[4] - *pvec[2], dy = *pvec[5] - *pvec[3];
    const double length = std::hypot(dx, dy);
    return {*pvec[0] - *pvec[2], *pvec[1] - *pvec[3], -dy / length, dx / length, length};
  }
};

class EllipseRule final : public GCS::Constraint {
 public:
  EllipseRule(const std::vector<GCS::Point> &points, const FcGcsConstraint &c, int id) {
    const auto append = [&](int i) {
      origpvec.push_back(points[i].x);
      origpvec.push_back(points[i].y);
    };
    for (int i : c.points) append(i);
    if (c.circles[0] >= 0) append(c.circles[0]);
    pvec = origpvec;
    if (c.circles[0] >= 0)
      side = std::copysign(1., normal(point(4) - point(3)).dot(point(3) - point(0)));
    setTag(id);
    setDriving(true);
  }
  double error() override {
    return scale * ellipse_row([&](int i) { return point(i); }, [](int, const XY &) {}, side);
  }
  double grad(double *param) override {
    double sum = 0.;
    ellipse_row([&](int i) { return point(i); }, [&](int i, const XY &v) {
      for (int j : {0, 1}) if (pvec[2*i+j] == param) sum += v[j];
    }, side);
    return scale * sum;
  }
 private:
  double side = 0.;
  XY point(int i) const { return {*pvec[2*i], *pvec[2*i+1]}; }
};

// Both radii remain unknowns, including the radius parameters of arcs.
class RadiusDifference final : public GCS::Constraint {
 public:
  RadiusDifference(double *a, double *b, double target, int id) : target_(target) {
    origpvec = {a, b};
    pvec = origpvec;
    setTag(id);
    setDriving(true);
  }

  double error() override { return scale * (*pvec[1] - *pvec[0] - target_); }

  double grad(double *param) override {
    return scale * ((param == pvec[1]) - (param == pvec[0]));
  }

 private:
  const double target_;
};

/// A line between two of a sketch's points, by index.
GCS::Line line_of(const std::vector<GCS::Point> &points, int32_t a, int32_t b) {
  GCS::Line result;
  result.p1 = points[static_cast<size_t>(a)];
  result.p2 = points[static_cast<size_t>(b)];
  return result;
}

// Counted where the crossing happens, so the count is of crossings and not of
// intentions. See the header for why these exist and why they are per thread.
thread_local uint64_t native_solves = 0;
thread_local uint64_t native_sessions = 0;
// Incremented on creation and decremented on destruction, so a session that
// was never released and one that was released twice are both visible from
// outside. Neither shows up in a coordinate.
thread_local uint64_t native_live_sessions = 0;

bool is_point(size_t point_count, int32_t index) {
  return index >= 0 && static_cast<size_t>(index) < point_count;
}

bool is_curve(size_t curve_count, int32_t index) {
  return index >= 0 && static_cast<size_t>(index) < curve_count;
}

/// Checks a constraint names the geometry it is allowed to name, and no other.
///
/// Both halves matter. The used entries have to be in range, and the unused
/// ones have to be empty: a point index left in `circles`, or a circle index
/// left in `points`, would name real geometry of the wrong kind, and a system
/// built from it would solve and be wrong rather than fail.
bool has_valid_references(const FcGcsConstraint &constraint, size_t point_count,
                          size_t circle_count, size_t arc_count) {
  int points_used = 0;
  int circles_used = 0;
  size_t curve_count = circle_count;
  switch (constraint.kind) {
    case FC_GCS_TANGENT_ELLIPSE:
      points_used = 4;
      circles_used = 1;
      curve_count = point_count;
      break;
    case FC_GCS_POINT_ON_ELLIPSE:
      points_used = 4;
      break;
    case FC_GCS_FIXED:
      points_used = 1;
      break;
    case FC_GCS_COINCIDENT:
    case FC_GCS_DISTANCE:
    case FC_GCS_HORIZONTAL:
    case FC_GCS_VERTICAL:
      points_used = 2;
      break;
    case FC_GCS_TANGENT_LINE:
      points_used = 2;
      circles_used = 1;
      curve_count += arc_count;
      break;
    case FC_GCS_RADIUS_DIFFERENCE:
    case FC_GCS_TANGENT_CIRCLES:
      circles_used = 2;
      curve_count += arc_count;
      break;
    case FC_GCS_POINT_ON_CIRCLE:
      points_used = 1;
      circles_used = 1;
      curve_count += arc_count;
      break;
    case FC_GCS_POINT_LINE_DISTANCE:
    case FC_GCS_POINT_ON_LINE:
    case FC_GCS_MIDPOINT:
      points_used = 3;
      break;
    case FC_GCS_EQUAL_LENGTH:
    case FC_GCS_PERPENDICULAR:
    case FC_GCS_PARALLEL:
    case FC_GCS_DIRECTED_ANGLE:
    case FC_GCS_SYMMETRIC:
    case FC_GCS_JOINT_PERPENDICULAR:
    case FC_GCS_JOINT_PARALLEL:
    case FC_GCS_COLLINEAR:
      points_used = 4;
      break;
    case FC_GCS_ARC_RADIUS:
      curve_count = arc_count;
      circles_used = 1;
      break;
    case FC_GCS_CIRCLE_RADIUS:
      circles_used = 1;
      break;
    default:
      return false;
  }
  for (int i = 0; i < points_used; ++i) {
    if (!is_point(point_count, constraint.points[i])) {
      return false;
    }
  }
  for (int i = points_used; i < 4; ++i) {
    if (constraint.points[i] != -1) {
      return false;
    }
  }
  for (int i = 0; i < circles_used; ++i) {
    if (!is_curve(curve_count, constraint.circles[i])) {
      return false;
    }
  }
  for (int i = circles_used; i < 2; ++i) {
    if (constraint.circles[i] != -1) {
      return false;
    }
  }
  return true;
}

}  // namespace

namespace {

/// A system that outlives one solve, so dragging can be measured honestly.
struct Session {
  // SubSystem::initialize intersects sets of double pointers. Their address
  // order determines the columns of the solve, even after declareUnknowns.
  // Keep every scalar in one allocation, in sketch order within each group.
  Session(size_t unknowns, size_t constraints)
      : state(unknowns + 2 * constraints), parameters(unknowns) {
    for (size_t i = 0; i < unknowns; ++i) {
      parameters[i] = &state[i];
    }
  }

  std::vector<double> state;
  std::vector<double *> parameters;
  std::vector<GCS::Point> points;
  std::vector<GCS::Circle> circles;
  std::vector<GCS::Arc> arcs;
  // Only the gesture owns a movable pair of targets in the constraint tail.
  double *drag_target = nullptr;
  size_t drag_index = 0;
  Preview preview;
  GCS::System system;
  bool diagnosed = false;
  int independent = -1;
  bool stationary = false;
  bool prepared = false;
};

}  // namespace

extern "C" FcGcsSession *fc_gcs_session_create(
    const double *start, size_t point_count, const FcGcsCircle *circles,
    size_t circle_count, const FcGcsArc *arcs, size_t arc_count,
    const FcGcsConstraint *constraints,
    size_t constraint_count, int32_t mode) noexcept {
  const bool dragging = mode == 1;
  if ((mode < 0 || mode > 2) || (point_count > 0 && start == nullptr) ||
      (arc_count > 0 && arcs == nullptr) ||
      (circle_count > 0 && circles == nullptr) ||
      (constraint_count > 0 && constraints == nullptr)) {
    return nullptr;
  }
  try {
    // Tags and geometry indices are signed 32-bit quantities. Bound the
    // counts before combining them into offsets on our 64-bit targets.
    if (point_count > INT32_MAX || circle_count > INT32_MAX ||
        arc_count > INT32_MAX || constraint_count > INT32_MAX) {
      return nullptr;
    }
    const size_t coordinates = point_count * 2;
    const size_t arc_offset = coordinates + circle_count;
    const size_t unknowns = arc_offset + arc_count * 3;
    auto session = std::make_unique<Session>(unknowns, constraint_count);
    auto &state = session->state;
    // Rust may supply a dangling pointer for an empty slice.
    if (point_count > 0) {
      std::memcpy(state.data(), start, coordinates * sizeof(double));
    }
    session->points.reserve(point_count);
    session->circles.reserve(circle_count);

    for (size_t i = 0; i < point_count; ++i) {
      GCS::Point point;
      point.x = &state[i * 2];
      point.y = &state[i * 2 + 1];
      session->points.push_back(point);
    }

    // Circles after the points, so a circle can name one as its centre. Its
    // radius becomes an unknown of its own: three parameters for a circle, not
    // two points standing in for one.
    for (size_t i = 0; i < circle_count; ++i) {
      const FcGcsCircle &given = circles[i];
      if (!is_point(point_count, given.center) ||
          !std::isfinite(given.radius) || given.radius <= 0.0) {
        return nullptr;
      }
      state[coordinates + i] = given.radius;
      GCS::Circle circle;
      circle.center = session->points[static_cast<size_t>(given.center)];
      circle.rad = &state[coordinates + i];
      session->circles.push_back(circle);
    }

    session->arcs.resize(arc_count);
    for (size_t i = 0; i < arc_count; ++i) {
      const auto &data = arcs[i];
      for (auto index : data.points) {
        if (!is_point(point_count, index)) {
          return nullptr;
        }
      }
      for (double value : data.parameters) {
        if (!std::isfinite(value)) {
          return nullptr;
        }
      }
      if (data.parameters[0] <= 0.0) {
        return nullptr;
      }
      auto &arc = session->arcs[i];
      arc.center = session->points[data.points[0]];
      arc.start = session->points[data.points[1]];
      arc.end = session->points[data.points[2]];
      double *params = &state[arc_offset + 3 * i];
      std::memcpy(params, data.parameters, sizeof(data.parameters));
      arc.rad = params;
      arc.startAngle = params + 1;
      arc.endAngle = params + 2;
      // Tag zero reserves these equations for the geometry itself.
      session->system.addConstraintArcRules(arc, 0);
    }

    for (size_t i = 0; i < constraint_count; ++i) {
      const FcGcsConstraint &c = constraints[i];
      if (c.temporary != 0 &&
          (c.temporary != 1 || !dragging || c.kind != FC_GCS_FIXED ||
           session->drag_target != nullptr || !std::isfinite(c.value) ||
           !std::isfinite(c.value2))) {
        return nullptr;
      }
      const int tag = c.temporary ? GCS::DefaultTemporaryConstraint
                                  : static_cast<int>(i) + 1;
      if (!has_valid_references(c, point_count, circle_count, arc_count)) {
        return nullptr;
      }
      // Two slots per constraint keep a fixed point's target pair together.
      double *value = &state[unknowns + 2 * i];
      value[0] = c.value;
      value[1] = c.value2;
      // The start length of a vector the angle and collinear kinds are
      // measured against. Only called for indices already range-checked.
      const auto length = [&](int32_t from, int32_t to) {
        const auto a = static_cast<size_t>(from) * 2;
        const auto b = static_cast<size_t>(to) * 2;
        return std::hypot(state[b] - state[a], state[b + 1] - state[a + 1]);
      };

      const auto circular = [&](size_t index) -> GCS::Circle & {
        if (index < circle_count) {
          return session->circles[index];
        }
        return session->arcs[index - circle_count];
      };
      auto &points = session->points;
      switch (c.kind) {
        case FC_GCS_POINT_ON_ELLIPSE:
        case FC_GCS_TANGENT_ELLIPSE:
          if (!(length(c.points[0], c.points[1]) > 0.) ||
              !(length(c.points[0], c.points[2]) > 0.) ||
              (c.kind == FC_GCS_TANGENT_ELLIPSE && !(length(c.points[3], c.circles[0]) > 0.)))
            return nullptr;
          session->system.addConstraint(new EllipseRule(points, c, tag));
          break;
        case FC_GCS_RADIUS_DIFFERENCE:
          if (c.circles[0] == c.circles[1] || !std::isfinite(c.value) || c.value == 0.) {
            return nullptr;
          }
          session->system.addConstraint(new RadiusDifference(
              circular(c.circles[0]).rad, circular(c.circles[1]).rad, c.value, tag));
          break;
        case FC_GCS_POINT_LINE_DISTANCE:
          if (!std::isfinite(c.value) || c.value == 0.0 ||
              !(length(c.points[1], c.points[2]) > 0.0)) {
            return nullptr;
          }
          session->system.addConstraint(new SignedDistance(
              points[c.points[0]], points[c.points[1]], points[c.points[2]], c.value, tag));
          break;
        case FC_GCS_POINT_ON_LINE:
          if (!(length(c.points[1], c.points[2]) > 0.0)) {
            return nullptr;
          }
          session->system.addConstraintPointOnLine(
              points[c.points[0]], points[c.points[1]], points[c.points[2]], tag);
          break;
        case FC_GCS_POINT_ON_CIRCLE:
          session->system.addConstraintPointOnCircle(
              points[c.points[0]], circular(c.circles[0]), tag);
          break;
        case FC_GCS_TANGENT_LINE: {
          auto line = line_of(points, c.points[0], c.points[1]);
          session->system.addConstraintTangent(line, circular(c.circles[0]), tag);
          break;
        }
        case FC_GCS_TANGENT_CIRCLES:
          session->system.addConstraintTangent(circular(c.circles[0]),
                                               circular(c.circles[1]), tag);
          break;
        case FC_GCS_JOINT_PERPENDICULAR:
        case FC_GCS_JOINT_PARALLEL: {
          // The first point of each vector is the stored end at the joint.
          // Curve tangency here would repeat a condition at the common point.
          auto a = line_of(points, c.points[0], c.points[1]);
          auto b = line_of(points, c.points[2], c.points[3]);
          session->system.addConstraintP2PCoincident(a.p1, b.p1, tag);
          if (c.kind == FC_GCS_JOINT_PERPENDICULAR) {
            session->system.addConstraintPerpendicular(a, b, tag);
          } else {
            session->system.addConstraintParallel(a, b, tag);
          }
          break;
        }
        case FC_GCS_SYMMETRIC: {
          auto axis = line_of(points, c.points[2], c.points[3]);
          session->system.addConstraintP2PSymmetric(points[c.points[0]], points[c.points[1]],
                                                    axis, tag);
          break;
        }
        case FC_GCS_MIDPOINT:
          session->system.addConstraintP2PSymmetric(points[c.points[1]], points[c.points[2]],
                                                    points[c.points[0]], tag);
          break;
        case FC_GCS_COINCIDENT:
          session->system.addConstraintP2PCoincident(
              session->points[c.points[0]], session->points[c.points[1]], tag);
          break;
        case FC_GCS_FIXED: {
          if (c.temporary) {
            session->drag_target = value;
            session->drag_index = i;
          }
          session->system.addConstraintCoordinateX(
              session->points[c.points[0]], value, tag);
          session->system.addConstraintCoordinateY(
              session->points[c.points[0]], value + 1, tag);
          break;
        }
        case FC_GCS_DISTANCE:
          session->system.addConstraintP2PDistance(
              points[c.points[0]], points[c.points[1]], value, tag);
          break;
        case FC_GCS_HORIZONTAL:
          session->system.addConstraintHorizontal(
              session->points[c.points[0]], session->points[c.points[1]], tag);
          break;
        case FC_GCS_VERTICAL:
          session->system.addConstraintVertical(
              session->points[c.points[0]], session->points[c.points[1]], tag);
          break;
        case FC_GCS_EQUAL_LENGTH: {
          GCS::Line a = line_of(session->points, c.points[0], c.points[1]);
          GCS::Line b = line_of(session->points, c.points[2], c.points[3]);
          session->system.addConstraintEqualLength(a, b, tag);
          break;
        }
        case FC_GCS_PERPENDICULAR:
          session->system.addConstraintPerpendicular(
              session->points[c.points[0]], session->points[c.points[1]],
              session->points[c.points[2]], session->points[c.points[3]], tag);
          break;
        case FC_GCS_PARALLEL: {
          GCS::Line a = line_of(session->points, c.points[0], c.points[1]);
          GCS::Line b = line_of(session->points, c.points[2], c.points[3]);
          session->system.addConstraintParallel(a, b, tag);
          break;
        }
        case FC_GCS_DIRECTED_ANGLE: {
          // Canonical (-pi, pi]; an unused field must stay empty. A vector of
          // zero length has no direction, and planegcs would divide by its
          // squared length in the gradient.
          constexpr double pi = 3.141592653589793238462643383279502884;
          if (!std::isfinite(c.value) || c.value <= -pi || c.value > pi ||
              c.value2 != 0.0 || c.points[0] == c.points[1] ||
              c.points[2] == c.points[3]) {
            return nullptr;
          }
          if (!(length(c.points[0], c.points[1]) > 0.0) ||
              !(length(c.points[2], c.points[3]) > 0.0)) {
            return nullptr;
          }
          session->system.addConstraintL2LAngle(
              session->points[c.points[0]], session->points[c.points[1]],
              session->points[c.points[2]], session->points[c.points[3]],
              value, tag);
          break;
        }
        case FC_GCS_COLLINEAR: {
          // Both ends of the first segment on the line through the second. The
          // line needs a direction to be a line, and the first segment one to
          // say anything about it; neither number of the constraint is used.
          if (c.value != 0.0 || c.value2 != 0.0 || c.points[0] == c.points[1] ||
              c.points[2] == c.points[3]) {
            return nullptr;
          }
          if (!(length(c.points[0], c.points[1]) > 0.0) ||
              !(length(c.points[2], c.points[3]) > 0.0)) {
            return nullptr;
          }
          // One tag for both equations, so a diagnosis names the constraint
          // the caller wrote. planegcs calls a tag redundant only if every
          // equation under it is; one that repeats something already held is
          // "partially redundant" and is not reported as redundant.
          session->system.addConstraintPointOnLine(
              session->points[c.points[0]], session->points[c.points[2]],
              session->points[c.points[3]], tag);
          session->system.addConstraintPointOnLine(
              session->points[c.points[1]], session->points[c.points[2]],
              session->points[c.points[3]], tag);
          break;
        }
        case FC_GCS_ARC_RADIUS:
        case FC_GCS_CIRCLE_RADIUS: {
          if (!std::isfinite(c.value) || c.value <= 0.0) {
            return nullptr;
          }
          const size_t index = static_cast<size_t>(c.circles[0]);
          if (c.kind == FC_GCS_ARC_RADIUS) {
            session->system.addConstraintArcRadius(session->arcs[index], value, tag);
          } else {
            session->system.addConstraintCircleRadius(session->circles[index], value, tag);
          }
          break;
        }
        default:
          return nullptr;
      }
    }

    if (dragging && !session->drag_target) {
      return nullptr;
    }
    if (dragging && unknowns >= 64) {
      auto &preview = session->preview;
      if (circle_count) preview.circles.assign(circles, circles + circle_count);
      if (arc_count) preview.arcs.assign(arcs, arcs + arc_count);
      preview.rules.assign(constraints, constraints + constraint_count);
      preview.reference.assign(state.begin(), state.begin() + unknowns);
      preview.component(point_count, session->drag_index);
    }
    session->system.declareUnknowns(session->parameters);
    const Supports support{circles, static_cast<int>(circle_count), arcs,
                           static_cast<int>(point_count * 2), state.data()};
    session->independent = independent_dofs(state.data(), point_count, circle_count,
                                            arcs, arc_count, constraints, constraint_count, mode != 0 ? &support : nullptr);
    // Release always enters PlaneGCS, even at a feasible reference.
    session->stationary = session->independent >= 0 && mode == 0 &&
        at_reference(session->system, state, unknowns, constraints, constraint_count, arc_count);
    // Count systems that were actually built, not failed attempts that
    // returned null before a caller could own them.
    ++native_sessions;
    ++native_live_sessions;
    return reinterpret_cast<FcGcsSession *>(session.release());
  } catch (...) {
    return nullptr;
  }
}

extern "C" void fc_gcs_session_destroy(FcGcsSession *session) noexcept {
  if (session == nullptr) {
    return;
  }
  --native_live_sessions;
  delete reinterpret_cast<Session *>(session);
}

extern "C" int32_t fc_gcs_session_diagnose(
    FcGcsSession *handle, int32_t *out_dofs, int32_t *out_conflicting_count,
    int32_t *out_redundant_count, int32_t *out_blamed, size_t capacity,
    size_t *out_blamed_count) noexcept {
  if (handle == nullptr) {
    return FC_GCS_INVALID_INPUT;
  }
  try {
    Session *session = reinterpret_cast<Session *>(handle);
    if (capacity > 0 && out_blamed == nullptr) {
      return FC_GCS_INVALID_INPUT;
    }
    if (!session->diagnosed) {
      // The return value is the degree-of-freedom count, and it is allowed to
      // be negative: planegcs computes it as parameters minus non-redundant
      // constraints, so an over-constrained sketch reports fewer than zero.
      // Reading that as a failure - which this shim used to do - threw away
      // the conflicting tags for exactly the sketches whose conflict a person
      // most needs named, and reported them as a solver that would not answer.
      //
      // A diagnosis is unusable only when no unknowns were declared, and
      // fc_gcs_session_create always declares them before this can be called,
      // so there is no such case to distinguish here.
      if (session->independent >= 0) {
        // The independent rows have no redundant or conflicting tags.
        // Exclude every parameter from rank analysis only. initSolution
        // still partitions the original driving equations and solves them.
        session->system.declareDrivenParams(session->parameters);
        session->system.diagnose();
        GCS::VEC_pD none;
        session->system.declareDrivenParams(none);
      } else {
        session->system.diagnose();
      }
      session->diagnosed = true;
    }

    GCS::VEC_I conflicting;
    GCS::VEC_I redundant;
    session->system.getConflicting(conflicting);
    session->system.getRedundant(redundant);

    if (out_dofs != nullptr) {
      *out_dofs = session->independent >= 0 ? session->independent : session->system.dofsNumber();
    }
    if (out_conflicting_count != nullptr) {
      *out_conflicting_count = static_cast<int32_t>(conflicting.size());
    }
    if (out_redundant_count != nullptr) {
      *out_redundant_count = static_cast<int32_t>(redundant.size());
    }

    // Tags were set to the constraint's own index plus one, so what comes back
    // names the constraint a person wrote rather than a row of a matrix.
    size_t written = 0;
    size_t total = 0;
    for (const GCS::VEC_I *group : {&conflicting, &redundant}) {
      for (int tag : *group) {
        ++total;
        if (out_blamed != nullptr && written < capacity) {
          out_blamed[written++] = tag - 1;
        }
      }
    }
    if (out_blamed_count != nullptr) {
      *out_blamed_count = total;
    }
    return FC_GCS_SUCCESS;
  } catch (const std::exception &) {
    return FC_GCS_STD_EXCEPTION;
  } catch (...) {
    return FC_GCS_UNKNOWN_EXCEPTION;
  }
}

extern "C" int32_t fc_gcs_session_prepare(FcGcsSession *handle) noexcept {
  if (handle == nullptr) {
    return FC_GCS_INVALID_INPUT;
  }
  try {
    Session *session = reinterpret_cast<Session *>(handle);
    if (!session->diagnosed || session->prepared) {
      return FC_GCS_INVALID_INPUT;
    }
    // diagnose() has already populated the rank information, so
    // initSolution() partitions the system without running it a second time.
    if (!session->stationary) session->system.initSolution();
    session->prepared = true;
    return FC_GCS_SUCCESS;
  } catch (const std::exception &) {
    return FC_GCS_STD_EXCEPTION;
  } catch (...) {
    return FC_GCS_UNKNOWN_EXCEPTION;
  }
}

extern "C" int32_t fc_gcs_session_move(FcGcsSession *handle,
                                       size_t constraint_index, double x,
                                       double y) noexcept {
  if (handle == nullptr || !std::isfinite(x) || !std::isfinite(y)) {
    return FC_GCS_INVALID_INPUT;
  }
  Session *session = reinterpret_cast<Session *>(handle);
  if (!session->prepared || !session->drag_target || constraint_index != session->drag_index) {
    return FC_GCS_INVALID_INPUT;
  }
  session->drag_target[0] = x;
  session->drag_target[1] = y;
  return FC_GCS_SUCCESS;
}

// A hard target is appropriate only if both coordinates are reachable.
// Solve J dx = -error with a minimum norm step. A lost pivot, unsupported
// equation or unreachable target leaves the original soft drag untouched.
// Rebuild at every step, always starting at press, independent of frame rate.
extern "C" int32_t fc_gcs_session_preview(const FcGcsSession *handle, double x, double y,
                                           double *out, size_t count) noexcept {
  const auto *session = reinterpret_cast<const Session *>(handle);
  if (!session || !session->prepared || !session->drag_target || !out ||
      !std::isfinite(x) || !std::isfinite(y) || count != session->parameters.size()) {
    return FC_GCS_INVALID_INPUT;
  }
  if (session->preview.rules.empty()) return FC_GCS_NOT_CONVERGED;
  try {
    auto rules = session->preview.rules;
    rules[session->drag_index].value = x;
    rules[session->drag_index].value2 = y;
    Eigen::Map<Eigen::VectorXd> guess(out, count);
    session->preview.seed(session->drag_index, x, y, out);
    // Angles are in radians. A change of one short arc sweep can already
    // reverse it. Prefer moving its centre over turning its two end radii.
    Eigen::VectorXd mobility = Eigen::VectorXd::Ones(count);
    const size_t first_arc = count - 3 * session->arcs.size();
    for (size_t r = first_arc; r < count; r += 3) {
      const double sweep = std::abs(out[r + 2] - out[r + 1]);
      mobility[r + 1] = mobility[r + 2] = std::min(1., sweep * .05);
    }
    const auto &preview = session->preview;
    const Supports support{preview.circles.data(), static_cast<int>(preview.circles.size()),
                           preview.arcs.data(), static_cast<int>(session->points.size() * 2),
                           preview.reference.data()};
    std::vector<double> errors;
    errors.reserve(count);
    for (int step = 0; step < 9; ++step) {
      Matrix jt;
      errors.clear();
      if (linearize(out, session->points.size(), session->circles.size(),
                    session->preview.arcs.data(), session->preview.arcs.size(),
                    rules.data(), rules.size(), jt, &support, &errors) < 0) break;
      Eigen::Map<const Eigen::VectorXd> residual(errors.data(), errors.size());
      if (!residual.allFinite()) break;
      if (residual.cwiseAbs().maxCoeff() < 1.e-10) return FC_GCS_SUCCESS;
      jt = mobility.asDiagonal() * jt;
      Matrix gram = jt.transpose() * jt;
      Eigen::SimplicialLLT<Matrix> factor(gram);
      if (factor.info() != Eigen::Success) break;
      guess -= mobility.asDiagonal() * (jt * factor.solve(residual));
      if (!guess.allFinite()) break;
    }
    return FC_GCS_NOT_CONVERGED;
  } catch (...) {
    return FC_GCS_UNKNOWN_EXCEPTION;
  }
}

extern "C" int32_t fc_gcs_session_solve(FcGcsSession *handle) noexcept {
  if (handle == nullptr) {
    return FC_GCS_INVALID_INPUT;
  }
  try {
    Session *session = reinterpret_cast<Session *>(handle);
    if (!session->prepared) {
      return FC_GCS_INVALID_INPUT;
    }
    if (session->stationary) return FC_GCS_SUCCESS;
    ++native_solves;
    const int status = session->system.solve();
    if (status == GCS::Failed || status == GCS::SuccessfulSolutionInvalid) {
      return FC_GCS_NOT_CONVERGED;
    }
    session->system.applySolution();
    return status == GCS::Success ? FC_GCS_SUCCESS : FC_GCS_CONVERGED;
  } catch (const std::exception &) {
    return FC_GCS_STD_EXCEPTION;
  } catch (...) {
    return FC_GCS_UNKNOWN_EXCEPTION;
  }
}

extern "C" int32_t fc_gcs_session_state(const FcGcsSession *handle, double *out,
                                        size_t count) noexcept {
  if (handle == nullptr || (count > 0 && out == nullptr)) {
    return FC_GCS_INVALID_INPUT;
  }
  const Session *session = reinterpret_cast<const Session *>(handle);
  if (count != session->points.size() * 2) {
    return FC_GCS_INVALID_INPUT;
  }
  // An empty vector may return null from data(). No bytes need copying, so do
  // not make the zero-point contract depend on a C library accepting a null
  // pointer for a zero-length memcpy.
  if (count > 0) {
    std::memcpy(out, session->state.data(), count * sizeof(double));
  }
  return FC_GCS_SUCCESS;
}

extern "C" int32_t fc_gcs_session_radii(const FcGcsSession *handle, double *out,
                                        size_t count) noexcept {
  if (handle == nullptr || (count > 0 && out == nullptr)) {
    return FC_GCS_INVALID_INPUT;
  }
  const Session *session = reinterpret_cast<const Session *>(handle);
  if (count != session->circles.size()) {
    return FC_GCS_INVALID_INPUT;
  }
  if (count > 0) {
    std::memcpy(out, session->circles.front().rad, count * sizeof(double));
  }
  return FC_GCS_SUCCESS;
}

extern "C" int32_t fc_gcs_session_arc_parameters(const FcGcsSession *handle,
                                                  double *out, size_t count) noexcept {
  const auto *session = reinterpret_cast<const Session *>(handle);
  if (!session || count != session->arcs.size() || (count && !out)) {
    return FC_GCS_INVALID_INPUT;
  }
  if (count > 0) {
    std::memcpy(out, session->arcs.front().rad, 3 * count * sizeof(double));
  }
  return FC_GCS_SUCCESS;
}

// Answered by the shared library, not by this shim.
//
// A string compiled in here would go on saying "FreeCAD 1.0.1" beside a
// library built from anything at all, which is exactly the substitution the
// packaging gate exists to catch. Asking the library means the answer arrives
// through the same dynamic link everything else does, and a library that
// cannot answer does not load.
extern "C" const char *fc_planegcs_provenance(void);

extern "C" const char *fc_gcs_provenance(void) noexcept {
  return fc_planegcs_provenance();
}

extern "C" uint64_t fc_gcs_native_solves(void) noexcept { return native_solves; }

extern "C" uint64_t fc_gcs_native_sessions(void) noexcept {
  return native_sessions;
}

extern "C" uint64_t fc_gcs_native_live_sessions(void) noexcept {
  return native_live_sessions;
}
