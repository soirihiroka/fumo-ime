// Build-time generator only; the input engine is a library.
#[cfg(feature = "kotlin-experiment")]
mod kotlin_experiment;

fn main() {
    #[cfg(feature = "kotlin-experiment")]
    if std::env::args().nth(1).as_deref() == Some("kotlin-experiment") {
        use clap::Parser;
        let args = kotlin_experiment::Args::parse_from(
            std::iter::once("fumo-bindgen kotlin-experiment".to_owned())
                .chain(std::env::args().skip(2)),
        );
        if let Err(error) = kotlin_experiment::run(args) {
            eprintln!("{error:?}");
            std::process::exit(1);
        }
        return;
    }
    uniffi::uniffi_bindgen_main();
}
