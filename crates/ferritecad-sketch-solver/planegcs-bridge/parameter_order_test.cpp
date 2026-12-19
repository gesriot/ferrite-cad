// SPDX-License-Identifier: MIT
//
// Put small C++ allocations in three address ranges. The former point, arc
// and dimension buffers for this sketch land in distinct ranges, regardless
// of heap history. Use ordinary malloc blocks so the shared library can free
// anything that crosses its boundary with the same runtime.
#include <algorithm>
#include <cstdlib>
#include <functional>
#include <new>

namespace {
constexpr size_t slots = 32;
constexpr size_t block = 256;
thread_local void *pool[3 * slots];
thread_local size_t base[3];
thread_local size_t used[3];
thread_local bool active;
}  // namespace

extern "C" void order_begin(size_t points, size_t arcs, size_t values) {
  if (active || points >= 3 || arcs >= 3 || values >= 3 ||
      points == arcs || arcs == values || points == values) {
    std::abort();
  }
  for (auto &p : pool) {
    p = std::malloc(block);
    if (!p) {
      std::abort();
    }
  }
  std::sort(pool, pool + 3 * slots, std::less<void *>());
  std::fill_n(used, 3, 0);
  base[0] = points * slots;
  base[1] = arcs * slots;
  base[2] = values * slots;
  active = true;
}

extern "C" unsigned order_end() {
  active = false;
  for (auto p : pool) {
    std::free(p);
  }
  return (used[0] ? 1u : 0u) | (used[1] ? 2u : 0u) | (used[2] ? 4u : 0u);
}

void *operator new(size_t size) {
  if (active && size <= block) {
    // The old buffers held 16 coordinates, one FcGcsArc and two values.
    // The bridge still allocates the points, arc and 19 unknown pointers.
    // Use the pointer table in the third range too. The shared library
    // can have its own allocator, so we cannot count on its small requests.
    const bool dimension = size == 2 * sizeof(double) || size == 19 * sizeof(double *);
    const size_t group = dimension ? 2 : size >= 16 * sizeof(double) ? 0 : 1;
    if (used[group] < slots) {
      const size_t index = base[group] + used[group]++;
      void *p = pool[index];
      pool[index] = nullptr;
      return p;
    }
  }
  if (void *p = std::malloc(size ? size : 1)) {
    return p;
  }
  throw std::bad_alloc();
}

void operator delete(void *p) noexcept { std::free(p); }
void operator delete(void *p, size_t) noexcept { std::free(p); }
