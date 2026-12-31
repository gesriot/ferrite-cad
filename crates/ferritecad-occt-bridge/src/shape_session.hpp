// SPDX-License-Identifier: MIT
#pragma once

#include "ferritecad_occt.h"
#include <TopoDS_Shape.hxx>
#include <gp_Ax1.hxx>
#include <TopTools_IndexedMapOfShape.hxx>
#include <atomic>
#include <cmath>
#include <optional>
#include <unordered_map>
#include <vector>

namespace ferritecad {
inline std::atomic<size_t> live_buffers{0};
inline thread_local int64_t thread_live_buffers = 0;
struct BufferLifetime {
  BufferLifetime() {
    live_buffers.fetch_add(1, std::memory_order_relaxed);
    ++thread_live_buffers;
  }
  BufferLifetime(const BufferLifetime &) = delete;
  BufferLifetime &operator=(const BufferLifetime &) = delete;
  ~BufferLifetime() {
    live_buffers.fetch_sub(1, std::memory_order_relaxed);
    --thread_live_buffers;
  }
};

// Count actual tools. A pattern omits its seed, a Hole includes every centre.
inline bool parallel_boolean(int tools) {
  constexpr int minimum_tools = 8;
  return tools >= minimum_tools;
}

// Compare the offset boundary with the source before reversing the inner shell.
// The material volume alone does not identify the direction of a closed wall.
inline bool closed_wall_offset(int shells, bool outward, double original, double offset) {
  return shells == 2 && std::isfinite(offset) && offset > 0. &&
         (outward ? offset > original : offset < original);
}

struct PassCounts {
  size_t parallel_booleans = 0;
  size_t mesh_performs = 0;
  size_t mesh_in_parallel = 0;
  size_t bintools_writes = 0;
  size_t step_transfers = 0;
};

#ifdef FCAD_MEMORY_STRESS
// Sample between operations, after local records have left scope. The surviving
// records then correspond to the handle tables of all sessions, including workers.
inline std::atomic<size_t> live_records{0};
struct ShapeLifetime {
  ShapeLifetime() { live_records.fetch_add(1, std::memory_order_relaxed); }
  ShapeLifetime(const ShapeLifetime &) : ShapeLifetime() {}
  ~ShapeLifetime() { live_records.fetch_sub(1, std::memory_order_relaxed); }
};
#endif

struct ResultProperties {
  size_t count = 0;
  double minimum_volume = 1.;
  double volume = 0.;
  std::vector<double> member_volumes;
  bool geometry_checked = false;
  bool volumes_checked = false;
  bool valid = true;
  bool free_shapes = false;
  bool null_shape = false;
};

/// A shape the session owns, with the sub-shapes the caller may name.
struct ShapeRecord {
#ifdef FCAD_MEMORY_STRESS
  ShapeLifetime lifetime;
#endif
  std::vector<uint64_t> naming_history;
  // Only an unpublished reinforcement tool has support requirements.
  std::vector<uint64_t> rib_contacts;
  std::vector<gp_Ax1> boss_axes;
  // File entity numbers indexed by local face handle, only for Body inputs.
  std::vector<uint32_t> step_faces;
  TopTools_IndexedMapOfShape sub_shape_ids;
  std::optional<TopTools_IndexedMapOfShape> inner_edges;
  std::vector<uint64_t> naming_topology;
  bool inventory_complete = false;
  TopoDS_Shape shape;
  std::optional<ResultProperties> properties;
  std::optional<double> unrestricted_volume;

  void replace_shape(const TopoDS_Shape &replacement) {
    shape = replacement;
    properties.reset();
    inner_edges.reset();
    unrestricted_volume.reset();
  }

  /// True when the shape came back from a cache blob rather than an operation.
  ///
  /// Open CASCADE's B-Rep format stores a shape, not the history of what made
  /// it. A restored shape therefore refuses provenance queries instead of
  /// inventing an empty history.
  bool decoded = false;
  /// Identifier to sub-shape. The identifiers mean nothing outside this
  /// session, which is exactly what the Rust side promises about them.
  std::vector<TopoDS_Shape> sub_shapes;
  uint64_t remember(const TopoDS_Shape &sub) {
    const int before = sub_shape_ids.Extent();
    const int index = sub_shape_ids.Add(sub);
    if (index > before) sub_shapes.push_back(sub);
    return static_cast<uint64_t>(index - 1);
  }
};

using VolumeIntegral = double (*)(const TopoDS_Shape &);
}

struct FcOcctBytes {
  ferritecad::BufferLifetime lifetime;
  std::vector<uint8_t> data;
};

struct FcOcctMesh {
  ferritecad::BufferLifetime lifetime;
  std::vector<float> positions;
  std::vector<float> normals;
  std::vector<uint32_t> indices;
  std::vector<uint64_t> face_shapes;
  std::vector<uint32_t> face_first;
  std::vector<uint32_t> face_index_count;
  std::vector<uint32_t> edge_segments;
  std::vector<uint64_t> edge_shapes;
  std::vector<uint32_t> edge_first;
  std::vector<uint32_t> edge_segment_count;
  std::vector<uint32_t> vertex_occurrences;
  std::vector<uint64_t> vertex_shapes;
  std::vector<uint32_t> vertex_first;
  std::vector<uint32_t> vertex_occurrence_count;
};

struct FcOcctSession {
  std::unordered_map<uint64_t, ferritecad::ShapeRecord> shapes;
  ferritecad::VolumeIntegral input_integral;
  uint64_t next_shape = 1;
  ferritecad::PassCounts pass_counts;
  bool force_serial_booleans = false;
  bool force_serial_mesh = false;
  // Only the native fault-injection test installs this observer.
  void (*after_batch_mesh)(const TopoDS_Shape &) = nullptr;
};
