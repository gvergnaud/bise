//! Every bise environment variable, and the environment of each bise
//! child process (issue 11).
//!
//! [`VARS`] lists every `SB_*`, `BEND_*`, `BISE_*` and `PLUGIN_*` name the
//! Rust code reads or sets, with its [`Kind`]:
//!
//! - **user**: the user may set it (`BISE_HOME`, `BISE_ASCII`, a model);
//!   it passes to every child.
//! - **internal**: bise sets it for one child (`SB_SOCKET`, `SB_AGENT`,
//!   `BEND_WORKDIR`); no bise child ever inherits it, the parent sets the
//!   ones that child needs.
//! - **test**: a knob of the tests (`SB_STATE_DIR`, `SB_EVERY_MIN_MS`),
//!   read only through [`test_setting`] (pure modules take its value as an
//!   argument). It passes to a hub (the tmux tests configure the TUI's hub
//!   through the TUI's environment; `SB_CORE_BIN` excepted), never to
//!   sb-core or a REPL.
//!
//! [`env_for`] builds a child's whole environment: the parent's minus every
//! internal (and, below a hub, every test) name, plus the parent's paths
//! ([`crate::Home::exports`], with their stamp), plus what the child needs.
//! Names not in the table (`PATH`, proxies, locale, API keys, the Bend
//! runtime's own `BEND_*` knobs) always pass. A unit test fails when a Rust
//! source names a bise variable that is not in [`VARS`]. The desktop app
//! starts its children (the core, `bise pty`) with the same rule from a
//! generated copy of the internal and test names
//! (`apps/desktop/src/main/env_vars.gen.ts`, pinned by a test here).
//!
//! Not covered: the Bend runtime's own children. An agent's bash commands
//! inherit its REPL's environment as the hub built it (that is how `sb`
//! finds `SB_SOCKET` and `SB_AGENT`), so a bise started from an agent's
//! shell (a test hub, a gate) starts with the agent's internal variables:
//! what it starts below it is clean again, through [`env_for`].

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};

/// Who may set a variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The user's setting: passes to every child.
    User,
    /// bise sets it for one child: never inherited.
    Internal,
    /// A knob of the tests: read through [`test_setting`]; passes to a hub only.
    Test,
}

/// One registered variable.
#[derive(Clone, Copy, Debug)]
pub struct Var {
    pub name: &'static str,
    pub kind: Kind,
    /// What it is, in one line.
    pub what: &'static str,
    /// A test setting that is an input of the cargo test run itself (a
    /// bench file, the sb-core the tests run), never a place: the test
    /// home (`test_home::enter`) keeps it, where it unsets the others.
    pub kept_in_tests: bool,
    /// A test setting of the voice fake that the desktop app also hands
    /// its core in an off-screen run outside test mode (childenv.ts, read
    /// from env_vars.gen.ts), never its terminal shells: so a packed app
    /// checked off-screen can dictate with the fake voice. The core's own
    /// rule stays the guard (`voice_of`: --offscreen and an isolated home,
    /// never the real mic). architect m_22561.
    pub offscreen_core: bool,
}

const fn user(name: &'static str, what: &'static str) -> Var {
    Var { name, kind: Kind::User, what, kept_in_tests: false, offscreen_core: false }
}
const fn internal(name: &'static str, what: &'static str) -> Var {
    Var { name, kind: Kind::Internal, what, kept_in_tests: false, offscreen_core: false }
}
const fn test(name: &'static str, what: &'static str) -> Var {
    Var { name, kind: Kind::Test, what, kept_in_tests: false, offscreen_core: false }
}
/// A test setting the test home keeps ([`Var::kept_in_tests`]).
const fn test_input(name: &'static str, what: &'static str) -> Var {
    Var { name, kind: Kind::Test, what, kept_in_tests: true, offscreen_core: false }
}
/// A voice-fake test setting an off-screen app's core gets ([`Var::offscreen_core`]).
const fn test_offscreen_core(name: &'static str, what: &'static str) -> Var {
    Var { name, kind: Kind::Test, what, kept_in_tests: false, offscreen_core: true }
}

