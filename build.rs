use std::{env, fs, path::{Path, PathBuf}};

fn main() {
    let cfg = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/app.slint", cfg).expect("slint");

    winresource::WindowsResource::new()
        .set_icon("assets/whispreply.ico")
        .set("ProductName", "Whispreply")
        .set("FileDescription", "Whispreply")
        .set_manifest_file("assets/app.manifest")
        .compile()
        .expect("resources");

    for p in ["native/CMakeLists.txt", "native/engine.cpp", "assets"] {
        println!("cargo:rerun-if-changed={p}");
    }
    println!("cargo:rerun-if-env-changed=VULKAN_SDK");

    let sdk = PathBuf::from(env::var("VULKAN_SDK").expect("VULKAN_SDK must point to the Vulkan SDK (glslc + headers)"));
    // Cargo's OUT_DIR is so deep that MSVC runs into MAX_PATH; use <target>/n instead.
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let target = out.ancestors().find(|p| p.ends_with("build")).and_then(|p| p.ancestors().nth(2)).unwrap().to_path_buf();
    // Always an optimised native build, also for `cargo build` without --release.
    let dst = cmake::Config::new("native")
        .out_dir(target.join("n"))
        .generator("Ninja")
        .profile("Release")
        .static_crt(true)
        .define("CMAKE_MSVC_RUNTIME_LIBRARY", "MultiThreaded")
        .define("CMAKE_POLICY_DEFAULT_CMP0091", "NEW")
        .define("GGML_VULKAN", "ON")
        .build_target("whispreply_engine")
        .build();

    let mut libs = Vec::new();
    collect_libs(&dst.join("build"), &mut libs);
    for lib in &libs {
        println!("cargo:rustc-link-search=native={}", lib.parent().unwrap().display());
        println!("cargo:rustc-link-lib=static={}", lib.file_stem().unwrap().to_str().unwrap());
    }
    println!("cargo:rustc-link-search=native={}", sdk.join("Lib").display());
    println!("cargo:rustc-link-lib=dylib=vulkan-1");
    println!("cargo:rustc-link-lib=dylib=delayimp");
    println!("cargo:rustc-link-lib=dylib=advapi32");
    println!("cargo:rustc-link-arg-bins=/DELAYLOAD:vulkan-1.dll");
}

fn collect_libs(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            // the shader generator is a host tool with its own build tree
            if p.file_name().is_some_and(|n| n != "vulkan-shaders-gen-prefix") {
                collect_libs(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "lib") {
            out.push(p);
        }
    }
}
