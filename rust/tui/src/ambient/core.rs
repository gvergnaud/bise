//! The core's state machine (docs/ambient-app.md §3-§4): the app's
//! commands and the hub's lines in, compact UI events out. Driven by the
//! run loop ([`super::run`]) or a test: [`Core::cmd`], [`Core::hub`],
//! [`Core::tick`] (~30 Hz), then [`Core::take_out`]. Its ports (mic,
//! listener, synthesizer, speaker, the voice jobs) are fakes in tests.

mod agents_view;
mod app_update;
mod away;
mod cmd;
mod computer;
mod dictate;
mod flags;
mod gauge;
mod takes;
mod usage;
mod thread_cache;
mod hub_rpc;
mod home;
mod home_switch;
mod hubs;
mod index;
mod leases;
mod library;
mod picks;
mod plugin_send;
mod voice_answer;
mod setup;
mod shot;
mod voice;
mod voice_mode;

pub use self::cmd::Cmd;
pub use self::usage::{Counted, Usage, UsageSink};
pub use self::computer::{peer_hub, ComputerPorts};
pub use self::hubs::{branch_of_head, ProjectFacts, ProjectPorts, Spawn};
pub use self::voice_mode::OpenVoiceMode;
#[cfg(test)]
pub use self::hubs::{not_started, HUB_LACKS, LINGER, START};
#[cfg(test)]
pub use self::leases::LISTS_LEASE;
pub use self::dictate::QUIET_STOP;
#[cfg(test)]
pub use self::shot::SHOT_GONE;
#[cfg(test)]
pub use self::home::{MAIN_PAGE, QUIET_PAGE};
use super::hub::{Hub, HubIn};
use super::speech::{Speech, Step};
use crate::voicemode::{Heard, ListenJob, ListenMsg, Listener, Mic, MicBlock, MicStream, SayJob, Speaker, Synthesizer, UttId};
use bise_proto::core_ev::CoreEv;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The hub's marker on what reaches main from a page (switchboard's
/// daemon PAGE_HINT): that turn's words stay on the page.
const PAGE_MARK: &str = "[from the page:";

/// A note talk's words that send the page's notes (§4.1): the word
/// alone, any case, its punctuation dropped.
fn send_word(words: &str) -> bool {
    let w = words.trim().trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    matches!(w.as_str(), "send" | "send it" | "envoie" | "envoyer" | "envoie-le" | "envoie le")
}

/// The label of the talk's still: his message's first and only image.
const SHOT_NAME: &str = "[Image #1]";

/// The listener for the voice role's job (`listen::listener_for`).
pub type ListenerFor = Box<dyn Fn(&ListenJob) -> Box<dyn Listener>>;
/// The output device, opened at the first spoken answer.
pub type OpenSpeaker = Box<dyn FnMut() -> Result<Box<dyn Speaker>, String>>;
/// A file into the image store (`bend_images::store_file`).
pub type StoreImage = Box<dyn Fn(&Path) -> Result<bend_images::Stored, String>>;

/// Everything the core reaches outside: real in `bise ambient-core`,
/// fakes in tests. The mic opens only between talk_start and talk_end;
/// the speaker opens at main's first spoken answer.
pub struct Ports {
    pub mic: Box<dyn Mic>,
    pub listener: ListenerFor,
    pub synth: Box<dyn Synthesizer>,
    pub open_speaker: OpenSpeaker,
    /// the voice role's listener job and the TTS job, read at each use
    /// (a key added while the app runs counts)
    pub listen_job: Box<dyn Fn() -> Result<ListenJob, String>>,
    pub say_job: Box<dyn Fn() -> Result<SayJob, String>>,
    /// the configured voice language (`[voice] language`), if any
    pub language: Option<String>,
    /// a file into the image store (`bend_images::store_file`)
    pub store_image: StoreImage,
    /// the hub's `switchboard::model::user_kind` (the user's inbox),
    /// handed in by the binary: bend-tui does not link switchboard
    pub user_kind: fn(&str) -> bool,
    /// harness A's fake voice (fake.rs): the next talk's words, set by
    /// the `fake_words` cmd; None in his normal run (the cmd is refused)
    pub fake_words: Option<super::fake::Words>,
    /// voice mode's controller ports (core/voice_mode.rs)
    pub voice_mode: OpenVoiceMode,
    /// where dictation keeps each take's sound until the window has it
    /// (`bise_home::Home::dictation_dir`, core/takes.rs)
    pub dictation_dir: PathBuf,
}

