# SPDX-License-Identifier: MIT
# A Rust executable can satisfy an unversioned OCCT math reference from
# compiler_builtins before its final -lm. Bind the native archives to the
# default symbol versions of the target's libm, as a shared OCCT link would.
function(occt_bind_system_math toolkits output_var)
  set(compiler_args "")
  if(CMAKE_SYSROOT_LINK)
    list(APPEND compiler_args "--sysroot=${CMAKE_SYSROOT_LINK}")
  elseif(CMAKE_SYSROOT)
    list(APPEND compiler_args "--sysroot=${CMAKE_SYSROOT}")
  endif()
  execute_process(COMMAND "${CMAKE_CXX_COMPILER}" ${compiler_args} -print-file-name=libm.so.6
    OUTPUT_VARIABLE libm OUTPUT_STRIP_TRAILING_WHITESPACE RESULT_VARIABLE result)
  if(NOT result EQUAL 0 OR NOT EXISTS "${libm}")
    message(FATAL_ERROR "Cannot locate the target GNU libc math library: ${libm}")
  endif()
  execute_process(COMMAND "${CMAKE_NM}" -D --defined-only -P "${libm}"
    OUTPUT_VARIABLE symbols RESULT_VARIABLE result)
  if(NOT result EQUAL 0)
    message(FATAL_ERROR "Cannot read the exported math symbols in ${libm}")
  endif()
  set(directory "${CMAKE_CURRENT_BINARY_DIR}/occt-system-math")
  file(MAKE_DIRECTORY "${directory}")
  # Select the default public ABI of this particular sysroot. In particular,
  # fmod has different default versions on different glibc installations.
  string(REGEX MATCHALL "(^|\n)[a-z][a-z0-9_]*@@GLIBC_[0-9.]+" exports "${symbols}")
  if(NOT exports)
    message(FATAL_ERROR "No default GLIBC math exports found in ${libm}")
  endif()
  set(map "")
  foreach(export IN LISTS exports)
    string(STRIP "${export}" export)
    string(REPLACE "@@" ";" parts "${export}")
    list(GET parts 0 name)
    list(GET parts 1 abi)
    string(APPEND map "${name} ${name}@${abi}\n")
  endforeach()
  file(GENERATE OUTPUT "${directory}/imports.txt" CONTENT "${map}")
  set(archives "")
  set(inputs "${libm}\n")
  foreach(toolkit IN LISTS toolkits)
    set(source "$<TARGET_FILE:${toolkit}>")
    set(copy "${directory}/lib${toolkit}.a")
    add_custom_command(OUTPUT "${copy}"
      COMMAND "${CMAKE_OBJCOPY}" "--redefine-syms=${directory}/imports.txt" "${source}" "${copy}.tmp"
      COMMAND "${CMAKE_COMMAND}" -E rename "${copy}.tmp" "${copy}"
      DEPENDS "${source}" "${directory}/imports.txt" VERBATIM)
    list(APPEND archives "${copy}")
    string(APPEND inputs "${source}\n")
  endforeach()
  file(GENERATE OUTPUT "${directory}/inputs.txt" CONTENT "${inputs}")
  add_custom_target(occt_system_math DEPENDS ${archives})
  add_dependencies(ferritecad_occt_bridge occt_system_math)
  set(${output_var} "${directory}" PARENT_SCOPE)
endfunction()
