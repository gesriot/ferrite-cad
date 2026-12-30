// SPDX-License-Identifier: MIT
// Called only inside guarded(). The caller owns all line storage.
namespace {
gp_Ax2 drawing_frame(int view) {
  const gp_Pnt origin(0, 0, 0);
  switch (view) {
    case 0: return gp_Ax2(origin, gp_Dir(0, -1, 0), gp::DX());
    case 1: return gp_Ax2(origin, gp::DZ(), gp::DX());
    case 2: return gp_Ax2(origin, gp::DX(), gp::DY());
    default: return gp_Ax2(origin, gp_Dir(1, -1, 1), gp_Dir(1, 1, 0));
  }
}

// A round-over is also a cylinder. Only a full revolution gets an axis.
void drawing_axes(const TopoDS_Shape &shape, const gp_Ax2 &frame,
                  size_t index, FcOcctLineFn emit, void *output) {
  gp_Trsf projection;
  projection.SetTransformation(gp_Ax3(frame));
  for (TopExp_Explorer it(shape, TopAbs_FACE); it.More(); it.Next()) {
    const BRepAdaptor_Surface surface(TopoDS::Face(it.Current()));
    if (surface.GetType() != GeomAbs_Cylinder ||
        surface.LastUParameter() - surface.FirstUParameter() < 6.283185307 - 1e-7)
      continue;
    const auto cylinder = surface.Cylinder();
    auto at = [&](double v) {
      return cylinder.Location().Translated(gp_Vec(cylinder.Axis().Direction()) * v)
                                .Transformed(projection);
    };
    const auto a = at(surface.FirstVParameter()), b = at(surface.LastVParameter());
    const double r = cylinder.Radius() * 1.15;
    if (std::hypot(a.X() - b.X(), a.Y() - b.Y()) < 1e-7) {
      emit(output, index, 4, a.X() - r, a.Y(), a.X() + r, a.Y());
      emit(output, index, 4, a.X(), a.Y() - r, a.X(), a.Y() + r);
    } else {
      emit(output, index, 4, a.X(), a.Y(), b.X(), b.Y());
    }
  }
}

FcOcctStatus project_view(const std::vector<TopoDS_Shape> &placed, int view, size_t index,
                          FcOcctLineFn emit, void *output, FcOcctCancelFn cancel, void *token) {
  if (view < 0 || view > 3) return FC_OCCT_INVALID_INPUT;
  const auto frame = drawing_frame(view);
  HLRBRep_PolyAlgo hlr;
  hlr.Projector(HLRAlgo_Projector(frame));
  for (const auto &shape : placed) {
    if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
    hlr.Load(shape);
    drawing_axes(shape, frame, index, emit, output);
  }
  if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
  hlr.Update();
  // Hide one segment at a time. Both halves of a partly occluded edge
  // use the same projected endpoints and complementary parameter ranges.
  for (hlr.InitHide(); hlr.MoreHide(); hlr.NextHide()) {
    if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
    HLRAlgo_EdgeStatus status;
    TopoDS_Shape source;
    bool regular, smooth, outline, internal;
    const auto &points = hlr.Hide(status, source, regular, smooth, outline, internal);
    if (smooth && !outline && !internal) continue;
    const int kind = regular && !outline && !internal ? 2 : 0;
    const auto a = points.PntP12D(), delta = points.PntP22D() - a;
    auto line = [&](int style, double start, double end) {
      const auto p = a + delta * start, q = a + delta * end;
      emit(output, index, style, p.X(), p.Y(), q.X(), q.Y());
    };
    HLRAlgo_EdgeIterator ranges;
    double start, end;
    float t0, t1;
    for (ranges.InitVisible(status); ranges.MoreVisible(); ranges.NextVisible()) {
      ranges.Visible(start, t0, end, t1);
      line(kind, start, end);
    }
    for (ranges.InitHidden(status); ranges.MoreHidden(); ranges.NextHidden()) {
      ranges.Hidden(start, t0, end, t1);
      line(kind + 1, start, end);
    }
  }
  return FC_OCCT_OK;
}

// A closed section swept along a spatial curve (including a helical
// turn) needs a dense mesh in both directions. Exclude planar paths
// and straight generators, even on a face trimmed by a later operation.
bool spatial_tube(const TopoDS_Shape &shape) {
  for (TopExp_Explorer it(shape, TopAbs_FACE); it.More(); it.Next()) {
    TopLoc_Location location;
    auto surface = BRep_Tool::Surface(TopoDS::Face(it.Current()), location);
    if (auto trim = Handle(Geom_RectangularTrimmedSurface)::DownCast(surface))
      surface = trim->BasisSurface();
    if (auto patch = Handle(Geom_BSplineSurface)::DownCast(surface)) {
      if ((patch->IsUClosed() && !planar_row(*patch, true)) ||
          (patch->IsVClosed() && !planar_row(*patch, false))) return true;
    }
  }
  return false;
}

FcOcctStatus drawing_lines(FcOcctSession *session, const FcOcctDrawingPart *parts,
                           size_t count, uint8_t *omitted, const int32_t *views, size_t view_count, double scale,
                           FcOcctLineFn emit, void *output, FcOcctCancelFn cancel,
                           void *token, FcOcctError *error) {
  Handle(CancelIndicator) indicator = new CancelIndicator(cancel, token);
  std::map<uint64_t, TopoDS_Shape> meshes;
  std::set<uint64_t> incomplete;
  std::vector<TopoDS_Shape> placed;
  for (size_t i = 0; i < count; ++i) {
    if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
    const auto id = parts[i].shape;
    omitted[i] = 0;
    if (incomplete.count(id)) {
      omitted[i] = 1;
      continue;
    }
    auto &definition = meshes[id];
    if (definition.IsNull()) {
      const auto found = session->shapes.find(id);
      if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
      // A previous viewport tessellation must never change the exported drawing.
      const auto shape = BRepBuilderAPI_Copy(found->second.shape, false, false).Shape();
      // The wall left beside a thread states no continuity at its seam, and
      // such a line is drawn as a sharp edge of the part.
      BRepLib::EncodeRegularity(shape, 1.e-4);
      BRepMesh_IncrementalMesh mesh;
      mesh.SetShape(shape);
      auto &params = mesh.ChangeParameters();
      const double reduction = std::clamp(1.0 / scale, 1.0, 100.0);
      params.Deflection = 0.002 * reduction;
      params.Angle = std::min(0.25, 0.05 * std::sqrt(reduction));
      const bool tube = spatial_tube(shape);
      if (tube) {
        // Keep the chord budget below the narrowest stroke on paper.
        const double paper = std::clamp(1.0 / scale, 0.1, 10.0);
        params.Deflection = 0.02 * paper;
        params.Angle = std::clamp(0.18 * std::sqrt(paper), 0.05, 0.25);
      }
      params.InParallel = tube && !session->force_serial_mesh;
      Handle(BRepMesh_Context) context = new BRepMesh_Context(IMeshTools_MeshAlgoType_Watson);
      context->SetFaceDiscret(new BRepMesh_FaceDiscret(new ferritecad::SplineMeshFactory));
      mesh.Perform(context, indicator->Start());
      if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
      const int bad = IMeshData_OpenWire | IMeshData_SelfIntersectingWire |
                      IMeshData_Failure | IMeshData_UnorientedWire | IMeshData_TooFewPoints;
      bool complete = mesh.IsDone() && !(mesh.GetStatusFlags() & bad);
      for (TopExp_Explorer it(shape, TopAbs_FACE); complete && it.More(); it.Next()) {
        TopLoc_Location loc;
        const auto &triangles = BRep_Tool::Triangulation(TopoDS::Face(it.Current()), loc);
        complete = !triangles.IsNull() && triangles->NbTriangles() > 0;
      }
      if (!complete) {
        omitted[i] = 1;
        incomplete.insert(id);
        continue;
      }
      definition = shape;
    }
    const double *m = parts[i].rows;
    gp_Trsf location;
    location.SetValues(m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7],
                       m[8], m[9], m[10], m[11]);
    placed.push_back(definition.Moved(TopLoc_Location(location)));
  }
  if (placed.empty()) {
    write_error(error, "no complete body to draw");
    return FC_OCCT_KERNEL;
  }
  for (size_t i = 0; i < view_count; ++i) {
    const auto status = project_view(placed, views[i], i, emit, output, cancel, token);
    if (status != FC_OCCT_OK) return status;
  }
  return FC_OCCT_OK;
}
} // namespace
