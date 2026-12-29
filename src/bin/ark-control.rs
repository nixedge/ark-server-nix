fn main() {
    if let Err(e) = arkctl::control::main() {
        eprintln!("ark-control: {}", arkctl::redact(&e.to_string()));
        std::process::exit(1);
    }
}