/// The names of an agent's temp folder (switchboard's `tools_env::temp_env`).
pub const TEMP_NAMES: &[&str] = &["TMPDIR", "TMP", "TEMP", "TMUX_TMPDIR"];

/// The names, not bise's, that the hub sets per agent in its REPL's
/// environment: the one list of them. Its temp folder ([`TEMP_NAMES`]),
/// and a worktree task's cargo target, `<task dir>/target`
/// (`CARGO_TARGET_DIR`, switchboard's `sweep::task_target`: one target a
/// task, a clone of the gate seed, never a cold `rust/target` in the
/// worktree; disk-hygiene). They differ from agent to agent and configure
/// no MCP server, so the plugins' tools cache leaves them out of its key
/// (bend_plugins::tools_cache). A hub never inherits them ([`env_for`]).
pub const PER_CHILD_NAMES: &[&str] = &["TMPDIR", "TMP", "TEMP", "TMUX_TMPDIR", "CARGO_TARGET_DIR"];

/// Every bise variable, sorted by name.
pub const VARS: &[Var] = &[
    internal("BEND_AGENTS_MD", "the AGENTS.md section of an agent's folder (BISE-232)"),
    internal("BEND_AGENT_RUN", "an agent's run folder (approvals mode, gate file, sandbox profiles)"),
    internal("BEND_BG_DIR", "an agent's background commands' folder"),
    test("BEND_CLIPBOARD_FILE", "the tmux tests' clipboard: a copy goes to this file"),
    test("BEND_CLIPBOARD_IMAGE_FILE", "the tests' clipboard image"),
    user("BEND_CONFIG", "config.toml (a Home path, exported with its stamp)"),
    internal("BEND_CONTEXT_FILE", "an agent's context file, for its REPL"),
    internal("BEND_CONTINUE", "a REPL resumes its session"),
    internal("BEND_CRASH_NOTE", "why a REPL was restarted after a crash"),
    internal("BEND_DEBUG_DIR", "the harness session's debug folder, for its REPL"),
    internal("BEND_EXTRA_PROMPT", "an agent's role prompt file, for its REPL"),
    internal("BEND_FRESH_PROMPT", "a resumed REPL takes this start's prompt"),
    internal("BEND_HARNESS_BIN", "the bise binary a REPL starts its plugins bridge with"),
    user("BEND_IMAGE_DIR", "the image store (a Home path)"),
    test("BEND_JSRT_BIN", "the run_typescript engine bise gives its REPLs (the app root's; a test names one when its tree has none)"),
    user("BEND_LIBSSL", "a libssl.3 the runtime's TLS loads (read by wire.c): Linux's OpenSSL path; on macOS a dev build's override of the system's TLS (a signed release refuses a foreign library)"),
    user("BEND_MCP_SECRETS", "the MCP OAuth secrets folder"),
    user("BEND_MCP_STATUS", "the MCP status folder"),
    user("BEND_MEM_LIMIT_MB", "an agent's bash command is killed past this RAM per process (read by the Bend runtime; 0 = no limit)"),
    user("BEND_MODEL", "the model (after BISE_MODEL; `bise --model` sets it)"),
    user("BEND_OUT_LIMIT_MB", "an agent's bash command is stopped when its own output passes this (read by the Bend runtime; default 2048, 0 = no limit)"),
    user("BEND_PLUGINS_DATA", "the plugins' data (a Home path)"),
    user("BEND_PLUGINS_HOME", "the user's plugins folder (~/.agents/plugins)"),
    user("BEND_PLUGINS_STATE", "the plugins' enable state (a Home path)"),
    user("BEND_PROVIDER_URL", "the provider's chat completions URL"),
    internal("BEND_REPL_PORT", "a REPL's TCP port"),
    user("BEND_RUN_DIR", "per-session side channels (a Home path)"),
    user("BEND_SESSIONS_DIR", "the session logs (a Home path)"),
    internal("BEND_SESSION_FILE", "a REPL's session file"),
    user("BEND_THRESHOLD", "when the conversations compact"),
    user("BEND_TLS_CA", "extra TLS trust anchors, a PEM file, added to the system's (read by wire.c): a company's root, the tests' CA"),
    internal("BEND_TOOLS_NOTE", "whether rg and git are there, told to a REPL once"),
    internal("BEND_VIEWS_DIR", "an agent's MCP Apps views folder: the full result of each call with a view (docs/mcp-apps.md C2)"),
    internal("BEND_WIRE_DUMP", "the folder of a REPL's request ring (/debug completion)"),
    internal("BEND_WIRE_LOG", "a REPL's event log, read by the hub"),
    internal("BEND_WORKDIR", "an agent's working directory"),
    user("BISE_AGENT_MODEL", "the agents' model"),
    test_offscreen_core("BISE_AMBIENT_FAKE_VOICE", "the ambient core's fake voice: a file of words read at talk_start (harness A, ambient-qa)"),
    user("BISE_APPROVALS", "the approvals mode of this session"),
    internal("BISE_APP_ROOT", "the app root of the hub a TUI or a version switch starts"),
    user("BISE_ASCII", "ASCII-only drawing"),
    user("BISE_BROWSER", "the browser a login opens"),
    user("BISE_CHATGPT_ISSUER", "where ChatGPT's sign-in server is (the tests' fake; read below the REPLs by `bise auth token`)"),
    user("BISE_CHATGPT_SEND_HOST_ID", "send ext_agent_host_id at the ChatGPT sign-in"),
    user("BISE_CLASSIFY_MODEL", "the approvals checker's model"),
    user("BISE_CLICKS", "mouse clicks on or off, over what is detected"),
    test("BISE_COMPUTER_USE", "the computer-use program the TUI runs (the tests' fake)"),
    user("BISE_CTRL_DIGITS", "ctrl+digit keys on or off, over what is detected"),
    user("BISE_CTRL_HINTS", "the ctrl key hints"),
    test("BISE_CU_EXTENSION", "the computer-use extension's folder (tests)"),
    test("BISE_CU_HELPER", "the computer-use helper app (tests)"),
    // the desktop app's own knobs (read by its main only, never handed to its children: childenv.ts);
    // registered as test so a launch of HIS app scrubs them (desktop_try_env.his_env: real-onscreen,
    // a relaunch with BISE_DESKTOP_OFFSCREEN=1 put his window on no display)
    test("BISE_DESKTOP_BISE", "the desktop app's bise in dev or test mode (paths.ts)"),
    test("BISE_DESKTOP_HELPER", "the desktop app's native helper binary (a dev build, amb-tools' runs)"),
    test("BISE_DESKTOP_OFFSCREEN", "the desktop app placed on no display, never shown or focused (as-he-does, off-screen runs)"),
    test("BISE_DESKTOP_PTY", "the bise that runs the desktop terminal's shells in test mode"),
    test("BISE_DESKTOP_ROUTE", "the screen the desktop app's main window opens on (test mode)"),
    test("BISE_DESKTOP_SOURCEMAP", "1: the desktop build keeps source maps (the nightly's coverage map)"),
    test("BISE_DESKTOP_TEST", "1: the desktop app's test mode (off-display, no Dock icon, the harness's bise only)"),
    test("BISE_DESKTOP_TEST_APP_UPDATE", "the desktop app's fake app-update state (test mode)"),
    test("BISE_DESKTOP_TEST_CLIPBOARD", "the desktop app's fake clipboard (test mode)"),
    test("BISE_DESKTOP_TEST_CLIPBOARD_FILE", "the file the desktop app's fake clipboard writes to (test mode)"),
    test("BISE_DESKTOP_TEST_DIST_UPDATE", "the desktop app's fake release-feed state (test mode)"),
    test("BISE_DESKTOP_TEST_IDLE_FILE", "the file the desktop app reads its idle time from (test mode)"),
    test("BISE_DESKTOP_TEST_MOVE", "the desktop app's fake file move (test mode)"),
    test("BISE_DESKTOP_TEST_PICK_FILES", "the files the desktop app's fake file picker answers (test mode)"),
    test("BISE_DESKTOP_TEST_PICK_FOLDER", "the folder the desktop app's fake folder picker answers (test mode)"),
    test("BISE_DESKTOP_TEST_RESTART_LOG", "the file the desktop app logs a restart to instead of relaunching (test mode)"),
    test("BISE_DESKTOP_TEST_SAVE_TO", "where the desktop app's fake save dialog saves (test mode)"),
    test("BISE_DESKTOP_TRAY_BADGE", "the desktop app's tray-badge addon (a dev build)"),
    test("BISE_DESKTOP_UPDATE_TARGET", "the fake .app the desktop app's update swaps (test mode)"),
    test("BISE_DESKTOP_USER_DATA", "the desktop app's userData folder (test mode)"),
    test("BISE_DESKTOP_WORKSPACE", "the desktop core's workspace (test mode; '' = home)"),
    test("BISE_DETECT_KEYCHAIN", "the keychain probe's knob (tests)"),
    user("BISE_DEV", "/log outside the dev build"),
    test("BISE_DISK_FREE_GB", "the hub's free-disk reading (tests): a number fakes it, `off` reads nothing; unset = the host's volume"),
    user("BISE_DIST_URL", "the release channel's download URL"),
    test("BISE_DIST_URL_DESKTOP", "the desktop app's release channel, where its desktop.json is (tests; the core reads it, so never a BISE_DESKTOP_ name: the app keeps those)"),
    test("BISE_DIST_URL_DESKTOP_BETA", "the desktop app's beta channel, where its desktop.json is (tests; as BISE_DIST_URL_DESKTOP)"),
    user("BISE_EDITOR", "the editor a file link opens"),
    internal("BISE_EXPORTS_FOR", "the stamp of the exported Home paths"),
    // his flag overrides: a test row so a hub gets it and no sb-core, REPL or agent command inherits
    // it (architect m_65250); docs/flags.md
    test("BISE_FLAG", "feature flag overrides, 'name=on,x=off', over config.toml's [flags] (bise_home::flags)"),
    test("BISE_GITHUB_API", "the GitHub API base (tests: a stub server)"),
    user("BISE_HOME", "where bise keeps its state (~/.bise)"),
    // a test's: a hub started by the CLI or the ambient core keeps it, or
    // its home check takes the real $HOME/bise (amb-core m_8700). A Home
    // path var (Home::bise_root): every child gets it from Home::exports,
    // with its stamp, so an inherited one is dropped like the others
    test("BISE_HOME_WORKSPACE", "bise's home workspace (tests; a Home path, exported with its stamp)"),
    user("BISE_HYPERLINKS", "terminal hyperlinks on or off"),
    user("BISE_IDLE_EXIT", "how long a hub without a UI waits before it quits"),
    test_input("BISE_MARKS_BENCH", "a file to bench the marks walk on (an ignored test)"),
    test("BISE_MISTRAL_URL", "Mistral's API base for the connectors' catalog, connect and gateway calls (a fake Mistral in tests)"),
    user("BISE_MODEL", "the main model"),
    internal("BISE_MODELS_FILE", "the merged model catalog, for the REPLs"),
    user("BISE_NODE", "the Node a built-in plugin's `${BISE_NODE}` server runs on (else node >= 18 on PATH or Homebrew's)"),
    user("BISE_NO_UPDATE", "no background update check"),
    internal("BISE_ONESHOT", "a one-shot provider call's request file, for repl-live"),
    user("BISE_OPEN", "the program a link opens with"),
    test("BISE_OPENROUTER_AUTH", "where OpenRouter's login is (tests)"),
    test("BISE_OPEN_RECORD", "a file the TUI appends `preview <path>` / `reveal <path>` to instead of opening a chip's file (tests)"),
    user("BISE_OPTION_DIGITS", "read Option+digit characters as ⌥0-9 (1) or never (0), over the keyboard layout"),
    internal("BISE_OWNERS", "the agents a process belongs to (BISE-243)"),
    internal("BISE_PAGES_EXPORT", "the public pages' export folder, for the mirror command the hub runs (pages/mirror.rs)"),
    user("BISE_POINTER", "mouse pointer shapes on or off"),
    user("BISE_PREFIX", "where bise is installed (install.sh's prefix; the desktop app installs its runtime there)"),
    test("BISE_PROBATION_SECS", "a version switch's probation, 120 s (tests)"),
    test_input("BISE_PROTO_BLESS", "the generated TS tests (bise-proto's ts test, bise_home's env table) rewrite their files in apps/desktop instead of failing on stale ones"),
    user("BISE_RECYCLE_TOKENS", "context tokens an agent's REPL reads before the hub restarts it at idle (0: never)"),
    user("BISE_REDUCE_MOTION", "fewer animations"),
    test("BISE_RELEASE_CHECK_SECS", "how often the hub checks for a release (tests)"),
    test("BISE_RELEASE_LOOK_SECS", "how often a hub reads the machine's release offer, 30 s (tests)"),
    test("BISE_RELEASE_SCRIPT", "the release script the hub runs (tests)"),
    internal("BISE_RENDER", "repl-live's render mode: the .wire of a ring slot to make another provider's request body of (/debug completion <provider>, no call)"),
    internal("BISE_RENDER_OUT", "where repl-live's render mode writes the body it made"),
    internal("BISE_REPL_TOKEN", "a REPL's say-port token: a connection opens with 'hello <token>' or is refused (a fence against probes and browsers, not same-user processes)"),
    internal("BISE_ROLE", "main or agent, for a REPL's model"),
    user("BISE_SANDBOX", "0: no sandbox for the agents' commands"),
    internal("BISE_SESSION_CHOICE", "an agent's own model and effort file"),
    internal("BISE_SKILL_ROOTS", "an agent's skill folders, one <scope>=<dir> per line, set by the hub for its REPL's bridge (bend_plugins::skills::Root)"),
    user("BISE_SMALL_MODEL", "the small model"),
    user("BISE_SOUNDS_DIR", "where the voice sounds are written (a dev command)"),
    user("BISE_SOUNDS_LINE", "the voice sounds' line WAV (a dev command)"),
    user("BISE_TELEMETRY", "0: no usage counts, nothing sent (bise_usage::sharing_allowed; DO_NOT_TRACK=1 too)"),
    test("BISE_TELEMETRY_URL", "where the usage packets go (tests: a fake collector; bise_usage::endpoint)"),
    user("BISE_TERM_BG", "the terminal's background, over what is detected"),
    user("BISE_TERM_TITLE", "the terminal title on or off"),
    test("BISE_TEST_HOME", "a whole test run's jail (the desktop harness): every bise of the run refuses a workspace, state dir or BISE_HOME outside it, and his real home (test_home::jail)"),
    test("BISE_TEST_KEYCHAIN", "the throwaway keychain file every /usr/bin/security call of bise_secrets goes to; without it a test home never reaches the user's keychain"),
    test("BISE_TEST_KEYCHAIN_LOCKED", "with BISE_TEST_KEYCHAIN: the throwaway keychain answers as a locked one, security never runs (a real locked keychain prompts on his screen)"),
    user("BISE_THEME", "the theme"),
    user("BISE_UPDATE_INTERVAL", "seconds between update checks"),
    test_input("BISE_USAGE_BLESS", "bise-usage's schema test rewrites its snapshot (rust/usage/schema.json) instead of failing on a stale one"),
    user("BISE_VOICE_AEC", "0: voice without echo cancelling"),
    user("BISE_VOICE_BARGE", "1: your voice may cut the reply"),
    user("BISE_VOICE_DEBUG", "the voice mode's debug log"),
    test("BISE_VOICE_FAKE", "the voice mode's fake (tests)"),
    test_offscreen_core("BISE_VOICE_FAKE_HEARD", "what the voice fake hears (tests)"),
    test_offscreen_core("BISE_VOICE_FAKE_HEARD_MS", "how long the ambient core's fake listener takes to flush, a batch request's time (the dictation repro)"),
    user("BISE_VOICE_MODEL", "the voice model"),
    // not bise's names, read by bise: the usage counts' gate (bise_usage::sharing_allowed)
    user("CI", "set (not 0/false): a CI run, no usage counts"),
    user("DO_NOT_TRACK", "1: no usage counts, nothing sent (the consoledonottrack.com convention; BISE_TELEMETRY=0 too)"),
    // a plugin server's own folders (Agent Plugins' names): bise sets them
    // for that process only (bend_plugins::stdio)
    internal("PLUGIN_DATA", "a plugin's hidden state and caches, ~/.bise/plugin-data/<name>/, for its server"),
    internal("PLUGIN_DOCUMENTS", "a plugin's documents, ~/bise/Plugins/<name>/ (bend_plugins::documents_dir), for its server (docs/plugin-apps.md A6)"),
    internal("PLUGIN_ROOT", "a plugin's installed folder, for its server"),
    internal("SB_AGENT", "an agent's name, for its sb"),
    test_input("SB_BENCH_JOURNAL", "a journal to bench (an ignored test)"),
    test_input("SB_BENCH_LINES", "the transcript bench's line count"),
    test_input("SB_BENCH_TRANSCRIPT", "a transcript to bench (an ignored test)"),
    user("SB_BUILD_DIR", "the versions' build dir (a Home path)"),
    test_input("SB_CORE_BIN", "the sb-core of the cargo tests (the gate's cache file)"),
    internal("SB_CORE_PORT", "sb-core's TCP port"),
    test("SB_EVERY_MIN_MS", "the shortest sb every period (tests)"),
    internal("SB_LAUNCH_DIR", "the folder bise was launched from, for the version it re-execs"),
    test("SB_LOAD_FACTOR", "a file holding the machine's load factor the hub sees, 1 to 8, read each time (tests; switchboard::load)"),
    test("SB_LOOP_STATS_MS", "how often the hub logs its loop's timings by message kind, ms (tests, measures; 600000 else)"),
    test("SB_ONBOARDING", "off/on: the onboarding (tests)"),
    internal("SB_PORT_OFFSET", "an agent's dev-server port offset"),
    test("SB_PULSE_MS", "the shortest time between two pulse checks, 60 s by default (tests; daemon/pulse.rs)"),
    test_input("SB_SEARCH_BENCH", "a folder to bench search on (an ignored test)"),
    test("SB_SETUP", "off: no setup card (tests)"),
    test("SB_SLOW_SPAWN", "a file holding the ms each REPL start waits before its spawn (tests)"),
    internal("SB_SOCKET", "the hub's agent.sock, for an agent's sb (never hub.sock, docs/issues/16)"),
    test("SB_STALL_START", "a file that stalls the hub's start once (tests)"),
    test("SB_START_STILL_MS", "a REPL start's no-progress limit on an idle machine, ms (tests; switchboard::repl_start)"),
    test("SB_STATE_DIR", "the hub's state folder (tests)"),
    test_input("SB_STT_WAV", "a WAV for the real speech-to-text test (ignored)"),
    internal("SB_TASK", "an agent's name, for its dev servers"),
    user("SB_TIMING", "a file for start-up timing marks"),
    user("SB_VERSIONS_DIR", "the built versions (a Home path)"),
    test("SB_VOICE", "the voice mode, over the saved choice (tests)"),
    test("SB_VOICE_FAKE_MIC", "the tmux tests' microphone"),
];