/// One phase of main's turn, for the orb (§4 `phase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Listening,
    Sending,
    Working,
    Speaking,
    Done,
    Failed,
}

impl Phase {
    fn word(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Listening => "listening",
            Phase::Sending => "sending",
            Phase::Working => "working",
            Phase::Speaking => "speaking",
            Phase::Done => "done",
            Phase::Failed => "failed",
        }
    }
}

/// fn held: the mic, the listener, the words so far.
struct Talk {
    /// None once fn is up (the mic is off)
    stream: Option<Box<dyn MicStream>>,
    blocks: Receiver<MicBlock>,
    audio: Sender<ListenMsg>,
    heard: Receiver<Heard>,
    cancel: Arc<AtomicBool>,
    text: String,
    /// fn down at (core.log: a double fn down from a lost talk_end)
    started: Instant,
    /// the mic's last block above the floor (fn down at, first): a talk
    /// never ended (a lost talk_end) stops after QUIET_STOP with no
    /// sound, never a mic held forever; never while he talks
    sound: Instant,
    /// fn up at
    ending: Option<Instant>,
    /// the listener's last sign once fn is up (fn up, a segment heard):
    /// the wait for the rest counts from it
    progress: Instant,
    /// what ended it: anything but fn up gets a notice in the window
    ended_by: voice::TalkEnd,
    /// a note talk: the page its words go to (never main)
    page: Option<String>,
}

impl Talk {
    /// (listening, its last sound at), for [`voice::talk_rule`]
    fn state(&self) -> (bool, Instant) {
        (self.ending.is_none(), self.sound)
    }

