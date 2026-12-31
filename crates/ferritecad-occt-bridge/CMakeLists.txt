# SPDX-License-Identifier: MIT
#
# The C++ side of the Open CASCADE adapter.
#
# Built as a static library and linked into the Rust binary together with the
# pinned static Open CASCADE toolkits. See docs/build-occt.md.
#
# Static was not the first choice. A shared shim needs __declspec(dllexport) on
# Windows or it exports nothing and the Rust link fails with LNK2019, and then
# its DLL has to be findable at run time on a platform with no RPATH. A static
# shim has neither problem on any platform.

cmake_minimum_required(VERSION 3.16)
# macOS product policy: one arm64 image, no Intel/universal delivery.
# Keep this before project(), which initializes the compiler and ABI checks.
if(CMAKE_SYSTEM_NAME STREQUAL "Darwin" OR
   (NOT CMAKE_SYSTEM_NAME AND CMAKE_HOST_SYSTEM_NAME STREQUAL "Darwin"))
  if(NOT CMAKE_OSX_ARCHITECTURES)
    set(CMAKE_OSX_ARCHITECTURES arm64 CACHE STRING "FerriteCAD macOS architecture" FORCE)
  endif()
  if(NOT CMAKE_OSX_ARCHITECTURES STREQUAL "arm64")
    message(FATAL_ERROR "FerriteCAD macOS supports only arm64 (Apple Silicon); Intel/universal builds are unsupported")
  endif()
endif()

