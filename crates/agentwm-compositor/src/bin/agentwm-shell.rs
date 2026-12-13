//! agentwm's shell (crates/agentwm-shell). Usage: agentwm-shell [--log PATH] [--gallery NAME X,Y]
//! `--log` writes a line each time it draws, for tests.
//! `--gallery NAME X,Y` shows a gallery of components laid out from (X, Y) instead of the
//! islands, to set them beside the kit's site: `buttons`.

fn main() {
    let mut options = agentwm_shell::Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--log" => options.log = args.next(),
            "--gallery" => {
                let name = args.next().unwrap_or_default();
                let at = args.next().unwrap_or_default();
                let at: Vec<f32> = at.split(',').filter_map(|v| v.parse().ok()).collect();
                options.gallery = Some((
                    name,
                    [
                        at.first().copied().unwrap_or(0.0),
                        at.get(1).copied().unwrap_or(0.0),
                    ],
                ));
            }
            other => {
                eprintln!("agentwm-shell: unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    agentwm_shell::run(options);
}
