cmake_minimum_required(VERSION 3.25)
project(MSTYAUI VERSION 0.0.5.3 LANGUAGES CXX)
if(NOT WIN32 OR NOT MSVC OR NOT CMAKE_SIZEOF_VOID_P EQUAL 8)
    message(FATAL_ERROR "MSTYA SKSE requires x64 Windows MSVC ABI (clang-cl is supported)")
endif()
set(CMAKE_CXX_STANDARD 23)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_MSVC_RUNTIME_LIBRARY MultiThreadedDLL)
set(CMAKE_INTERPROCEDURAL_OPTIMIZATION OFF)
get_filename_component(MSTYA_ROOT "${CMAKE_CURRENT_LIST_DIR}/../.." ABSOLUTE)
set(MSTYA_RUST_LIB "" CACHE FILEPATH "MSVC Rust staticlib")
set(MSTYA_RUST_NATIVE_LIBS "" CACHE STRING "Native library list reported by rustc")
set(MSTYA_COMMONLIB_ROOT "" CACHE PATH "Pinned CommonLibSSE-NG source checkout")
if(NOT EXISTS "${MSTYA_RUST_LIB}" OR NOT MSTYA_RUST_NATIVE_LIBS)
    message(FATAL_ERROR "Run scripts/build-skse-linux.sh to build and configure the Rust staticlib")
endif()
add_library(mstya_rust STATIC IMPORTED GLOBAL)
set_target_properties(mstya_rust PROPERTIES IMPORTED_LOCATION "${MSTYA_RUST_LIB}")
# Keep rustc's default-library directive as a linker option, not a filename.
foreach(item IN LISTS MSTYA_RUST_NATIVE_LIBS)
    string(TOLOWER "${item}" item_lower)
    if(item_lower STREQUAL "/defaultlib:msvcrt")
        target_link_options(mstya_rust INTERFACE "/DEFAULTLIB:msvcrt")
    elseif(item MATCHES "^[A-Za-z0-9_.-]+[.]lib$")
        target_link_libraries(mstya_rust INTERFACE "${item}")
    else()
        message(FATAL_ERROR "Unexpected rustc link argument: ${item}")
    endif()
endforeach()

# First verify cross-language MSVC ABI independently of Skyrim.
add_executable(mstya-session-test tests/session_smoke.cpp)
target_include_directories(mstya-session-test PRIVATE "${MSTYA_ROOT}/include" src)
target_link_libraries(mstya-session-test PRIVATE mstya_rust)
add_executable(mstya-present-test tests/present_smoke.cpp src/present.cpp)
target_include_directories(mstya-present-test PRIVATE "${MSTYA_ROOT}/include" src)
target_link_libraries(mstya-present-test PRIVATE mstya_rust d3d11.lib dxgi.lib d3dcompiler.lib user32.lib)

# Source only: never mix a random installed CommonLib .lib and different headers.
find_package(Git REQUIRED)
execute_process(COMMAND "${GIT_EXECUTABLE}" -C "${MSTYA_COMMONLIB_ROOT}" rev-parse HEAD
    RESULT_VARIABLE git_status OUTPUT_VARIABLE commonlib_sha OUTPUT_STRIP_TRAILING_WHITESPACE)
if(NOT git_status EQUAL 0 OR NOT commonlib_sha STREQUAL "98f770bff0b3ea4e3be5be4a12b2cf385c270554")
    message(FATAL_ERROR "CommonLibSSE-NG must be pinned at v20.0.0 / 98f770b; use the dedicated dependency prefix")
endif()
set(COMMONLIB_PREBUILT OFF CACHE BOOL "Build matching source" FORCE)
set(COMMONLIB_PREBUILT_DIR "" CACHE PATH "Do not use prebuilt" FORCE)
set(COMMONLIB_ENABLE_IPO OFF CACHE BOOL "No LTCG" FORCE)
set(BUILD_TESTS OFF CACHE BOOL "No upstream tests" FORCE)
set(ENABLE_SKYRIM_SE OFF CACHE BOOL "AE only" FORCE)
set(ENABLE_SKYRIM_AE ON CACHE BOOL "AE only" FORCE)
set(ENABLE_SKYRIM_VR OFF CACHE BOOL "AE only" FORCE)
set(SKSE_SUPPORT_XBYAK OFF CACHE BOOL "No trampoline" FORCE)
set(SKSE_SUPPORT_PATCH_SAFETY OFF CACHE BOOL "No patching in this plugin" FORCE)
# Our optimized build uses the release MSVC CRT and STL ABI. vcpkg exports
# Debug and Release, but not necessarily RelWithDebInfo. Without a mapping,
# CMake can fall back to Debug (e.g. spdlogd/fmtd, iterator debug level 2).
# Set this BEFORE CommonLib calls find_package(), including transitive deps.
set(CMAKE_MAP_IMPORTED_CONFIG_RELWITHDEBINFO Release)
set(CMAKE_MAP_IMPORTED_CONFIG_MINSIZEREL Release)
# Treat third-party headers as system headers for consumers of CommonLib.
add_subdirectory("${MSTYA_COMMONLIB_ROOT}" "${CMAKE_CURRENT_BINARY_DIR}/commonlib" EXCLUDE_FROM_ALL SYSTEM)
option(MSTYA_QUIET_COMMONLIB "Suppress warnings in upstream CommonLib translation units" ON)
if(CMAKE_CXX_COMPILER_ID MATCHES "Clang")
    if(MSTYA_QUIET_COMMONLIB)
        target_compile_options(CommonLibSSE PRIVATE -w)
    endif()
endif()
# The upstream helper is not necessarily defined in the parent's scope.
include("${MSTYA_COMMONLIB_ROOT}/cmake/CommonLibSSE.cmake")
add_commonlibsse_plugin(MSTYAUI
    NAME "MSTYAUI" AUTHOR "MSTYA" VERSION 0.0.5.3
    USE_ADDRESS_LIBRARY
    SOURCES src/plugin.cpp src/present.cpp)
# Explicit runtime gate also exists in SKSEPlugin_Load. Do not deploy on other versions.
target_include_directories(MSTYAUI SYSTEM BEFORE PRIVATE "${MSTYA_COMMONLIB_ROOT}/include")
target_include_directories(MSTYAUI PRIVATE "${MSTYA_ROOT}/include" src)
# CommonLib headers (including generated plugin metadata) require its PCH.
# Build a target-local PCH: the upstream one is PRIVATE and cannot be inherited.
target_precompile_headers(MSTYAUI PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/src/plugin_pch.hpp")
if(CMAKE_CXX_COMPILER_ID MATCHES "Clang")
    # CommonLib exports /Zc:preprocessor, which clang-cl ignores.
    target_compile_options(MSTYAUI PRIVATE -Wno-unused-command-line-argument)
endif()
set_source_files_properties(src/present.cpp PROPERTIES SKIP_PRECOMPILE_HEADERS ON)
target_link_libraries(MSTYAUI PRIVATE mstya_rust d3d11.lib dxgi.lib d3dcompiler.lib)
target_compile_options(MSTYAUI PRIVATE /Z7)
target_link_options(MSTYAUI PRIVATE /DEBUG:FULL /INCREMENTAL:NO)
set_target_properties(MSTYAUI PROPERTIES PREFIX "" OUTPUT_NAME "MSTYAUI")
