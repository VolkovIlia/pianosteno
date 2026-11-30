cmake_minimum_required(VERSION 3.16)
project(pianosteno-fcitx5-addon VERSION 0.2.0 LANGUAGES CXX)

# The adapter code itself only needs C++17, but Fcitx 5.1.23 public headers use
# std::span, std::ranges and std::source_location unconditionally. The compiler
# must therefore see C++20 when this SDK is used.
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

find_package(Fcitx5Core REQUIRED)
find_package(Fcitx5Utils REQUIRED)
find_package(Threads REQUIRED)

# Fcitx5UtilsConfig exported by fcitx5 itself defines FCITX_INSTALL_* as normal
# variables pointing into the Fcitx prefix. Drop those bindings so the cache
# options below (or an explicit -D on the command line) decide where this addon
# installs. No system path is written without the user passing it.
unset(FCITX_INSTALL_ADDONDIR)
unset(FCITX_INSTALL_PKGDATADIR)
set(FCITX_INSTALL_ADDONDIR "${CMAKE_INSTALL_PREFIX}/lib/fcitx5"
    CACHE PATH "Fcitx 5 addon library directory")
set(FCITX_INSTALL_PKGDATADIR "${CMAKE_INSTALL_PREFIX}/share/fcitx5"
    CACHE PATH "Fcitx 5 package data directory")

add_library(pianosteno MODULE pianosteno.cpp engine.cpp engine_input.cpp ipc.cpp incoming.cpp)
# json.h is header-only and shared by incoming.cpp and ipc.cpp.
target_link_libraries(pianosteno PRIVATE Fcitx5::Core Fcitx5::Utils
                                          Threads::Threads)
target_include_directories(pianosteno PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}")
target_compile_options(pianosteno PRIVATE -Wall -Wextra)

set_target_properties(pianosteno PROPERTIES
    PREFIX "lib"
    OUTPUT_NAME "pianosteno"
    SKIP_BUILD_RPATH TRUE)

configure_file(pianosteno-addon.conf.in
               "${CMAKE_CURRENT_BINARY_DIR}/pianosteno.conf" @ONLY)
configure_file(pianosteno.conf.in
               "${CMAKE_CURRENT_BINARY_DIR}/pianosteno-inputmethod.conf" @ONLY)

install(TARGETS pianosteno
        LIBRARY DESTINATION "${FCITX_INSTALL_ADDONDIR}")
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/pianosteno.conf"
        DESTINATION "${FCITX_INSTALL_PKGDATADIR}/addon")
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/pianosteno-inputmethod.conf"
        DESTINATION "${FCITX_INSTALL_PKGDATADIR}/inputmethod"
        RENAME pianosteno.conf)
# Input method icons are resolved through the icon theme by name (Icon=).
install(FILES fcitx-pianosteno.svg
        DESTINATION "${CMAKE_INSTALL_PREFIX}/share/icons/hicolor/scalable/apps")
