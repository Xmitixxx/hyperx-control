use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "hyperx-control-dev",
    about = "Aperçu et émulation des casques HyperX"
)]
struct Args {
    /// Nom du casque détecté à simuler.
    #[arg(long, default_value = "HyperX Cloud Alpha Wireless")]
    model: String,
    /// Image locale de remplacement (PNG ou JPEG).
    #[arg(long)]
    image: Option<PathBuf>,
    #[arg(long, hide = true)]
    screenshot: Option<PathBuf>,
}

fn main() -> eframe::Result {
    let args = Args::parse();
    hyperx_control::ui::run_preview(args.model, args.image, args.screenshot)
}
