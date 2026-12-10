use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("Waritsuke").qml_file("qml/main.qml"))
        .qt_module("Gui")
        .qt_module("Quick")
        .qt_module("Widgets")
        .qt_module("Svg")
        .files(["src/view.rs", "src/document.rs", "src/paint.rs", "src/editor.rs"])
        .cpp_file("cpp/paint.cpp")
        .cpp_file("cpp/widget.cpp")
        .cpp_file("cpp/editor.cpp")
        .build();
}
