fn main() {
    let mut arguments = std::env::args().skip(1);
    let locale = arguments.next().expect("locale");
    let output = arguments.next().expect("output file");
    let locale: ime_core::Locale = locale.parse().expect("valid locale");
    let bytes = ime_latin::compile_packed_dictionary(&locale);
    let path = std::path::Path::new(&output);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let temporary = path.with_extension("writing");
    std::fs::write(&temporary, &bytes).unwrap();
    std::fs::rename(temporary, path).unwrap();
    println!("{locale}\t{}", bytes.len());
}
