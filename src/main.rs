mod entry;
mod scanner;
mod repository;
mod backup;
mod manifest;
mod cli;
mod config;
mod restore;

fn main() {
    cli::run();
}
