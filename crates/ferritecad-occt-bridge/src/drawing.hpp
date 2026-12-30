// SPDX-License-Identifier: MIT
#include <BRepMesh_DelabellaBaseMeshAlgo.hxx>
#include <HLRAlgo_PolyShellData.hxx>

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
    const double r = cylinder.Radius();
    if (std::hypot(a.X() - b.X(), a.Y() - b.Y()) < 1e-7) {
      emit(output, index, 4, a.X() - r, a.Y(), a.X() + r, a.Y());
      emit(output, index, 4, a.X(), a.Y() - r, a.X(), a.Y() + r);
    } else {
      emit(output, index, 4, a.X(), a.Y(), b.X(), b.Y());
    }
  }
}

FcOcctStatus project_view(const std::vector<TopoDS_Shape> &placed, int view,
                          size_t index, size_t count, FcOcctProgressFn progress,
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
  size_t segments = 0, done = 0;
  for (const auto &shell : hlr.Algo()->PolyShell())
    if (!shell.IsNull()) segments += shell->Edges().Extent();
  // Hide one segment at a time. Both halves of a partly occluded edge
  // use the same projected endpoints and complementary parameter ranges.
  for (hlr.InitHide(); hlr.MoreHide(); hlr.NextHide()) {
    if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
    if (segments && done++ % 512 == 0) {
      const double fraction = 0.2 + 0.8 * (done - 1) / segments;
      progress(output, 0.45 + 0.55 * (index + fraction) / count);
    }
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

// On perforated planes the incremental triangulator can spend seconds
// inserting the rim samples without polling the progress indicator.
constexpr int batch_holes = 16;
bool perforated_plane(const TopoDS_Face &face) {
  int wires = 0;
  for (TopExp_Explorer w(face, TopAbs_WIRE); w.More(); w.Next())
    if (++wires > batch_holes) return BRepAdaptor_Surface(face).GetType() == GeomAbs_Plane;
  return false;
}

class DrawingPlane final : public IMeshTools_MeshAlgo {
public:
  void Perform(const IMeshData::IFaceHandle &face, const IMeshTools_Parameters &params,
               const Message_ProgressRange &progress) override {
    if (perforated_plane(face->GetFace())) {
      BRepMesh_DelabellaBaseMeshAlgo plane;
      plane.Perform(face, params, progress);
    } else {
      BRepMesh_DelaunayBaseMeshAlgo plane;
      plane.Perform(face, params, progress);
    }
  }
};

class DrawingFactory final : public IMeshTools_MeshAlgoFactory {
public:
  Handle(IMeshTools_MeshAlgo) GetAlgo(GeomAbs_SurfaceType type,
                                      const IMeshTools_Parameters &params) const override {
    if (type == GeomAbs_Plane) return new DrawingPlane;
    return ferritecad::SplineMeshFactory().GetAlgo(type, params);
  }
};

// Check the actual triangulation, not just OCCT's success flag. Every
// boundary segment must have one triangle and every internal link two.
bool complete_plane(const TopoDS_Face &face, const Handle(Poly_Triangulation) &mesh,
                    const TopLoc_Location &location) {
  std::unordered_map<uint64_t, int> links;
  auto key = [](int a, int b) {
    return (uint64_t(std::min(a, b)) << 32) | uint32_t(std::max(a, b));
  };
  links.reserve(2 * static_cast<size_t>(mesh->NbTriangles()));
  for (int i = 1; i <= mesh->NbTriangles(); ++i) {
    int a, b, c;
    mesh->Triangle(i).Get(a, b, c);
    ++links[key(a, b)];
    ++links[key(b, c)];
    ++links[key(c, a)];
  }
  for (TopExp_Explorer e(face, TopAbs_EDGE); e.More(); e.Next()) {
    const auto &edge = TopoDS::Edge(e.Current());
    const auto &poly = BRep_Tool::PolygonOnTriangulation(edge, mesh, location);
    if (poly.IsNull() || poly->NbNodes() < 2) return false;
    for (int j = 2; j <= poly->NbNodes(); ++j)
      if (++links[key(poly->Node(j - 1), poly->Node(j))] != 2) return false;
  }
  return std::all_of(links.begin(), links.end(), [](const auto &link) { return link.second == 2; });
}

class DrawingIndicator final : public CancelIndicator {
public:
  DrawingIndicator(FcOcctCancelFn cancel, void *token, FcOcctProgressFn report,
                   void *output, size_t index, size_t count)
      : CancelIndicator(cancel, token), report_(report), output_(output),
        index_(index), count_(count) {}

  // OCCT serializes Show, including on parallel faces. Line emission
  // only starts after Perform has returned and all its workers have joined.
  void Show(const Message_ProgressScope &, const bool) override {
    const double fraction = GetPosition();
    if (fraction - last_ >= 0.005) {
      report_(output_, 0.45 * (index_ + fraction) / count_);
      last_ = fraction;
    }
  }

private:
  FcOcctProgressFn report_;
  void *output_;
  size_t index_, count_;
  double last_ = 0.;
};

FcOcctStatus drawing_lines(FcOcctSession *session, const FcOcctDrawingPart *parts,
                           size_t count, uint8_t *omitted, const int32_t *views, size_t view_count, double scale,
                           uint8_t sheet, FcOcctProgressFn progress,
                           FcOcctLineFn emit, void *output, FcOcctCancelFn cancel,
                           void *token, FcOcctError *error) {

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
    if (i) progress(output, 0.45 * i / count);
    auto &definition = meshes[id];
    if (definition.IsNull()) {
      const auto found = session->shapes.find(id);
      if (found == session->shapes.end()) return FC_OCCT_UNKNOWN_HANDLE;
      // A previous viewport tessellation must never change the exported drawing.
      const auto shape = BRepBuilderAPI_Copy(found->second.shape, false, false).Shape();
      // The wall left beside a thread states no continuity at its seam, and
      // such a line is drawn as a sharp edge of the part.
      BRepLib::EncodeRegularity(shape, 1.e-4);
      IMeshTools_Parameters params;
      bool dense = false;
      for (TopExp_Explorer it(shape, TopAbs_FACE); sheet && it.More() && !dense; it.Next())
        dense = perforated_plane(TopoDS::Face(it.Current()));
      const double reduction = std::clamp(1.0 / scale, 1.0, 100.0);
      params.Deflection = 0.002 * reduction;
      params.Angle = std::min(0.25, 0.05 * std::sqrt(reduction));
      const bool tube = spatial_tube(shape);
      // Keep fine detail on small parts. On perforated sheets the chord
      // budget is a tenth of the thinnest stroke, even on enlargements.
      if (dense) {
        const double paper = std::clamp(1.0 / scale, 0.02, 100.0);
        params.Deflection = 0.018 * paper;
        params.Angle = 0.5;
      }
      if (tube) {
        // Keep the chord budget below the narrowest stroke on paper.
        const double paper = std::clamp(1.0 / scale, 0.1, 10.0);
        params.Deflection = 0.02 * paper;
        params.Angle = std::clamp(0.18 * std::sqrt(paper), 0.05, 0.25);
      }
      params.InParallel = tube && !session->force_serial_mesh;
      auto triangulate = [&](bool batch) {
        BRepMesh_IncrementalMesh mesh;
        mesh.SetShape(shape);
        mesh.ChangeParameters() = params;
        Handle(BRepMesh_Context) context = new BRepMesh_Context(IMeshTools_MeshAlgoType_Watson);
        if (batch)
          context->SetFaceDiscret(new BRepMesh_FaceDiscret(new DrawingFactory));
        else
          context->SetFaceDiscret(new BRepMesh_FaceDiscret(new ferritecad::SplineMeshFactory));
        Handle(DrawingIndicator) indicator =
            new DrawingIndicator(cancel, token, progress, output, i, count);
        mesh.Perform(context, indicator->Start());
        const int bad = IMeshData_OpenWire | IMeshData_SelfIntersectingWire |
                        IMeshData_Failure | IMeshData_UnorientedWire | IMeshData_TooFewPoints;
        if (!mesh.IsDone() || (mesh.GetStatusFlags() & bad)) return false;
        for (TopExp_Explorer it(shape, TopAbs_FACE); it.More(); it.Next()) {
          if (cancelled(cancel, token)) return false;
          TopLoc_Location loc;
          const auto &face = TopoDS::Face(it.Current());
          const auto &triangles = BRep_Tool::Triangulation(face, loc);
          if (triangles.IsNull() || triangles->NbTriangles() == 0) return false;
          if (batch && perforated_plane(face) && !complete_plane(face, triangles, loc))
            return false;
        }
        return true;
      };
      bool complete = triangulate(dense);
      if (!complete && dense && !cancelled(cancel, token)) {
        BRepTools::Clean(shape);
        complete = triangulate(false);
      }
      if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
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
  if (cancelled(cancel, token)) return FC_OCCT_CANCELLED;
  if (placed.empty()) {
    write_error(error, "no complete body to draw");
    return FC_OCCT_KERNEL;
  }
  for (size_t i = 0; i < view_count; ++i) {
    progress(output, 0.45 + 0.55 * i / view_count);
    const auto status = project_view(placed, views[i], i, view_count, progress,
                                     emit, output, cancel, token);
    if (status != FC_OCCT_OK) return status;
  }
  return FC_OCCT_OK;
}
} // namespace
