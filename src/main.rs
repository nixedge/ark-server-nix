fn main() {
    if let Err(error) = arkctl::run() {
        eprintln!("arkctl: {error}");
        std::process::exit(1);
    }
}
