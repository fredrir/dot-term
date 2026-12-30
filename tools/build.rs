fn main() {
    println!(
        "cargo:rustc-env=DOT_TERM_TARGET={}",
        std::env::var("TARGET").unwrap()
    );
}