/// The kind of a registered name, None for another name.
pub fn kind(name: &str) -> Option<Kind> {
    VARS.iter().find(|v| v.name == name).map(|v| v.kind)
}

/// Whether the test home keeps `name` ([`Var::kept_in_tests`]).
pub fn kept_in_tests(name: &str) -> bool {
    VARS.iter().any(|v| v.name == name && v.kept_in_tests)
}

/// A test setting from this process's environment (empty = unset): the
/// only way the code reads one.
pub fn test_setting(name: &str) -> Option<String> {
    debug_assert_eq!(kind(name), Some(Kind::Test), "{name} is not a test setting in bise_home::env::VARS");
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// The bise processes bise starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Child {
    /// `bise sbd` (from a TUI, a version switch).
    Hub,
    /// sb-core, the hub's decisions.
    Core,
    /// An agent's REPL, a one-shot or checker REPL.
    Repl,
    /// His own shell (the desktop's terminal panel, `bise pty`): his
    /// settings only, nothing of bise's internals or of a test run.
    Shell,
    /// bend-jsrt's script mode (`bise office run`): his settings only,
    /// like his shell; its scope comes as arguments, never from here.
    Script,
}

/// The test settings a hub never gets: `SB_CORE_BIN` is the cargo tests'
/// sb-core, and once a hub that inherited it ran a stale sb-core after
/// every version switch (5d136677: a journal replay took 10.5 s, not 0.2).
const NOT_TO_A_HUB: &[&str] = &["SB_CORE_BIN"];

