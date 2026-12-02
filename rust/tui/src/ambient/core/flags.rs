//! The window's feature flags (docs/flags.md): a fact of the machine, not
//! of a hub, so the core reads it itself. At its first tick it reads
//! bise_home::flags (`BISE_FLAG`, his config.toml's `[flags]`), resolves
//! them with bise_proto::flags and sends `CoreEv::Flags` once; a flip of
//! config.toml takes an app restart, as the hub's (`bise restart`).

use bise_home::flags::Raw;
use bise_proto::core_ev::CoreEv;
use bise_proto::flags::{self, Flag, Inputs};

use super::Core;

/// The flags on, from what the files and the env say.
pub(super) fn on_of(raw: &Raw) -> Vec<Flag> {
    flags::on(&Inputs::read(raw.env.as_deref(), raw.config.clone()))
}

impl Core {
    /// The first tick: the flags to the window, once.
    pub(super) fn tick_flags(&mut self) {
        if std::mem::replace(&mut self.flags_sent, true) {
            return;
        }
        let raw = bise_home::flags::read(&bise_home::Home::from_env(), bise_home::env::test_setting(bise_home::flags::ENV_VAR));
        self.ev(CoreEv::Flags { on: on_of(&raw) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasks_is_off_unless_config_or_env_turn_it_on() {
        let mut raw = Raw::default();
        assert_eq!(on_of(&raw), vec![], "its default: off");
        raw.config.insert("tasks".into(), true);
        assert_eq!(on_of(&raw), vec![Flag::Tasks]);
        raw.env = Some("tasks=off".into());
        assert_eq!(on_of(&raw), vec![], "BISE_FLAG over config.toml");
    }
}
