mod backup;
mod cli;
mod config;
mod entry;
mod manifest;
mod repository;
mod restore;
mod scanner;

fn main() {
    if let Err(e) = cli::run() {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
}
