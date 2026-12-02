//! The hub's feature flags (docs/flags.md): bise_home::flags::on (`BISE_FLAG`,
//! his config.toml's `[flags]`, each flag's default). Read once at boot, before any client:
//! sb-core gets `Input::Flags` (it decides what a flag gates,
//! hub/flags.bend), the prompts of each REPL read [`Shell::flags_on`].
//! A flip of config.toml takes a hub restart (`bise restart`).

use super::Shell;
use crate::core::Input;
use bise_proto::flags::Flag;

impl Shell {
    /// At boot, before any client: the flags as the files say now.
    pub(super) fn start_flags(&mut self) {
        let on = bise_home::flags::on(&self.opts.home, bise_home::env::test_setting(bise_home::flags::ENV_VAR));
        self.step(Input::Flags { on: on.iter().map(|f| f.name().to_string()).collect() });
    }

    /// The flags on now (the prompts of a REPL that starts): the hub's,
    /// their one owner (Hub::flags_on).
    pub(super) fn flags_on(&self) -> Vec<Flag> {
        self.hub.flags_on()
    }
}
