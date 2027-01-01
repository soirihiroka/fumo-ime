use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=ORT_INCLUDE");
    let include = PathBuf::from(
        env::var_os("ORT_INCLUDE")
            .expect("Set ORT_INCLUDE to the directory containing the official ORT 1.29 headers"),
    );
    let header = include.join("onnxruntime_c_api.h");
    println!("cargo:rerun-if-changed={}", include.display());
    bindgen::Builder::default()
        .header(header.to_str().unwrap())
        .allowlist_type("OrtApiBase")
        .allowlist_var("ORT_API_VERSION")
        .generate_comments(false)
        .layout_tests(false)
        .generate()
        .expect("generate ORT bindings")
        .write_to_file(PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("ort.rs"))
        .unwrap();
}
