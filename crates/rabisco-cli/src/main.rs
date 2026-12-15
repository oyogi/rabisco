//! the command line on its own, for development and benchmarks: the app's
//! binary runs the same subcommands as `rabisco <command>`.

fn main() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    rabisco_cli::main_with(&args, None)
}
