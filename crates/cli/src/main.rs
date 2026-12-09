//! `inkveil` command-line interface.

mod seal_cmd;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Context;
use clap::{Parser, Subcommand, ValueEnum};
use inkveil_core::branding;
use inkveil_core::veil::{self, FontChoice, SubstituteRange, VeilOptions, VeilStatus};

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

#[derive(Debug, Clone, Copy, ValueEnum)]
enum FontArg {
    /// Noto Serif if the document's body font is a serif, else Noto Sans.
    Auto,
    /// Noto Sans.
    Sans,
    /// Noto Serif.
    Serif,
}

#[derive(Debug, clap::Args)]
struct VeilArgs {
    /// The .docx file to veil. It is never modified.
    input: PathBuf,

    /// Where to write the veiled copy [default: <name>.veiled.docx].
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Replace the output file if it exists.
    #[arg(short, long)]
    force: bool,

    /// Bundled font to re-font the document with.
    #[arg(long, value_enum, default_value_t = FontArg::Auto)]
    font: FontArg,

    /// Private Use Area range for substitutes, e.g. E000-EFFF.
    #[arg(long, value_name = "START-END", value_parser = parse_range, conflicts_with = "shuffle")]
    range: Option<(u32, u32)>,

    /// Use a shuffle of the document's own characters instead of the Private
    /// Use Area (fallback for viewers that mishandle it; cannot be re-veiled).
    #[arg(long)]
    shuffle: bool,

    /// Sprinkle invisible zero-width characters through the text.
    #[arg(long)]
    noise: bool,

    /// Add a visible "not licensed for AI processing" notice to the footer.
    #[arg(long)]
    notice: bool,

    /// Keep title, subject, keywords, description and the thumbnail.
    #[arg(long)]
    keep_metadata: bool,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Write a cipher-font veiled copy to `<name>.veiled.docx`.
    Veil(VeilArgs),
    /// Report whether a .docx is already veiled.
    Inspect {
        /// The .docx file to inspect.
        input: PathBuf,
    },
    /// Encrypt a file into `<file>.sealed` (age format). With no -r/-R,
    /// asks for a passphrase.
    Seal(seal_cmd::SealArgs),
    /// Decrypt a `.sealed` file to a plaintext copy.
    Unseal(seal_cmd::UnsealArgs),
    /// Unseal to a private temporary copy, open it, and reseal it when you
    /// are done.
    Edit(seal_cmd::EditArgs),
    /// Show a sealed (or plain) .docx as text, without writing it to disk.
    View(seal_cmd::ViewArgs),
    /// Generate a new post-quantum key pair.
    Keygen(seal_cmd::KeygenArgs),
    /// Print the public key(s) of a private key file.
    Pubkey {
        /// The private key file.
        key_file: PathBuf,
    },
}

fn parse_hex(s: &str) -> Result<u32, String> {
    let s = s.trim();
    let s = s
        .strip_prefix("U+")
        .or_else(|| s.strip_prefix("u+"))
        .or_else(|| s.strip_prefix("0x"))
        .unwrap_or(s);
    u32::from_str_radix(s, 16).map_err(|_| format!("{s:?} is not a hexadecimal codepoint"))
}

fn parse_range(s: &str) -> Result<(u32, u32), String> {
    let (a, b) = s
        .split_once('-')
        .ok_or_else(|| "expected START-END, e.g. E000-EFFF".to_owned())?;
    Ok((parse_hex(a)?, parse_hex(b)?))
}

fn veil_cmd(args: VeilArgs) -> anyhow::Result<()> {
    let range = match (args.shuffle, args.range) {
        (true, _) => SubstituteRange::Shuffle,
        (false, Some((start, end))) => SubstituteRange::PrivateUse { start, end },
        (false, None) => SubstituteRange::default(),
    };
    let opts = VeilOptions {
        font: match args.font {
            FontArg::Auto => FontChoice::Auto,
            FontArg::Sans => FontChoice::Sans,
            FontArg::Serif => FontChoice::Serif,
        },
        range,
        zero_width_noise: args.noise,
        ai_notice: args.notice,
        strip_metadata: !args.keep_metadata,
    };
    let (out, report) = veil::veil_file(&args.input, args.output.as_deref(), &opts, args.force)
        .with_context(|| format!("could not veil {}", args.input.display()))?;

    println!(
        "{} {}",
        if report.reveiled {
            "Re-veiled"
        } else {
            "Veiled"
        },
        out.display()
    );
    println!(
        "  {} characters substituted ({} distinct), font {:?}",
        report.characters_veiled, report.distinct_characters, report.font_family
    );
    let styles: Vec<&str> = report.styles.iter().map(|s| s.subfamily()).collect();
    println!("  embedded styles: {}", styles.join(", "));
    match &report.original_font {
        Some(f) => println!(
            "  note: the document now uses {} instead of {f}, so it will look a little different",
            report.base.display_name()
        ),
        None => println!(
            "  note: the document now uses {}, so it may look a little different",
            report.base.display_name()
        ),
    }
    if report.metadata_fields_cleared > 0 || report.thumbnail_removed {
        println!(
            "  cleared {} metadata field(s){}",
            report.metadata_fields_cleared,
            if report.thumbnail_removed {
                " and the page thumbnail"
            } else {
                ""
            }
        );
    }
    for w in &report.warnings {
        println!("  warning: {w}");
    }
    println!(
        "Veil is friction, not encryption: OCR, screenshots and reversing the embedded font still reveal the text."
    );
    Ok(())
}

fn inspect_cmd(input: PathBuf) -> anyhow::Result<()> {
    let data =
        std::fs::read(&input).with_context(|| format!("could not read {}", input.display()))?;
    match veil::inspect_docx(&data)? {
        VeilStatus::NotVeiled => println!("{}: not veiled", input.display()),
        VeilStatus::Veiled { font_family, base } => println!(
            "{}: veiled with {font_family:?} (based on {})",
            input.display(),
            base.display_name()
        ),
    }
    Ok(())
}

fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Command::Veil(args) => veil_cmd(args),
        Command::Inspect { input } => inspect_cmd(input),
        Command::Seal(args) => seal_cmd::seal_cmd(args),
        Command::Unseal(args) => seal_cmd::unseal_cmd(args),
        Command::Edit(args) => seal_cmd::edit_cmd(args),
        Command::View(args) => seal_cmd::view_cmd(args),
        Command::Keygen(args) => seal_cmd::keygen_cmd(args),
        Command::Pubkey { key_file } => seal_cmd::pubkey_cmd(&key_file),
    }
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

    #[test]
    fn ranges_parse() {
        assert_eq!(parse_range("E000-EFFF"), Ok((0xE000, 0xEFFF)));
        assert_eq!(parse_range("U+F100-U+F8FF"), Ok((0xF100, 0xF8FF)));
        assert!(parse_range("E000").is_err());
        assert!(parse_range("zz-E000").is_err());
    }
}
