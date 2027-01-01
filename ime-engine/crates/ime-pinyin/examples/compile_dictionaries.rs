fn main() {
    let output = std::env::args().nth(1).expect("output directory");
    ime_pinyin::compile_bundled_dictionaries(std::path::Path::new(&output)).unwrap();
}
