# SPDX-License-Identifier: MIT
cmake_minimum_required(VERSION 3.20)
project(occt_cache_compiler LANGUAGES CXX)

# Use the same generator and compiler selection as the subsequent OCCT configure.
if("$ENV{ImageOS}" STREQUAL "" OR CMAKE_CXX_COMPILER_VERSION STREQUAL "")
  message(FATAL_ERROR "The OCCT cache key requires the runner image and C++ compiler version")
endif()
set(compiler "${CMAKE_CXX_COMPILER_ID}-${CMAKE_CXX_COMPILER_VERSION}")
file(APPEND "$ENV{GITHUB_OUTPUT}"
  "toolchain=$ENV{ImageOS}-${compiler}\n"
  "compiler=${CMAKE_CXX_COMPILER_ID} ${CMAKE_CXX_COMPILER_VERSION}\n")
message(STATUS "OCCT cache toolchain: $ENV{ImageOS}-${compiler}")