impl Child {
    /// Whether `name`, of kind `k`, passes from the parent.
    fn inherits(self, name: &str, k: Kind) -> bool {
        match k {
            Kind::User => true,
            Kind::Internal => false,
            Kind::Test => self == Child::Hub && !NOT_TO_A_HUB.contains(&name),
        }
    }
}

/// A child's whole environment, for `Command::env_clear().envs(..)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChildEnv(BTreeMap<OsString, OsString>);

impl ChildEnv {
    /// Set a variable.
    pub fn set(&mut self, k: impl AsRef<OsStr>, v: impl AsRef<OsStr>) -> &mut ChildEnv {
        self.0.insert(k.as_ref().to_os_string(), v.as_ref().to_os_string());
        self
    }

    /// Unset a variable (a key the user logged out of).
    pub fn unset(&mut self, k: impl AsRef<OsStr>) -> &mut ChildEnv {
        self.0.remove(k.as_ref());
        self
    }

    pub fn get(&self, k: &str) -> Option<&OsStr> {
        self.0.get(OsStr::new(k)).map(|v| v.as_os_str())
    }

    pub fn iter(&self) -> impl Iterator<Item = (&OsString, &OsString)> {
        self.0.iter()
    }

    /// The command runs with exactly this environment.
    pub fn apply(&self, cmd: &mut std::process::Command) {
        cmd.env_clear().envs(&self.0);
    }
}

