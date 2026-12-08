use hyperx_control::notifications::{self, Alert};

fn main() -> anyhow::Result<()> {
    if let Some(language) = hyperx_control::i18n::load()? {
        hyperx_control::i18n::set_language(language);
    }
    notifications::send(
        "Exemple de notification",
        &Alert {
            level: 10,
            band: 1,
            remaining: Some(90),
        },
        true,
    )
}
