use std::process::ExitCode;

fn main() -> ExitCode {
    let status = apex_oled::daemon::service::main_with(std::env::args_os());
    ExitCode::from(u8::try_from(status).unwrap_or(1))
}
