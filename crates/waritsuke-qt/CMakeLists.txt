# C++（Qt 6・CMake）から Waritsuke の Qt の層を使うための入口。
#
#   find_package(Qt6 REQUIRED COMPONENTS Core Gui Qml Quick Widgets Svg)
#   add_subdirectory(<waritsuke>/crates/waritsuke-qt waritsuke)
#   target_link_libraries(app PRIVATE Waritsuke::Qt)
#
# Waritsuke::Qt をリンクすると、次が使える。
#   - QML：`import Waritsuke` の `TypesetView`・`TypesetDocument`。
#   - C++：`#include <waritsuke-qt/src/document.cxxqt.h>` の `TypesetDocument`、
#          `#include <waritsuke-qt/cpp/widget.h>` の `waritsuke::TypesetWidget`。
#
# Rust のクレートは Corrosion（cxx-qt-cmake が取ってくる）で cargo を呼んでビルドする。cxx-qt-cmake が
# 手元に入っていれば（find_package(CxxQt)）それを使い、なければ FetchContent で取ってくる。
cmake_minimum_required(VERSION 3.24)

if(NOT TARGET Qt6::Core)
    find_package(Qt6 REQUIRED COMPONENTS Core Gui Qml Quick Widgets Svg)
endif()

find_package(CxxQt QUIET)
if(NOT CxxQt_FOUND)
    include(FetchContent)
    FetchContent_Declare(
        CxxQt
        GIT_REPOSITORY https://github.com/KDAB/cxx-qt-cmake.git
        GIT_TAG 0.10.0
        GIT_SHALLOW TRUE
    )
    FetchContent_MakeAvailable(CxxQt)
endif()

set(_waritsuke_export "${CMAKE_CURRENT_BINARY_DIR}/cxxqt")
cxx_qt_import_crate(
    MANIFEST_PATH "${CMAKE_CURRENT_LIST_DIR}/Cargo.toml"
    CRATES waritsuke-qt
    CRATE_TYPES staticlib
    CXX_QT_EXPORT_DIR "${_waritsuke_export}"
    QT_MODULES Qt6::Core Qt6::Gui Qt6::Qml Qt6::Quick Qt6::Widgets Qt6::Svg
)
# CMake の側の名前は `waritsuke_qt`（ライブラリの名前）だが、cxx-qt-build はパッケージの名前（`waritsuke-qt`）で
# 書き出すクレートを決め、`crates/waritsuke-qt/` に書き出す。cxx-qt-cmake が読む `crates/waritsuke_qt/` へ写す。
corrosion_set_env_vars(waritsuke_qt "CXX_QT_EXPORT_CRATE_waritsuke-qt=1")
add_custom_command(TARGET cargo-build_waritsuke_qt POST_BUILD
    COMMAND "${CMAKE_COMMAND}" -E copy_directory
        "${_waritsuke_export}/crates/waritsuke-qt" "${_waritsuke_export}/crates/waritsuke_qt"
    VERBATIM)

cxx_qt_import_qml_module(waritsuke_qml
    URI "Waritsuke"
    SOURCE_CRATE waritsuke_qt
)

add_library(waritsuke_qt_cpp INTERFACE)
target_link_libraries(waritsuke_qt_cpp INTERFACE waritsuke_qt waritsuke_qml)
add_library(Waritsuke::Qt ALIAS waritsuke_qt_cpp)
