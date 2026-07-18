use std::process::ExitCode;

use clap::Parser;

mod api;
mod cli;
mod commands;
mod error;
mod input;
mod output;
mod queries;

use cli::Cli;
use output::Output;

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let output = Output::from_cli(cli.output, cli.json);

    match commands::run(cli, &output).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.is_broken_pipe() => ExitCode::SUCCESS,
        Err(error) => {
            output.print_error(&error);
            ExitCode::from(error.exit_code())
        }
    }
}
