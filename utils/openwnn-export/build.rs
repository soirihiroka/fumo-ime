use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=OPENWNN_SOURCE");
    let root = PathBuf::from(env::var_os("OPENWNN_SOURCE").expect("Run utils/import_openwnn.py"));
    let reader = root.join("libwnnDictionary");
    let headers = reader.join("include");
    println!("cargo:rerun-if-changed={}", root.display());

    let mut build = cc::Build::new();
    build.include(&reader).include(&headers).warnings(false);
    for file in [
        "ndcommon", "ndfdic", "ndbdic", "nj_str", "ndrdic", "neapi", "ndldic", "necode", "ndapi",
    ] {
        build.file(reader.join("engine").join(format!("{file}.c")));
    }
    build
        .file(root.join("libwnnJpnDic/WnnJpnDic.c"))
        .compile("openwnn");

    // Generate ABI declarations from the same pinned headers used by the C reader.
    bindgen::Builder::default()
        .clang_arg(format!("-I{}", headers.display()))
        .header_contents("reader.h", r#"
            #include "nj_lib.h"
            #include "nj_ext.h"
            #include "nj_dic.h"
            extern NJ_UINT8 *dic_data[NJ_MAX_DIC], *con_data[1], dic_type[NJ_MAX_DIC];
            extern NJ_UINT32 dic_size[NJ_MAX_DIC];
            NJ_INT16 search_node(NJ_SEARCH_CONDITION *, NJ_SEARCH_LOCATION_SET *);
        "#)
        .allowlist_var("NJ_(MAX_(DIC|LEN|RESULT_LEN)|CUR_(OP|MODE)_.*|RULE_TYPE_FTOB)|dic_(data|size|type)|con_data")
        .allowlist_function("njx_(init|search_word|get_(word|stroke|candidate))|njd_r_get_(connect|count)|search_node")
        .derive_default(true)
        .generate().expect("OpenWnn bindings")
        .write_to_file(PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("reader.rs")).unwrap();
}