    /// The mic's blocks to the listener, the quiet clock moved.
    fn pump(&mut self, now: Instant) {
        while let Ok(b) = self.blocks.try_recv() {
            self.sound = dictate::sound_at(self.sound, &b.pcm, now);
            let _ = self.audio.send(ListenMsg::Audio(b.pcm));
        }
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

/// A front-window shot in the image store.
struct Shot {
    /// its number (`shot {id}`): a spotlight send names it, never another
    id: u64,
    stored: bend_images::Stored,
    app: String,
    title: String,
}

impl Shot {
    /// His message's image part (architect m_22000, the spotlight's
    /// shape): the stored PNG as its source (the hub fills its `.b64`),
    /// the app and window as its caption, a fact about the image and
    /// never his words.
    fn part(&self) -> bise_proto::parts::Part {
        let caption = match (self.app.trim(), self.title.trim()) {
            ("", t) => t.to_string(),
            (a, "") => a.to_string(),
            (a, t) => format!("{a} · {t}"),
        };
        bise_proto::parts::Part::Image { name: SHOT_NAME.into(), source: self.stored.file.display().to_string(), mime: String::new(), b64_file: String::new(), caption }
    }

    fn files(&self) -> [&Path; 2] {
        [&self.stored.file, &self.stored.b64]
    }
}

/// A page card's numbered options, one or more (`sign in\n1. done`): the
/// TUI's split wants two or more, and a step's card has one.
fn page_options(text: &str) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for l in text.trim_end().lines().rev() {
        let l = l.trim();
        let digits: String = l.chars().take_while(char::is_ascii_digit).collect();
        let Some(label) = l[digits.len()..].strip_prefix(". ").map(str::trim).filter(|x| !x.is_empty()) else { break };
        let Ok(n) = digits.parse::<usize>() else { break };
        out.push((n, label.to_string()));
    }
    out.reverse();
    let numbered = out.iter().enumerate().all(|(i, (n, _))| *n == i + 1);
    if numbered && out.len() <= 9 { out } else { Vec::new() }
}

/// A card of the user's inbox, as the hub's snapshot has it.
#[derive(Clone, Debug)]
struct CardInfo {
    id: u64,
    kind: String,
    agent: String,
    text: String,
    /// a page question's card: {id, block, url} (docs/ambient-pages.md §4.2)
    page: Option<bise_proto::rows::CardPage>,
    /// what it is about, any artifact, pages included (card-links)
    artifact: Option<bise_proto::rows::ArtLink>,
    /// a batch of drafts' card: {count, title, what, names} (amb-web
    /// m_6061: the capsule's words)
    batch: Option<bise_proto::rows::CardBatch>,
    /// the digits whose option carries a client act (the hub's typed
    /// `act`: a PR page to open), done here, never sent
    opens: Vec<usize>,
}

/// Milliseconds since the epoch.
fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub struct Core {
    workspace: String,
    hub: Hub,
    ports: Ports,
    /// the move of an older home hub to this core's version (core/home_switch.rs)
    home_move: Option<home_switch::HomeMoveState>,
    out: Vec<Value>,
    /// the app's `hub/<tag>` requests answered (hubs.rs): the run loop
    /// writes them before the events
    replies: Vec<bise_proto::rpc::Response>,
    /// the last `hub` said (None: nothing said yet)
    hub_up: Option<bool>,
    /// the hello replay is over (`ready`): main's lines are live
    ready: bool,
    cards: Vec<CardInfo>,
    phase: Phase,
    /// main's turns seen (the `turn` of `main` and `word`)
    turn: u64,
    in_turn: bool,
    /// the turn running answers a user message (main's words are sent)
    for_user: bool,
    /// a user message main has not taken into a turn yet
    user_waiting: bool,
    /// every agent of the last state (main included)
    agent_names: Vec<String>,
    /// the agents there were when the user's last turn started: a page
    /// from main in that turn, or from an agent born since, is one the
    /// user waits for (docs/ambient-pages.md §2.8)
    user_turn_agents: Option<Vec<String>>,
    /// main's last message of this turn, as sent in `main`
    main_text: String,
    /// the last message sent was said: Some(reached main's turn yet)
    voice_out: Option<bool>,
    talk: Option<Talk>,
    /// the composer's mic (bar I, core/dictate.rs)
    dictation: Option<dictate::Dictation>,
    /// stopped takes, mic off, waiting for their words (each its own
    /// listener; the mic is free for the next take)
    dictations_ending: Vec<dictate::Dictation>,
    /// the last prune of the takes kept on disk (core/takes.rs): None
    /// until the first tick
    dictations_pruned: Option<Instant>,
    /// voice mode with the agent in view (core/voice_mode.rs)
    voice_on: Option<voice_mode::VoiceOn>,
    /// the composer's `@` answers on their way (core/picks.rs)
    picks: picks::Picks,
    /// ⌘K's index of the projects not held (core/index.rs)
    index: index::Index,
    /// bar N14: the card in front of him (core/voice_answer.rs)
    in_view: Option<(String, u64)>,
    speaker: Option<Box<dyn Speaker>>,
    speech: Option<Speech>,
    next_utt: UttId,
    /// the shot for the next message
    shot: Option<Shot>,
    /// the last shot's id (core/shot.rs)
    shot_n: u64,
    /// shots sent: kept with his message (its chip and the model's image
    /// read them), so never deleted here, nor a dropped still with the
    /// same file. The image store has no retention yet (architect's debt).
    sent_shots: Vec<Shot>,
    /// the pages of the last state: (id, title)
    page_titles: Vec<(String, String)>,
    /// batch cards seen (page.drafts): an answer on one after it closed
    /// still goes to the hub, which acts on the page's current drafts or
    /// says what changed (pm's C fail 43)
    batches_seen: Vec<u64>,
    /// each agent's row status and since when (round 10's rows: the hub
    /// does not say when a status changed; the core sees it change)
    since: std::collections::HashMap<String, (String, u64)>,
    /// the agents he follows (round 10: follow {agent, on})
    followed: Vec<String>,
    /// the hub's agents as last seen (round 10's preview: status,
    /// objective, report)
    hub_agents: Vec<bise_proto::rows::Agent>,
    /// agents-light: the home hub's archived light list as last sent
    /// (merged into `hub_agents`)
    hub_archived: bise_proto::rows::Archived,
    /// the hub's pages as last seen
    hub_pages: Vec<bise_proto::rows::Page>,
    /// every project's typed connection, for the window (core/hubs.rs)
    hubs: hubs::Hubs,
    /// the window's setup commands (S11, core/setup.rs)
    setup: Option<setup::Setup>,
    /// computer use live in the window (S29, core/computer.rs)
    computer: Option<computer::Computer>,
    /// the agents shown (round 10): a history panel open, a preview
    feeds: Vec<agents_view::Feed>,
    /// the typed `subscribe`/`page` sent, answered in order
    pending: std::collections::VecDeque<agents_view::Pending>,
    /// the voice target's project id (its hub's `welcome`): the hub the
    /// capsule talks to and the agents view reads, `--workspace`'s until
    /// S2 makes it bise's home hub (one value, architect m_8433)
    target: Option<String>,
    /// the home hub's connection (core/home.rs)
    home: home::Home,
    /// each agent's current step (its last tool intent) for `agent_typing`
    typing: std::collections::HashMap<String, String>,
    /// the page server's base URL, from the hub's state
    pages_url: Option<String>,
    /// on a call or in a meeting (the app's `quiet`): no voice
    quiet: bool,
    /// the settings' voice answers are off: no voice
    voice_off: bool,
    /// the app's usage counts (core/usage.rs): None, nothing is counted
    usage: Option<Usage>,
    /// the feature flags went to the window (core/flags.rs)
    flags_sent: bool,
}

impl Core {
    pub fn new(workspace: String, hub: Hub, ports: Ports) -> Core {
        Core {
            workspace,
            hub,
            ports,
            home_move: None,
            out: Vec::new(),
            replies: Vec::new(),
            hub_up: None,
            ready: false,
            cards: Vec::new(),
            phase: Phase::Idle,
            turn: 0,
            in_turn: false,
            for_user: false,
            user_waiting: false,
            agent_names: Vec::new(),
            user_turn_agents: None,
            main_text: String::new(),
            voice_out: None,
            talk: None,
            dictation: None,
            dictations_ending: Vec::new(),
            dictations_pruned: None,
            voice_on: None,
            picks: picks::Picks::default(),
            index: index::Index::default(),
            in_view: None,
            speaker: None,
            speech: None,
            next_utt: 1,
            shot: None,
            shot_n: 0,
            sent_shots: Vec::new(),
            page_titles: Vec::new(),
            batches_seen: Vec::new(),
            since: std::collections::HashMap::new(),
            followed: Vec::new(),
            hub_agents: Vec::new(),
            hub_archived: Default::default(),
            hub_pages: Vec::new(),
            feeds: Vec::new(),
            hubs: Default::default(),
            setup: None,
            computer: None,
            pending: std::collections::VecDeque::new(),
            target: None,
            home: home::Home::default(),
            typing: std::collections::HashMap::new(),
            pages_url: None,
            quiet: false,
            voice_off: false,
            usage: None,
            flags_sent: false,
        }
    }

