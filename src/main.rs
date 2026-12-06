fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = ehiko::cli::run(argv) {
        eprintln!("ehiko: {}", ehiko::guide::friendly(&e.to_string()));
        std::process::exit(1);
    }
}
