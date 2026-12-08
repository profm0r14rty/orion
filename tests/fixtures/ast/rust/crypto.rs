// rsa::Rsa::generate(2048) in a comment, kept as a migration reminder.
use rsa::Rsa;

const NOTE: &str = "rsa::Rsa::generate(2048)";

fn make_key() -> Rsa {
    Rsa::generate(2048)
}

fn log_key() {
    record("rsa::Rsa::generate(2048)");
}
