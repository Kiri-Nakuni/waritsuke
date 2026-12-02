# C++ から Waritsuke の Qt の層を使う例。リポジトリの根で：
#
#   cmake -S crates/waritsuke-qt/examples/cpp -B build/cpp -G Ninja
#   cmake --build build/cpp
#   build/cpp/waritsuke-widgets tests/fixtures/sample-tate.tex
#   build/cpp/waritsuke-quick tests/fixtures/sample-tate.tex
cmake_minimum_required(VERSION 3.24)
project(waritsuke_cpp_examples LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 REQUIRED COMPONENTS Core Gui Qml Quick Widgets)
add_subdirectory(../.. waritsuke)

# Widgets：TypesetDocument を作り、waritsuke::TypesetWidget で描く。
add_executable(waritsuke-widgets widgets.cpp)
target_link_libraries(waritsuke-widgets PRIVATE Waritsuke::Qt Qt6::Widgets)

# QML：自分の QML から `import Waritsuke` の TypesetView を使う。
add_executable(waritsuke-quick quick.cpp)
qt_add_resources(waritsuke-quick quick_qml PREFIX "/" FILES quick.qml)
target_link_libraries(waritsuke-quick PRIVATE Waritsuke::Qt Qt6::Quick)