    /// Counts the app's usage into `usage` (its binary gives one only
    /// when sharing is allowed, core/usage.rs).
    pub fn count_usage(&mut self, usage: Usage) {
        self.usage = Some(usage);
    }

    /// An app command taken (Cmd::parse_counted): counted when this core counts.
    pub fn took(&mut self, c: &Cmd, counted: Counted) {
        if let Some(u) = self.usage.as_mut() {
            u.took(c, counted);
        }
    }

    /// The app's requests answered since the last call (a `hub/<tag>`
    /// request is answered with its hub's response), in order.
    pub fn take_replies(&mut self) -> Vec<bise_proto::rpc::Response> {
        std::mem::take(&mut self.replies)
    }

    /// One app request (`id`): a `hub/<tag>` command is answered once its
    /// hub said (or the core refused it), any other at once with `{}`
    /// (architect m_23524: one request, one answer, end to end).
    pub fn request(&mut self, c: Cmd, id: bise_proto::rpc::Id, now: Instant) {
        match c {
            Cmd::Typed(v) => self.typed_req(v, Some(id)),
            c => {
                self.replies.push(bise_proto::rpc::Response::ok(id, json!({})));
                self.cmd(c, now);
            }
        }
    }

    /// The events since the last call, in order.
    pub fn take_out(&mut self) -> Vec<Value> {
        // the hub's state kinds that came since: one `state`
        if std::mem::take(&mut self.home.state_due) {
            self.emit_state();
        }
        std::mem::take(&mut self.out)
    }

    fn emit(&mut self, v: Value) {
        self.out.push(v);
    }

    /// One of the core's own typed events (bise-proto's `CoreEv`).
    fn ev(&mut self, e: CoreEv) {
        self.emit(serde_json::to_value(e).unwrap_or_default());
    }

    fn error(&mut self, text: &str) {
        self.emit(json!({"ev": "error", "text": text}));
    }

    fn set_phase(&mut self, p: Phase, line: Option<String>) {
        self.phase = p;
        self.ev(CoreEv::Phase { phase: p.word().into(), line, page: None });
    }

