use clap::Parser;
use std::process::ExitCode;
use steelmc_update::real::{Real, install_root};
use steelmc_update::{Error, Options, update};

#[derive(Debug, Parser)]
#[command(name = "steelmc-update", about = "Update steelmc the way it was installed.")]
struct Args {
    /// only say whether there's an update (exit 10 if there is)
    #[arg(long)]
    check: bool,
    /// don't ask
    #[arg(long)]
    yes: bool,
    /// the app: ask for the password with pkexec
    #[arg(long, hide = true)]
    graphical: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let exe = std::env::current_exe().unwrap_or_default();
    let options = Options { check_only: args.check, yes: args.yes, graphical: args.graphical };
    match update(options, &install_root(&exe), &exe, steelmc_devices::VERSION, &mut Real::new()) {
        Ok(status) => ExitCode::from(status as u8),
        Err(Error(message)) => {
            eprintln!("steelmc-update: {message}");
            ExitCode::FAILURE
        }
    }
}
