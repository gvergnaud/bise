//! The window's feature flags (docs/flags.md): a fact of the machine, not
//! of a hub, so the core reads it itself. At its first tick it reads
//! bise_home::flags::on (`BISE_FLAG`, his config.toml's `[flags]`, each
//! flag's default) and sends `CoreEv::Flags` once; a flip of
//! config.toml takes an app restart, as the hub's (`bise restart`).

use bise_proto::core_ev::CoreEv;

use super::Core;

impl Core {
    /// The first tick: the flags to the window, once.
    pub(super) fn tick_flags(&mut self) {
        if std::mem::replace(&mut self.flags_sent, true) {
            return;
        }
        let on = bise_home::flags::on(&bise_home::Home::from_env(), bise_home::env::test_setting(bise_home::flags::ENV_VAR));
        self.ev(CoreEv::Flags { on });
    }
}