    // ---- the app's commands ----

    pub fn cmd(&mut self, c: Cmd, now: Instant) {
        match c {
            Cmd::TalkStart => self.talk_start(None, now),
            Cmd::PageTalk { page } => self.talk_start(Some(page), now),
            Cmd::TalkEnd => self.talk_end(now),
            Cmd::TalkCancel => self.talk_cancel(now),
            Cmd::ShotDrop { id } => self.drop_shot_id(id),
            Cmd::DictateStart { id } => self.dictate_start(id, now),
            Cmd::DictateStop { id } => self.dictate_stop(&id, now),
            Cmd::DictateCancel { id } => self.dictate_cancel(&id),
            Cmd::DictateRetry { id } => self.dictate_retry(id, now),
            Cmd::VoiceMode(c) => self.voice_mode_cmd(c, now),
            Cmd::HubRetry { project } => self.hub_retry(&project),
            Cmd::CardInView { project, card } => self.in_view = project.zip(card),
            Cmd::Commands => self.pick_commands(),
            Cmd::Index => self.index_cmd(now),
            Cmd::Skills { project } => self.pick_skills(project),
            Cmd::Files { project, q, rid, limit } => self.pick_files(project, q, rid, limit),
            Cmd::FilePicked { project, path } => self.file_picked(project, path),
            Cmd::Shot { path, app, title } => self.take_shot(&path, app, title),
            Cmd::AwayBack { away_ms } => self.away_back(away_ms),
            Cmd::Send { text } => {
                let text = text.trim().to_string();
                if !text.is_empty() || self.shot.is_some() {
                    self.send_to_main(text, false);
                }
            }
            Cmd::Start { text } => {
                let text = text.trim().to_string();
                if !text.is_empty() {
                    self.send_via(format!("start an agent for: {text}"), false, "capsule-start");
                }
            }
            Cmd::Answer { card, reply } => self.answer(card, reply.trim()),
            Cmd::Hush => {
                if self.stop_voice() {
                    self.set_phase(Phase::Done, None);
                }
            }
            Cmd::CutIn => {
                if self.stop_voice() {
                    self.set_phase(Phase::Idle, None);
                }
            }
            Cmd::Quiet { on } => {
                self.quiet = on;
                // a call starts while main speaks: the voice stops, the
                // text stays
                if on && self.stop_voice() {
                    self.set_phase(Phase::Done, None);
                }
            }
            // JSON-RPC's scheduled/stop on the home connection (the
            // untyped every_stop op is gone); its answer is not read
            Cmd::EveryStop { id } => {
                let project = bise_home::hub_id(Path::new(&self.workspace));
                let req = json!({"jsonrpc": "2.0", "id": "every_stop", "method": "scheduled/stop", "params": {"project": project, "id": id}});
                if !self.hub.send(&req) {
                    self.error("bise isn't reachable: it keeps watching. try again in a moment.");
                }
            }
            Cmd::Voice { on } => {
                self.voice_off = !on;
                if !on && self.stop_voice() {
                    self.set_phase(Phase::Done, None);
                }
            }
            Cmd::AgentPreview { agent } => self.agent_preview(agent),
            Cmd::AgentHistory { agent, before, limit } => self.agent_history(agent, before, limit),
            Cmd::AgentUnwatch { agent } => self.agent_unwatch(&agent),
            Cmd::AgentSend { agent, text, queued } => self.agent_send(agent, text, queued),
            Cmd::Follow { agent, on } => {
                self.followed.retain(|a| *a != agent);
                if on {
                    self.followed.push(agent);
                }
                self.emit_state();
            }
            // JSON-RPC's turn/interrupt on the home connection (P1c: the
            // untyped interrupt op is gone); its answer is not read
            Cmd::Stop { agent } => {
                if !self.home_call("turn/interrupt", json!({"agent": agent})) {
                    self.error("bise isn't reachable: it keeps going. try again in a moment.");
                }
            }
            Cmd::Archive { agent, stop_first } => self.home_act("agent/archive", json!({"agent": agent, "force": stop_first})),
            Cmd::Unarchive { agent } => self.home_act("agent/unarchive", json!({"agent": agent})),
            Cmd::Shown { projects } => {
                self.shown(projects);
                self.app_start();
            }
            Cmd::ProcessesAll { on, by, project } => self.processes_all(on, by, project),
            Cmd::Folders { op } => self.folders(op),
            Cmd::FoldersMove { items, folder } => self.folders_move(items, folder),
            Cmd::Typed(v) => self.typed_cmd(v),
            Cmd::App(c) => self.app_cmd(c),
            Cmd::Computer { act, key, max_width } => self.computer_cmd(&act, &key, max_width, now),
            Cmd::FakeWords { text } => match &self.ports.fake_words {
                Some(w) => w.set(&text),
                None => self.error("fake_words: the fake voice is off (harness A only)."),
            },
            // counted when taken (Core::took)
            Cmd::UsageTime(_) => {}
        }
    }

