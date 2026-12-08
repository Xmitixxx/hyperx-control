use anyhow::{Result, bail};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use hyperx_control::i18n;
use hyperx_control::{
    audio,
    config::{self, Profile},
    devices::{self, Alpha, AlphaSetting},
    worker,
};
use std::path::PathBuf;

#[derive(Parser)]
#[command(version, about = "Gestion des casques HyperX pour Linux")]
struct Cli {
    #[command(subcommand)]
    command: Option<Action>,
    /// Capturer l'interface et quitter (outil de vérification visuelle)
    #[arg(long, hide = true)]
    screenshot: Option<PathBuf>,
    #[arg(long, hide = true, default_value = "0")]
    page: usize,
    /// Ouvrir l'éditeur EQ pour une capture de vérification
    #[arg(long, hide = true, requires = "screenshot")]
    eq_editor: bool,
}

#[derive(Subcommand)]
enum Action {
    #[command(hide = true)]
    EqSession,
    /// Détecter les casques HyperX sans modifier leurs réglages
    Devices,
    /// État réel des appareils et diagnostics au format JSON
    Status {
        #[arg(long)]
        all: bool,
    },
    /// Contrôler le Cloud Alpha Wireless natif
    Headset {
        /// Chemin HID ; obligatoire si plusieurs casques sont présents
        #[arg(long)]
        device: Option<String>,
        #[command(subcommand)]
        setting: HeadsetAction,
    },
    /// Créer, vérifier ou appliquer un profil audio
    Profile {
        #[command(subcommand)]
        action: ProfileAction,
    },
    /// Afficher les emplacements de configuration et la règle udev
    Doctor,
}

#[derive(Subcommand)]
enum HeadsetAction {
    Status,
    Sidetone {
        #[arg(value_parser = clap::value_parser!(u8).range(0..=128))]
        level: u8,
    },
    Sleep {
        minutes: u8,
    },
    Voice {
        #[arg(value_parser = clap::value_parser!(u8).range(0..=1))]
        enabled: u8,
    },
}

#[derive(Subcommand)]
enum ProfileAction {
    Create {
        path: PathBuf,
    },
    Check {
        path: PathBuf,
    },
    /// Appliquer uniquement les volumes des entrées/sorties nommées dans le profil
    ApplyAudio {
        path: PathBuf,
    },
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{}", i18n::message(&format!("{error:#}")));
        std::process::exit(1);
    }
}

fn localized_command(mut command: clap::Command) -> clap::Command {
    if let Some(about) = command.get_about() {
        command = command.clone().about(i18n::message(&about.to_string()));
    }
    command
        .mut_args(|mut arg| {
            if let Some(help) = arg.get_help() {
                arg = arg.clone().help(i18n::message(&help.to_string()));
            }
            arg
        })
        .mut_subcommands(localized_command)
}

fn run() -> Result<()> {
    if let Ok(Some(language)) = hyperx_control::i18n::load() {
        hyperx_control::i18n::set_language(language);
    }
    let cli = Cli::from_arg_matches(&localized_command(Cli::command()).get_matches())?;
    match cli.command {
        Some(Action::EqSession) => hyperx_control::eq_session::serve()?,
        Some(Action::Devices) => println!("{}", serde_json::to_string_pretty(&devices::scan()?)?),
        Some(Action::Status { all }) => {
            let mut s = worker::gather();
            if all {
                worker::extras(&mut s);
            }
            println!("{}", serde_json::to_string_pretty(&s)?);
        }
        Some(Action::Headset { device, setting }) => {
            let devices: Vec<_> = devices::scan()?
                .into_iter()
                .filter(|d| d.native_alpha)
                .collect();
            let path = match device {
                Some(path) => path,
                None if devices.len() == 1 => devices[0].path.clone(),
                None if devices.is_empty() => {
                    bail!("Aucun Cloud Alpha Wireless natif 03f0:098d détecté.")
                }
                None => bail!("Plusieurs casques détectés : précisez --device /dev/hidrawN."),
            };
            let mut alpha = Alpha::open(&path)?;
            match setting {
                HeadsetAction::Status => {
                    println!("{}", serde_json::to_string_pretty(&alpha.refresh()?)?)
                }
                HeadsetAction::Sidetone { level } => alpha.set(AlphaSetting::Sidetone(level))?,
                HeadsetAction::Sleep { minutes } => alpha.set(AlphaSetting::Sleep(minutes))?,
                HeadsetAction::Voice { enabled } => {
                    alpha.set(AlphaSetting::VoicePrompts(enabled == 1))?
                }
            }
        }
        Some(Action::Profile { action }) => match action {
            ProfileAction::Create { path } => {
                Profile::default().save(&path)?;
                println!(
                    "{}",
                    i18n::message(&format!("Profil créé : {}", path.display()))
                );
            }
            ProfileAction::Check { path } => {
                let p = Profile::load(&path)?;
                println!("{}", i18n::message(&format!("Profil valide : {}", p.name)));
            }
            ProfileAction::ApplyAudio { path } => {
                audio::apply_profile(&Profile::load(&path)?)?;
                println!("{}", i18n::t("Volumes audio appliqués."));
            }
        },
        Some(Action::Doctor) => {
            println!(
                "{}",
                i18n::message(&format!(
                    "Configuration : {}",
                    config::config_dir()?.display()
                ))
            );
            println!(
                "{}",
                i18n::message(&format!(
                    "Règle udev pour le pilote natif :\n{}",
                    include_str!("../packaging/udev/70-hyperx-control.rules")
                ))
            );
            println!("{}", i18n::t("État détaillé : hyperx-control status --all"));
        }
        None => {
            #[cfg(feature = "gui")]
            hyperx_control::ui::run(cli.screenshot, cli.page, cli.eq_editor)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            #[cfg(not(feature = "gui"))]
            bail!(
                "Binaire sans interface graphique. Utilisez --help ou recompilez avec la fonctionnalité gui."
            );
        }
    }
    Ok(())
}
