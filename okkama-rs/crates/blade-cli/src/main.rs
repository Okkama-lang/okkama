use std::process::ExitCode;

use blade::Cli;

fn main() -> ExitCode {
    let cli = Cli::new(okkama_build_info::arguments::text());
    let cmd = cli.command();
    cmd.execute()
}
