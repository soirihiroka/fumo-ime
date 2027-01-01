fn main() {
    let output = std::env::args().nth(1).expect("output directory");
    ime_emoji::compile_expression_indexes(std::path::Path::new(&output)).unwrap();
}
