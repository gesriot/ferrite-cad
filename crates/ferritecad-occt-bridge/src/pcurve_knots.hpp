// SPDX-License-Identifier: MIT
#pragma once

#include <Geom2d_BSplineCurve.hxx>
#include <Geom2d_OffsetCurve.hxx>
#include <Geom2d_TrimmedCurve.hxx>
#include <Precision.hxx>
#include <ShapeUpgrade_FaceDivide.hxx>
#include <ShapeUpgrade_ShapeDivideContinuity.hxx>
#include <ShapeUpgrade_SplitCurve2dContinuity.hxx>
#include <ShapeUpgrade_WireDivide.hxx>
#include <Standard_Failure.hxx>
#include <algorithm>

namespace ferritecad {

// Split a 2D curve where its third derivative jumps.
//
// OCCT 8.0.2 removes a knot that is not needed, but keeps the old index of the
// last one. It then skips the next knot, and after two removals it reads past
// the end of the array. Its 3D curve and surface versions correct the index.
// Remove such knots here first, so that OCCT finds none.
class SplitPcurve final : public ShapeUpgrade_SplitCurve2dContinuity {
public:
  SplitPcurve() {
    SetCriterion(GeomAbs_C3);
    SetTolerance(Precision::PConfusion());
  }

  void Compute() override {
    auto curve = myCurve;
    int smooth = 3;
    for (;;) {
      if (const auto trim = Handle(Geom2d_TrimmedCurve)::DownCast(curve)) {
        curve = trim->BasisCurve();
      } else if (const auto offset = Handle(Geom2d_OffsetCurve)::DownCast(curve)) {
        // OCCT asks for one more derivative of the basis of an offset.
        curve = offset->BasisCurve();
        smooth = 4;
      } else {
        break;
      }
    }
    if (const auto spline = Handle(Geom2d_BSplineCurve)::DownCast(curve))
      remove_smooth_knots(*spline, std::max(0, spline->Degree() - smooth));
    ShapeUpgrade_SplitCurve2dContinuity::Compute();
  }

private:
  // Removing one knot can make another one removable.
  void remove_smooth_knots(Geom2d_BSplineCurve &spline, int multiplicity) const {
    const double first = mySplitValues->First() + Precision::PConfusion();
    const double last = mySplitValues->Last() - Precision::PConfusion();
    for (bool changed = true; changed;) {
      changed = false;
      for (int i = spline.LastUKnotIndex() - 1; i > spline.FirstUKnotIndex(); --i) {
        if (spline.Knot(i) <= first || spline.Knot(i) >= last ||
            spline.Multiplicity(i) <= multiplicity) continue;
        try {
          changed |= spline.RemoveKnot(i, multiplicity, Precision::PConfusion());
        } catch (const Standard_Failure &) {
          // OCCT keeps a knot it cannot remove and splits the curve there.
        }
      }
    }
  }
};

class DivideSmooth final : public ShapeUpgrade_ShapeDivideContinuity {
public:
  explicit DivideSmooth(const TopoDS_Shape &shape) : ShapeUpgrade_ShapeDivideContinuity(shape) {
    SetSurfaceCriterion(GeomAbs_C3);
    SetBoundaryCriterion(GeomAbs_C3);
    SetTolerance(1e-7);
  }

protected:
  Handle(ShapeUpgrade_FaceDivide) GetSplitFaceTool() const override {
    auto face = ShapeUpgrade_ShapeDivideContinuity::GetSplitFaceTool();
    face->GetWireDivideTool()->SetSplitCurve2dTool(new SplitPcurve);
    return face;
  }
};

} // namespace ferritecad
