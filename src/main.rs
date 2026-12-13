mod ai;
mod markdown;
mod prompt;
mod ui;
mod worker;

use std::env;
use std::sync::mpsc;
use std::thread;

fn main() {
    let cwd = env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| ".".to_string());

    let (ui_tx, worker_rx) = mpsc::channel();
    let (worker_tx, ui_rx) = mpsc::channel();

    let worker_cwd = cwd.clone();
    thread::spawn(move || {
        worker::run_worker(worker_cwd, worker_rx, worker_tx);
    });

    if let Err(e) = ui::run_tui(cwd, ui_tx, ui_rx) {
        eprintln!("Erreur TUI : {}", e);
    }
}