project(ferritecad_occt_bridge LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

# Load the module targets, including the dependencies used by STEP and XDE.
# Module discovery does not make every toolkit in those modules a direct link.
find_package(OpenCASCADE REQUIRED COMPONENTS
  FoundationClasses
  ModelingData
  ModelingAlgorithms
  Visualization
  ApplicationFramework
  DataExchange
)

# Link only the toolkits the bridge uses directly. The static link also needs
# their transitive toolkit dependencies, including those of STEP and XDE.
set(_occt_link_libs
  TKernel TKMath TKG3d TKGeomBase TKBRep TKTopAlgo
  TKPrim TKBO TKFillet TKOffset TKHLR TKMesh TKShHealing
  TKLCAF TKXSBase TKDESTEP TKXCAF
)
foreach(_occt_lib IN LISTS _occt_link_libs)
  if(NOT TARGET "${_occt_lib}")
    message(FATAL_ERROR "Required Open CASCADE toolkit ${_occt_lib} is unavailable.")
  endif()
endforeach()

# The package declaration and imported target types must agree. On Windows a
# .lib can be an import library, so its extension alone proves nothing.
if(DEFINED OpenCASCADE_BUILD_SHARED_LIBS AND OpenCASCADE_BUILD_SHARED_LIBS)
  message(FATAL_ERROR
    "Open CASCADE declares shared libraries. Rebuild with "
    "-DBUILD_LIBRARY_TYPE=Static and reinstall.")
endif()
if(DEFINED OpenCASCADE_LIBRARY_TYPE AND
   NOT OpenCASCADE_LIBRARY_TYPE STREQUAL "Static")
  message(FATAL_ERROR
    "Open CASCADE declares ${OpenCASCADE_LIBRARY_TYPE}, not Static. "
    "Rebuild with -DBUILD_LIBRARY_TYPE=Static.")
endif()

# Imported target interfaces are the pinned OCCT build's own dependency map.
# Postorder is reversed so an archive appears before the archives it needs.
function(_collect_occt_toolkit toolkit)
  get_property(_seen GLOBAL PROPERTY FCAD_OCCT_SEEN)
  if(toolkit IN_LIST _seen)
    return()
  endif()
  if(NOT TARGET "${toolkit}")
    message(FATAL_ERROR "Required Open CASCADE toolkit ${toolkit} is unavailable.")
  endif()
  get_target_property(_type "${toolkit}" TYPE)
  if(NOT _type STREQUAL "STATIC_LIBRARY")
    message(FATAL_ERROR
      "Open CASCADE toolkit ${toolkit} is ${_type}, not static. "
      "Rebuild with -DBUILD_LIBRARY_TYPE=Static.")
  endif()
  set_property(GLOBAL APPEND PROPERTY FCAD_OCCT_SEEN "${toolkit}")
  get_target_property(_deps "${toolkit}" INTERFACE_LINK_LIBRARIES)
  foreach(_dep IN LISTS _deps)
    if(TARGET "${_dep}" AND _dep MATCHES "^TK")
      _collect_occt_toolkit("${_dep}")
    endif()
  endforeach()
  set_property(GLOBAL APPEND PROPERTY FCAD_OCCT_POSTORDER "${toolkit}")
endfunction()
foreach(_occt_lib IN LISTS _occt_link_libs)
  _collect_occt_toolkit("${_occt_lib}")
endforeach()
get_property(_occt_static_link_libs GLOBAL PROPERTY FCAD_OCCT_POSTORDER)
list(REVERSE _occt_static_link_libs)

add_library(ferritecad_occt_bridge STATIC src/bridge.cpp src/scale.cpp tests/step_document.cpp
  tests/shape_session.cpp)
if(FCAD_MEMORY_STRESS)
  target_compile_definitions(ferritecad_occt_bridge PRIVATE FCAD_MEMORY_STRESS)
endif()

target_include_directories(ferritecad_occt_bridge PUBLIC include)
if(OpenCASCADE_INCLUDE_DIR)
  target_include_directories(ferritecad_occt_bridge
    PRIVATE ${OpenCASCADE_INCLUDE_DIR})
elseif(OpenCASCADE_INCLUDE_DIRS)
  target_include_directories(ferritecad_occt_bridge
    PRIVATE ${OpenCASCADE_INCLUDE_DIRS})
else()
  message(FATAL_ERROR "Open CASCADE package reported no include directory.")
endif()
target_link_directories(ferritecad_occt_bridge PRIVATE ${OpenCASCADE_LIBRARY_DIR})
target_link_libraries(ferritecad_occt_bridge PRIVATE ${_occt_static_link_libs})

# What the Rust build script needs and cannot discover for itself.
#
# The name carries the configuration because a multi-config generator evaluates
# these expressions once per configuration, and one file cannot hold two
# answers.
#
# `occt_libraries` is the static dependency closure in linker order.
string(REPLACE ";" "," _occt_libs_csv "${_occt_static_link_libs}")
set(_rust_occt_library_dir "${OpenCASCADE_LIBRARY_DIR}")
if(FCAD_GNU_LIBM)
  include("${CMAKE_CURRENT_SOURCE_DIR}/system-math.cmake")
  occt_bind_system_math("${_occt_static_link_libs}" _rust_occt_library_dir)
endif()
file(GENERATE
  OUTPUT "${CMAKE_BINARY_DIR}/ferritecad-bridge-info-$<CONFIG>.txt"
  CONTENT "occt_library_dir=${_rust_occt_library_dir}\nocct_version=${OpenCASCADE_VERSION}\nocct_libraries=${_occt_libs_csv}\nbridge_dir=$<TARGET_FILE_DIR:ferritecad_occt_bridge>\nconfiguration=$<CONFIG>\ngenerator=${CMAKE_GENERATOR}\ncxx_compiler_id=${CMAKE_CXX_COMPILER_ID}\ncxx_compiler_version=${CMAKE_CXX_COMPILER_VERSION}\ncxx_compiler_target=${CMAKE_CXX_COMPILER_TARGET}\ncxx_flags=${CMAKE_CXX_FLAGS}\ncxx_flags_release=${CMAKE_CXX_FLAGS_RELEASE}\n")

# Optional native geometry and exchange regression, independent of the viewer.
add_executable(ferritecad_scale_test EXCLUDE_FROM_ALL tests/scale.cpp)
target_include_directories(ferritecad_scale_test PRIVATE
  ${OpenCASCADE_INCLUDE_DIR} ${OpenCASCADE_INCLUDE_DIRS})
target_link_libraries(ferritecad_scale_test PRIVATE ferritecad_occt_bridge)
if(FCAD_MEMORY_STRESS)
  target_compile_definitions(ferritecad_scale_test PRIVATE FCAD_MEMORY_STRESS)
endif()
