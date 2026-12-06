//! `game-client`: print an event log as readable lines.
//! See `game_client::cli` for usage; this binary only forwards to it.

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = game_client::cli::run(&args, &mut std::io::stdout(), &mut std::io::stderr());
    std::process::ExitCode::from(code)
}
