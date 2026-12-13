//! agentwm's shell (crates/agentwm-shell). Usage: agentwm-shell [--log PATH]
//! `--log` writes a line each time it draws, for tests.

fn main() {
    let mut options = agentwm_shell::Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--log" => options.log = args.next(),
            other => {
                eprintln!("agentwm-shell: unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    agentwm_shell::run(options);
}
