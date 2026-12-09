//! `inkveil` command-line interface.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use inkveil_core::{branding, Error};

#[derive(Debug, Parser)]
#[command(
    name = "inkveil",
    version = inkveil_core::VERSION,
    about = "Protect Word documents from AI access. Fully offline."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Encrypt a file into `<file>.sealed` (age format).
    Seal { input: PathBuf },
    /// Decrypt a `.sealed` file.
    Unseal { input: PathBuf },
    /// Write a cipher-font veiled copy to `<name>.veiled.docx`.
    Veil { input: PathBuf },
    /// Generate a new age identity.
    Keygen,
}

fn run(cli: Cli) -> anyhow::Result<()> {
    let feature = match cli.command {
        Command::Seal { .. } => "seal",
        Command::Unseal { .. } => "unseal",
        Command::Veil { .. } => "veil",
        Command::Keygen => "keygen",
    };
    Err(Error::NotImplemented(feature).into())
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{}: error: {err:#}", branding::APP_NAME.to_lowercase());
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
