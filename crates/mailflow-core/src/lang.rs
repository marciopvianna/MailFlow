//! Idioma dos poucos textos que nascem no backend e aparecem fora da janela:
//! diálogos do sistema, notificações, página de volta do login, leia-me do
//! backup e a citação das respostas (ADR 0029). As mensagens de erro ficam em
//! português e a interface as traduz.

use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Lang {
    #[default]
    Pt,
    En,
    Es,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

impl Lang {
    /// Escolhe o texto deste idioma.
    pub fn pick<T>(self, pt: T, en: T, es: T) -> T {
        match self {
            Lang::Pt => pt,
            Lang::En => en,
            Lang::Es => es,
        }
    }

    pub fn code(self) -> &'static str {
        self.pick("pt", "en", "es")
    }

    pub fn parse(s: &str) -> Lang {
        match s {
            "en" => Lang::En,
            "es" => Lang::Es,
            _ => Lang::Pt,
        }
    }
}

/// Idioma em uso neste processo.
pub fn lang() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::En,
        2 => Lang::Es,
        _ => Lang::Pt,
    }
}

pub fn set_lang(l: Lang) {
    CURRENT.store(l.pick(0, 1, 2), Ordering::Relaxed);
}

/// O texto no idioma em uso.
pub fn tr<T>(pt: T, en: T, es: T) -> T {
    lang().pick(pt, en, es)
}