    /// An action of his on the home connection: unreachable, he hears it.
    fn home_act(&mut self, method: &str, params: Value) {
        if !self.home_call(method, params) {
            self.error("bise isn't reachable: nothing changed. try again in a moment.");
        }
    }

    /// The message to main's thread: the words, then the pending shot's
    /// marker.
    fn send_to_main(&mut self, words: String, voice: bool) {
        self.send_via(words, voice, "capsule");
    }

    /// [`send_to_main`] with its `via`: "capsule" (one short line back),
    /// "capsule-start" (start an agent; the hub's hint says so).
    fn send_via(&mut self, words: String, voice: bool, via: &str) {
        let shot = self.shot.take();
        // via: the hub tells main it came from the capsule (one short line back);
        // no fn context rides it (his selection goes as a visible quote part,
        // the spotlight's ❝, architect m_53938)
        let mut input = json!({"agent": "main", "text": words, "via": via});
        // the talk's still is his message's image part, its caption the app
        // and window (architect m_22000; the spotlight's parts, 7f029104):
        // the text is the label and his words for older readers, the hub
        // renders the model's text from the parts
        if let Some(s) = &shot {
            input["text"] = json!(format!("{SHOT_NAME} {words}").trim_end());
            input["parts"] = json!(shot::with_shot(s.part(), &words, Vec::new()));
        }
        if shot.is_some() {
            // the still leaves the talk either way: sent, or forgotten below
            self.emit(voice::shot_ev(None));
        }
        if !self.home_call("turn/send", input) {
            if let Some(s) = shot {
                self.forget(vec![s]);
            }
            self.error("main didn't get it: bise isn't reachable. try again in a moment.");
            return self.set_phase(Phase::Failed, None);
        }
        let had_shot = shot.is_some();
        self.sent_shots.extend(shot);
        self.voice_out = voice.then_some(false);
        // the hub echoes it as `sb you` too; this one counts if it does not
        self.user_waiting = true;
        self.ev(CoreEv::Sent { text: words, voice, shot: had_shot });
        self.set_phase(Phase::Sending, None);
    }

    fn answer(&mut self, id: u64, reply: &str) {
        let card = self.cards.iter().find(|c| c.id == id).cloned();
        let digit = reply.parse::<usize>().ok().filter(|d| (1..=9).contains(d));
        let reply = match (card, digit) {
            // a page's card (a question, a step: "1. done"): the digit
            // goes as is, the hub maps it on the page's path. The TUI's
            // option split wants 2+ options, so a step's one option got
            // "opens in the terminal" and its card never closed (pm's D
            // fail 31)
            (Some(c), Some(d)) if c.page.is_some() => d.to_string(),
            (Some(c), Some(d)) => match crate::sb::ambient_reply(&c.kind, &c.agent, &c.text, d, &c.opens) {
                Some(r) => r,
                // a PR or release page to open, the feature drop's second
                // ask: the box acts on those itself
                None if crate::sb::ambient_local(&c.kind, d, &c.opens) => return self.error("that option opens in the terminal."),
                // options this split can't read: the digit as is, the
                // hub's question path resolves it; never a refusal (pm's
                // C fail 41)
                None => d.to_string(),
            },
            // a batch card replaced or closed: the hub acts on the page's
            // current drafts, or says in one line what the card is now
            (None, Some(d)) if self.batches_seen.contains(&id) => d.to_string(),
            (None, None) if self.batches_seen.contains(&id) && !reply.trim().is_empty() => reply.to_string(),
            (None, _) => return self.error("that question is already closed."),
            (Some(_), None) if reply.is_empty() => return,
            (Some(_), None) => reply.to_string(),
        };
        if !self.home_call("card/answer", json!({"card": id, "reply": reply})) {
            self.error("main didn't get it: bise isn't reachable. try again in a moment.");
        }
    }