/// The environment of a `child` started by a process whose environment is
/// `parent`: the parent's minus what the child must not inherit, plus the
/// parent's Home paths (with their stamp), plus `needed`.
pub fn env_for<K: AsRef<OsStr>, V: AsRef<OsStr>>(
    child: Child,
    parent: impl IntoIterator<Item = (OsString, OsString)>,
    needed: impl IntoIterator<Item = (K, V)>,
) -> ChildEnv {
    let parent: BTreeMap<OsString, OsString> = parent.into_iter().collect();
    let mut env = ChildEnv(
        parent
            .iter()
            .filter(|(k, _)| k.to_str().is_none_or(|k| kind(k).is_none_or(|kd| child.inherits(k, kd))))
            // a hub sets these per agent: one it inherited is the agent's
            // that started it (a switch from its bash), a folder its drop
            // deletes under the hub (sb land's index, fix-sb-land)
            .filter(|(k, _)| child != Child::Hub || k.to_str().is_none_or(|k| !PER_CHILD_NAMES.contains(&k)))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    );
    let lookup = |k: &str| parent.get(OsStr::new(k)).and_then(|v| v.to_str()).map(str::to_string);
    for (k, v) in crate::Home::from_lookup(&lookup).exports() {
        env.set(k, v);
    }
    for (k, v) in needed {
        env.set(k, v);
    }
    env
}

/// [`env_for`] from this process's environment.
pub fn for_child<K: AsRef<OsStr>, V: AsRef<OsStr>>(child: Child, needed: impl IntoIterator<Item = (K, V)>) -> ChildEnv {
    env_for(child, std::env::vars_os(), needed)
}

#[cfg(test)]
#[path = "env_tests.rs"]
mod tests;
