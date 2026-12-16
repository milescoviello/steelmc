use std::io::{self, Write};
use std::process::ExitCode;
use steelmc_devices::{System, cli};
use steelmc_hid::Hidraw;

fn main() -> ExitCode {
    let (mut out, mut err) = (io::stdout().lock(), io::stderr().lock());
    let status = cli::main_with(
        std::env::args_os(),
        &System::here(),
        Hidraw::open,
        std::thread::sleep,
        &mut out,
        &mut err,
        &mut io::stdin().lock(),
    );
    let _ = out.flush();
    ExitCode::from(u8::try_from(status).unwrap_or(1))
}
