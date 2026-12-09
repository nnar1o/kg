#[path = "../tui/mod.rs"]
mod tui;

fn main() {
    std::process::exit(tui::main_entry());
}
