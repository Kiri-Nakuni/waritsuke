use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("Waritsuke").qml_file("qml/main.qml"))
        .qt_module("Gui")
        .qt_module("Quick")
        .files(["src/view.rs", "src/paint.rs"])
        .cpp_file("cpp/paint.cpp")
        .build();
}
