# SPDX-License-Identifier: MIT
#
# The C++ side of the Open CASCADE adapter.
#
# Built as a static library that is linked into the Rust binary. The dynamic
# linking policy is about Open CASCADE, not about this shim: the shim is
# FerriteCAD's own MIT code, and OCCT stays dynamic behind it. See
# docs/build-occt.md.
#
# Static was not the first choice. A shared shim needs __declspec(dllexport) on
# Windows or it exports nothing and the Rust link fails with LNK2019, and then
# its DLL has to be findable at run time on a platform with no RPATH. A static
# shim has neither problem on any platform, and the only thing left to ship
# beside the executable is Open CASCADE itself.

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

# Link only the toolkits the bridge uses directly. Shared OCCT libraries retain
# their own runtime dependencies, including those of STEP and XDE.
set(_occt_link_libs
  TKernel TKMath TKG2d TKG3d TKGeomBase TKBRep TKGeomAlgo TKTopAlgo
  TKPrim TKBO TKBool TKShHealing TKFillet TKOffset TKMesh
  TKCDF TKLCAF TKCAF TKXSBase TKDESTEP TKXCAF
)
foreach(_occt_lib IN LISTS _occt_link_libs)
  if(NOT TARGET "${_occt_lib}")
    message(FATAL_ERROR "Required Open CASCADE toolkit ${_occt_lib} is unavailable.")
  endif()
endforeach()

# Refuse a static Open CASCADE. A static build changes the licensing,
# packaging and testing path entirely, and must not enter a release by way of
# a local experiment. An absent declaration is not accepted: that would make
# the check cosmetic on exactly the third-party package that needs it most.
set(_occt_shared_build FALSE)
if(DEFINED OpenCASCADE_BUILD_SHARED_LIBS AND OpenCASCADE_BUILD_SHARED_LIBS)
  set(_occt_shared_build TRUE)
elseif(DEFINED OpenCASCADE_BUILD_SHARED_LIBS)
  message(FATAL_ERROR
    "Static Open CASCADE is forbidden (OpenCASCADE_BUILD_SHARED_LIBS=OFF). "
    "Rebuild with -DBUILD_LIBRARY_TYPE=Shared.")
endif()
if(DEFINED OpenCASCADE_LIBRARY_TYPE)
  string(TOUPPER "${OpenCASCADE_LIBRARY_TYPE}" _occt_lib_type)
  if(_occt_lib_type STREQUAL "SHARED")
    set(_occt_shared_build TRUE)
  else()
    message(FATAL_ERROR
      "Open CASCADE must declare shared libraries, found "
      "OpenCASCADE_LIBRARY_TYPE=${OpenCASCADE_LIBRARY_TYPE}. Rebuild OCCT with "
      "-DBUILD_LIBRARY_TYPE=Shared and reinstall.")
  endif()
endif()
if(NOT _occt_shared_build)
  message(FATAL_ERROR
    "Cannot verify that Open CASCADE is shared. Its CMake package must set "
    "OpenCASCADE_BUILD_SHARED_LIBS=ON or OpenCASCADE_LIBRARY_TYPE=Shared.")
endif()

# On Unix, resolve the actual files too and reject an archive even if a package
# variable claimed the build was shared.
if(UNIX)
  foreach(_occt_lib IN LISTS _occt_link_libs)
    if(IS_ABSOLUTE "${_occt_lib}")
      set(_occt_resolved_lib "${_occt_lib}")
    else()
      unset(_occt_resolved_lib CACHE)
      find_library(_occt_resolved_lib NAMES "${_occt_lib}"
        HINTS "${OpenCASCADE_LIBRARY_DIR}" NO_DEFAULT_PATH)
    endif()
    if(NOT _occt_resolved_lib)
      message(FATAL_ERROR
        "Could not resolve OCCT toolkit ${_occt_lib} to verify linkage.")
    endif()
    if(_occt_resolved_lib MATCHES "\\.a$")
      message(FATAL_ERROR
        "Static OCCT archive resolved for ${_occt_lib}: ${_occt_resolved_lib}. "
        "Rebuild OCCT with -DBUILD_LIBRARY_TYPE=Shared.")
    endif()
  endforeach()
endif()

add_library(ferritecad_occt_bridge STATIC src/bridge.cpp)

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
target_link_libraries(ferritecad_occt_bridge PRIVATE ${_occt_link_libs})

# What the Rust build script needs and cannot discover for itself.
#
# The name carries the configuration because a multi-config generator evaluates
# these expressions once per configuration, and one file cannot hold two
# answers.
#
# `occt_libraries` is the toolkit list resolved above, so the Rust side never
# has to guess which toolkits this build of Open CASCADE actually provides.
string(REPLACE ";" "," _occt_libs_csv "${_occt_link_libs}")
file(GENERATE
  OUTPUT "${CMAKE_BINARY_DIR}/ferritecad-bridge-info-$<CONFIG>.txt"
  CONTENT "occt_library_dir=${OpenCASCADE_LIBRARY_DIR}\nocct_version=${OpenCASCADE_VERSION}\nocct_libraries=${_occt_libs_csv}\nbridge_dir=$<TARGET_FILE_DIR:ferritecad_occt_bridge>\nconfiguration=$<CONFIG>\ngenerator=${CMAKE_GENERATOR}\ncxx_compiler_id=${CMAKE_CXX_COMPILER_ID}\ncxx_compiler_version=${CMAKE_CXX_COMPILER_VERSION}\ncxx_compiler_target=${CMAKE_CXX_COMPILER_TARGET}\ncxx_flags=${CMAKE_CXX_FLAGS}\ncxx_flags_release=${CMAKE_CXX_FLAGS_RELEASE}\n")
