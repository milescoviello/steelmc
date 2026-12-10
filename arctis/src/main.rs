use std::io::{self, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let (mut out, mut err) = (io::stdout().lock(), io::stderr().lock());
    let status =
        arctis::cli::main_with(std::env::args_os(), arctis::Arctis::open, &mut out, &mut err, &mut io::stdin().lock());
    let _ = out.flush();
    ExitCode::from(u8::try_from(status).unwrap_or(1))
}
