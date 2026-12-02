//! The hub's feature flags (docs/flags.md). What each flag reads as is
//! bise_proto::flags::resolve over bise_home::flags's reads (`BISE_FLAG`,
//! his config.toml's `[flags]`). Read once at boot, before any client:
//! sb-core gets `Input::Flags` (it decides what a flag gates,
//! hub/flags.bend), the prompts of each REPL read [`Shell::flags_on`].
//! A flip of config.toml takes a hub restart (`bise restart`).

use super::Shell;
use crate::core::Input;
use bise_home::flags::Raw;
use bise_proto::flags::{self, Flag, Inputs};

/// The flags on, from what the files and the env say.
pub(crate) fn on_of(raw: &Raw) -> Vec<Flag> {
    flags::on(&Inputs::read(raw.env.as_deref(), raw.config.clone()))
}

impl Shell {
    /// At boot, before any client: the flags as the files say now.
    pub(super) fn start_flags(&mut self) {
        let raw = bise_home::flags::read(&self.opts.home, bise_home::env::test_setting(bise_home::flags::ENV_VAR));
        let on = on_of(&raw);
        self.step(Input::Flags { on: on.iter().map(|f| f.name().to_string()).collect() });
    }

    /// The flags on now (the prompts of a REPL that starts).
    pub(super) fn flags_on(&self) -> Vec<Flag> {
        if self.hub.tasks_on() {
            vec![Flag::Tasks]
        } else {
            vec![]
        }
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
        assert_eq!(on_of(&raw), vec![Flag::Tasks], "his config.toml");
        raw.env = Some("tasks=off".into());
        assert_eq!(on_of(&raw), vec![], "BISE_FLAG over config.toml");
    }
}
