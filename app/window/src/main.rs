//! A window with a view in it and nothing around it: the library's own program.

fn main() -> std::process::ExitCode {
    bramble_window::run(bramble_window::Program::plain())
}
