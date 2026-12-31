fn main() {
    let root = "../../cpp";
    cc::Build::new()
        .cpp(true)
        .std("c++20")
        .include(format!("{root}/include"))
        .file(format!("{root}/src/engine.cpp"))
        .file("native/bridge.cpp")
        .compile("qe_sim_matching");
    for path in [
        "native/bridge.cpp",
        "../../cpp/src/engine.cpp",
        "../../cpp/include/qe/matching/engine.hpp",
        "../../cpp/include/qe/matching/types.hpp",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
}