    /// Hush, cut in: main's voice stops (the text stays). False: it was
    /// not speaking.
    fn stop_voice(&mut self) -> bool {
        let Some(mut sp) = self.speech.take() else { return false };
        if let Some(spk) = self.speaker.as_mut() {
            sp.stop(spk.as_mut());
        }
        self.emit(json!({"ev": "level", "who": "main", "v": 0.0}));
        true
    }

    /// Delete unsent shots' stored files (dropped, cancelled, failed), but
    /// a file another shot still uses, pending or sent (two shots of an
    /// unchanged window are the same bytes, the same store file). A sent
    /// shot is his message's image: never deleted here (architect m_22000).
    fn forget(&mut self, shots: Vec<Shot>) {
        let live: Vec<PathBuf> = self
            .shot
            .iter()
            .chain(&self.sent_shots)
            .flat_map(|s| s.files().map(Path::to_path_buf))
            .collect();
        for s in shots {
            for f in s.files() {
                if !live.iter().any(|l| l == f) {
                    let _ = std::fs::remove_file(f);
                }
            }
        }
    }

    /// Stdin closed: the app is gone. The unsent still goes; the sent ones
    /// stay with his messages.
    pub fn shutdown(&mut self) {
        if let Some(u) = self.usage.as_mut() {
            u.write(Instant::now());
        }
        self.write_thread_copies(Instant::now(), true);
        self.voice_mode_off(Instant::now(), Some("bise stopped"));
        self.close_projects();
        self.stop_voice();
        self.talk = None;
        let unsent: Vec<Shot> = self.shot.take().into_iter().collect();
        self.forget(unsent);
    }

    /// This core can't start any hub (`bise ambient-core` without its
    /// runtime): the window says why at once (CoreEv::Broken, held until
    /// `initialized` like every event).
    pub fn broken(&mut self, reason: String) {
        self.ev(CoreEv::Broken { reason });
    }

    // ---- the hub ----

    pub fn hub(&mut self, h: HubIn) {
        match h {
            // JSON-RPC's `initialize`, then typed events only (core/home.rs)
            HubIn::Up => {
                if self.hubs.home_down.take().is_some() {
                    self.emit_projects();
                }
                self.home_up()
            }
            HubIn::Down(cause) => {
                // why it didn't start: the home row says it until it's up
                if cause.is_some() && cause != self.hubs.home_down {
                    self.hubs.home_down = cause;
                    self.emit_projects();
                }
                if self.hub_up != Some(false) {
                    self.hub_up = Some(false);
                    let ws = self.workspace.clone();
                    self.ev(CoreEv::Hub { up: false, workspace: ws, project: None, note: None });
                }
            }
            HubIn::Line(l) => self.home_line(&l),
            // the hub refused this core (docs/issues/16): never again until
            // a new core starts; the window says why
            HubIn::Refused(why) => {
                self.hub_up = Some(false);
                let project = bise_home::hub_id(Path::new(&self.workspace));
                self.emit(json!({"ev": "hub_refused", "project": project, "error": why}));
            }
        }
    }

    /// Main's turn has the message sent last: its voice.
    fn reached(&mut self) {
        if self.voice_out == Some(false) {
            self.voice_out = Some(true);
        }
    }

    /// Main's turn ended (`fail`: why, when it didn't complete).
    fn turn_done(&mut self, fail: Option<String>, for_user: bool) {
        if !for_user {
            // a turn for an agent: the capsule keeps its status line
            if self.voice_out == Some(true) {
                self.voice_out = None;
            }
            return;
        }
        // main's answer: its words after its last tool call
        if !self.main_text.is_empty() {
            let (text, turn) = (self.main_text.clone(), self.turn);
            self.ev(CoreEv::Main { text, turn, from: None });
        }
        if let Some(why) = fail {
            if self.voice_out == Some(true) {
                self.voice_out = None;
            }
            return self.set_phase(Phase::Failed, Some(why));
        }
        if self.voice_out == Some(true) {
            self.voice_out = None;
            // on a call or in a meeting: text only
            if !self.quiet && !self.voice_off && self.say_main() {
                return self.set_phase(Phase::Speaking, None);
            }
        }
        self.set_phase(Phase::Done, None);
    }
}
