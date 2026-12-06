//! `contracts-fmt`: rewrite loosely written contract files into canonical form.
//! See `game_contracts::fmt_cli` for usage; this binary only forwards to it.

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = game_contracts::fmt_cli::run(&args, &mut std::io::stdout(), &mut std::io::stderr());
    std::process::ExitCode::from(code)
}
