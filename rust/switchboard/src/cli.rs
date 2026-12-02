//! `sb`: what an agent runs, through its bash tool, to reach the group
//! (RFC 0003 §4, RFC 0001 §7.2 and §7.5). It speaks to the hub of its
//! workspace (`SB_SOCKET`) as `SB_AGENT`.

use bise_proto::flags::Flag;
use serde_json::{json, Map, Value};
use std::io::Read;
use std::time::Duration;

mod attach;
mod build;
pub use build::{build, FORWARD_OBJECTIVE};
mod keeps;
mod pages;
mod report;
use report::{result_of, step_of};
mod wake;
mod notify;
mod task;
use task::task_req;
use notify::notify_req;
use keeps::keeps_req;
use wake::wake_req;
use pages::{page_req, render_page};

/// Who may run a command (and whose system prompt lists it).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Who {
    Everyone,
    /// A task (not main): listed in the task prompt only.
    Task,
    Main,
}

/// One `sb` command: its syntax, what it does, who runs it. The one
/// source of the CLI's usage text and of the command lists in the agents'
/// system prompts (prompts.rs): a flag changes here only.
pub struct CmdDoc {
    pub syntax: &'static str,
    pub doc: &'static str,
    pub who: Who,
    /// the feature flag that hides the row from the prompts when off
    /// (docs/flags.md); none: always listed
    pub flag: Option<Flag>,
}

const fn cmd(syntax: &'static str, who: Who, doc: &'static str) -> CmdDoc {
    CmdDoc { syntax, doc, who, flag: None }
}

/// A row listed only while `flag` is on.
const fn flagged(flag: Flag, syntax: &'static str, who: Who, doc: &'static str) -> CmdDoc {
    CmdDoc { syntax, doc, who, flag: Some(flag) }
}

pub const COMMANDS: &[CmdDoc] = &[
    cmd("sb list", Who::Everyone, "every agent of the group, its status and what it is for."),
    cmd(
        "sb page publish <file> [--id <id>] [--title <t>] [--notes-done n1,n3] [--note-answer n2=\"<answer>\"]... [--went <kind>:<ref>[@<block>]=<url>]... [--taste] [--public|--private] | sb page start <id> [--title <t>] [--agent <name>] [--ask <words>] | sb page tick <page> <item> [words] | sb page waiting | sb page list | sb page notes <id>",
        Who::Everyone,
        "publish a page for the user (a fragment of bise kit blocks; the kit's lint checks it): its URL comes back. `sb page start` shows the page at once, empty, while you (or --agent) write it; your first publish is v1. `sb page tick` ticks a step of the user's (a checklist row with data-who=\"yours\") when he says it's done; other words go as a note on that row. `sb page waiting` lists what waits on him across every page, one line each: `<page>#<item> · step|draft|question|notes · <text>`, his overdue promises first (a row of his past its `data-due`: `<page>#<item> · overdue 2 days · <text>`; never a notification). A new version of your page answers the user's notes: `--notes-done` the ones you did, `--note-answer` one line for the others. `--taste`: you followed ~/bise/taste.md (the frame says so).",
    ),
    cmd("sb tasks", Who::Everyone, "every task in detail: what it is doing now, its last report, its open questions."),
    flagged(
        Flag::Tasks,
        "sb task new \"<name>\" [--why \"<why>\"] [--done-when \"<item>\"]... | sb task list [--all] | sb task show <id> [--activity] | sb task tick <id> <n>",
        Who::Everyone,
        "the user's tasks: his units of work, many agents each. Every message, turn and what it makes (messages, agents, pages, artifacts, cards, timers, lands) carries its tasks by itself. `new`: a task for new work his direct message sends you on (main makes the others), in his words, its name starting with a verb (\"Fix the login timeout on slow networks\", not \"Login timeout on slow networks\"). `tick <id> <n>` (or `sb report … --done-when <n>`): done-when item n of your turn's task is done. `--task <id>[,<id>]` on send, ask, spawn, notify or report: the tasks it carries instead of your turn's. A task is done only by his word: your report done never makes it done.",
    ),
    cmd(
        "sb send <agent> \"<text>\" [--expect-reply] [--reply-to <id>] [--mode steer|queued] [--attach <path|m_<n>>]... | sb send <agent> --forward m_<n> [\"<note>\"] [...]",
        Who::Everyone,
        "send a message (never blocks). `--mode steer` (default): a busy recipient gets it at once, mid-turn. `--mode queued`: it waits until the recipient's turn ends, then starts its next turn. `--attach` (10 at most): an image its model sees, a file it reads by its path (one in your $TMPDIR is copied to its own), or `m_<n>`: the images and files of a message you got. `--forward m_<n>`: a message you got or sent (the user's too), whole, with its images and files, who wrote it to whom and when, and where to open it; your note (optional) goes first. Never retype a message you can forward.",
    ),
    cmd(
        "sb ask <agent> \"<question>\" [--timeout <s>]",
        Who::Everyone,
        "send a question and wait up to ~25 s for the answer. No answer yet: end your turn, the reply wakes you up later.",
    ),
    cmd("sb wait <id> [--timeout <s>]", Who::Everyone, "wait for the reply to a message you sent."),
    cmd(
        "sb status working|done|blocked [--note \"<text>\"]",
        Who::Everyone,
        "declare your state (shown to everyone).",
    ),
    cmd(
        "sb report progress|done|failed|blocked \"<summary>\" [--decision \"<text>\"]... [--step <n>/<m>] [--result '<json>']",
        Who::Everyone,
        "tell main. `--step 3/7`: where a long job is (shown live when someone follows you); `--result`: what your change measured, as {\"label\",\"before\",\"after\",\"unit\"} (the review shows it).",
    ),
    cmd(
        "sb follow <agent> [--off]",
        Who::Main,
        "tell the user when that task ends (done or failed), once: he asked \"tell me when it's done\". `--off`: stop.",
    ),
    cmd(
        "sb inspect <agent> [--query <text>] [--before|--after|--around|--at #<pos>] [--limit <n>]",
        Who::Everyone,
        "read another agent's thread in bounded pages: each entry carries a position `#<n>`; a search returns positions, then page before/after/around one, or read one entry whole with `--at`.",
    ),
    cmd(
        "sb history \"<words>\" [--agent <a>] [--role user|assistant|message|tool|hub] [--since 2w] [--until <date>] [--archived|--live] [--page <n>]",
        Who::Everyone,
        "search every agent's thread (main, tasks, archived tasks), from before any compaction too: ranked hits `<agent>#<pos>`, 10 per page. Use it when the user mentions past work (\"what you did last week on X\").",
    ),
    cmd(
        "sb show <agent>#<pos> | m_<n> [--context <n>]",
        Who::Everyone,
        "open a hit: the entry with its neighbors, the commands to move earlier/later, and the agents, messages and commits it mentions. `m_<n>`: that message where its recipient got it (a forwarded message's place).",
    ),
    cmd(
        "sb every <10m|1h|day 07:30> \"<message>\" [--until <18:00|tomorrow 18:00|2h>] [--times <n>] [--to <agent>] [--page <id>] | sb every | sb every --stop <id>",
        Who::Everyone,
        "a standing order: the hub wakes you (or `--to` that agent) with the message every N (at least 1m) or every day at that time, until a time or for n times. Never sleep or loop in a turn to wait: set a timer and end your turn. Estimate low and check often: a build you think takes 5 min, first check at 1-2 min, then short re-checks; never one long timer. Better, wake on the event: for a background bash command, read its .rc/.out when your turn resumes. A wake reaches you at once: idle, a new turn; mid-turn, as a message in that turn (one, never stacked). `--page <id>`: the page it keeps fresh (its frame says `watching` and has `stop`). No argument: the timers; `--stop` ends one.",
    ),
    cmd(
        "sb wake --on-exit <pid> | --on-file <path> | --on-job <launchd label> [--then | --alarm] [--tail <file>] [--note \"<text>\"] [--max 1h] | sb wake | sb wake --stop <id>",
        Who::Everyone,
        "wake on an event, not a timer: the hub wakes you once when that pid or launchd job ends or that file appears (an rc file), with its rc and the last lines of `--tail`; still running at `--max` (1h, at most 24h): one wake that says so. `--then`: a pause, you continue your work when it ends (the user sees you waiting); `--alarm`: you are free, woken only if it fires (the user sees you idle). Default: a pid is a pause, a file or a job an alarm. `--note` reads after \"when\" or \"if\": `the reindex ends`, `the nightly gate goes red`. Your bash commands that go to the background are watched already, as pauses: their end wakes you. Set it and end your turn. No argument: your watches; `--stop` ends one.",
    ),
    cmd(
        "sb taste [add \"<rule>\" [--from \"<where>\"] | remove <n|words>]",
        Who::Everyone,
        "the user's taste rules (~/bise/taste.md, one line each): no argument lists them numbered; `add` keeps a rule he gave (`--from`: where he said it), `remove` drops one by its number or its words. The only way to change that file; the about-you page follows.",
    ),
    cmd(
        "sb people [set <name> \"<who>\" | remove <name>]",
        Who::Everyone,
        "who is who for the user (~/bise/people.md, one line each): no argument lists them; `set` adds a person or replaces what is known about them, `remove` forgets them. The only way to change that file; the about-you page follows.",
    ),
    cmd(
        "sb land [--here] [--add <path>]... \"<message>\"",
        Who::Everyone,
        "commit the files you changed (only yours, never another agent's) with that message. `--here`: on your place's branch. Without it, from a worktree: rebased on main, checked, and main moves to it (pushed when the repo says so). A file another agent also changed is refused: main decides. In a worktree you have alone, every change lands (changed, deleted, renamed or new files, however made: sed, a script, cargo); elsewhere, files you changed with bash land only with `--add <file or folder>`, and the land names every change it left out.",
    ),
    cmd(
        "sb artifact add <path or link> [--title \"<t>\"] [--kind <k>] [--for-you] | sb artifact keep|unkeep <id>... | sb artifact list [<words>] [--agent <a>]... [--app <app>]... [--since last|today|week|older] [--project <p>] [--archived] | sb artifact archive|unarchive <id>... | --agent <a> | --before <date> | --kind <k>",
        Who::Everyone,
        "what you made for the user to look at, in the user's /artifacts (a copy of each version of a file, 50 MB at most). `add` registers it, or its next version for the same path or link, and prints its id; bise pages get in by themselves. `--for-you`: it is for the user (a draft that leaves, what he asked for); else it sits in Between agents. `keep`: in his Kept, the card naming you, for what he will come back to; `unkeep` lets it go (never his own keep). Not code changes (the commit), not scratch files. `list`: the ids, to link them. `archive`: out of the list, and the old versions' copies deleted (the newest stays); `unarchive` brings the row back.",
    ),
    cmd(
        "sb inspect main --origin",
        Who::Task,
        "the user message that led to your creation, verbatim, and main's turn up to the spawn.",
    ),
    cmd(
        "sb spawn <name> --objective \"…\" [--context \"…\"] [--constraint \"…\"]... [--done-when \"…\"] [--report-format \"…\"] [--place new|<agent>|<branch> [--with-changes]] [--feature <name>] [--model <provider/id>] [--effort low|medium|high] [--profile <name>] [--folder \"<theme>/<task>\"] [--attach <path|m_<n>>]... [--forward m_<n>]",
        Who::Main,
        "create a task (names: [a-z0-9-], at most 24 chars). `--forward m_<n>`: that message (the user's ask) goes whole as the brief's last section, its images and files with it; `--objective` is then optional. Where it works: the shared folder by default; `--place new` a new git worktree (`--worktree` says the same); `--place <agent>` or `<branch>` the worktree of agents already on that change (they share it and its branch); `--feature <name>` its own worktree from that feature's tip, landing on the feature. Its model, for its whole life: `--model` the model the task runs on (default: the agents model, `bise config set agents`); `--effort` its reasoning effort (default: the model's); `--profile` a named model + effort from config.toml [profiles.<name>], e.g. fast, deep, review. A model that cannot run (unknown, no key) never fails the spawn: the task runs on the agents default and the answer says what was asked and why.",
    ),
    cmd(
        "sb send <task> --model <provider/id> [--effort <e>] [\"<text>\"]",
        Who::Main,
        "move a task to another model (and effort), from its next turn; with a text, the message goes too.",
    ),
    cmd(
        "sb feature [new|sync|ready|merge|drop|retire|list] <name>",
        Who::Main,
        "feature branches (trunk flow): `new` a local branch from main's tip (an existing local branch is adopted), never pushed; `sync` rebases it on main (merges main in when it holds merges) and moves its agents' worktrees; `ready` runs the check and opens the user's \"ready to try\" item; `merge` (only on the user's go) rebases (a feature that holds merges: one merge commit, never a rebase), checks, moves main, pushes, archives its agents; `drop` (only on the user's word) deletes it, its tip kept in refs/switchboard/trash/; `retire` ends a feature already inside main (refused otherwise): its agents stay and land on main from then on, the branch renamed <name>-retired. No argument: the list.",
    ),
    cmd(
        "sb move <agent> new|shared|<agent>|<branch>",
        Who::Main,
        "move a task that has changed nothing yet to a new worktree, back to the shared folder, or into another agent's worktree.",
    ),
    cmd("sb interrupt <task>", Who::Main, "stop a task's current turn."),
    cmd("sb stop <task> \"<reason>\"", Who::Main, "stop the task."),
    cmd(
        "sb drop <task>",
        Who::Main,
        "stop and archive a task; refused when work could be lost (the user then decides).",
    ),
    cmd(
        "sb send <agent> --reply-to <id> --why \"<reason>\" \"<answer>\"",
        Who::Main,
        "answer an agent's question on the user's behalf; the user sees the answer and the one-sentence why.",
    ),
    cmd(
        "sb notify \"<question for the user>\" [--for <id>] [--open <n>=<artifact>[#<anchor>]]...",
        Who::Main,
        "escalate to the user's inbox as a notification (only you can); with `--for`, the user's answer goes straight to the task that asked. From then on only the user answers or closes it: a reply to that message is refused. `--open 1=<artifact id>[#<block>]`: picking option 1 opens that artifact (a page at that block) in his app and sends nothing; the notification stays until he answers.",
    ),
    cmd(
        "sb notify --withdraw <notification> \"<why>\"",
        Who::Main,
        "take back your own notification when it became moot (the task stopped, the user answered you in chat); the user sees it withdrawn with your why, and the question is yours again. Never to answer in the user's place.",
    ),
    cmd(
        "sb flow [pr|trunk]",
        Who::Main,
        "how this repo ships code: PRs or straight to main, why, and the question to ask the user when it is not set; with `pr` or `trunk`, save the user's answer (never your own pick).",
    ),
    flagged(
        Flag::Tasks,
        "sb task done|reopen|resume|restart|ongoing <id> | sb task pause <id> [--until <18:00|tomorrow 09:00|2h>] | sb task rename|why|goal <id> \"<text>\" | sb task untick <id> <n> | sb task merge <id> --into <id>",
        Who::Main,
        "the user's tasks (`<open_tasks>` in your state). In the turn where you start work for him (a spawn, a forward, a delegation), make its task first: `sb task new \"<name>\" --why \"…\" --done-when \"…\"` (it prints the new id), its name his words starting with a verb, what will be done (\"Fix the login timeout on slow networks\", \"Write the pricing page v2\", never \"Login timeout on slow networks\"); a task he renamed keeps his words, then start its agent with `--task <new id>` so it serves that task alone; or put the work on an open task with `--task <id>`; a plain answer makes none. His words on a task are these verbs (\"pause WhatsApp until Monday\", \"that one is done\", \"merge X into Y\"): `done` only on his word, never on an agent's done; `pause` stops its agents' turns cleanly after a grace and holds their messages until `resume`; `restart`, a stalled task on his word: its failed agents restored, its idle ones told to go on; `ongoing`: a task that never ends. \"Move the trace to the PDF task\": `sb task move <task-id>... --art <id>|--page <id>|--card <n>` (exactly those tasks; `--none` out of every task), on his word only.",
    ),
    cmd("sb rename <task> <new-name>", Who::Main, "rename a task (unique name; the old name still works)."),
    cmd(
        "sb restore <task>",
        Who::Main,
        "reopen a stopped or archived task (and its saved worktree). Use it ONLY when the user explicitly asks; never on your own initiative.",
    ),
    cmd(
        "sb version [list | switch <commit|id|tree> | rollback]",
        Who::Main,
        "the versions of bise itself. Switch or roll back ONLY when the user explicitly asks. Prefer a commit over `tree` when the working tree has work in progress. Before a switch, warn the user about the probation period: the new version is watched for about 2 minutes and rolled back automatically if it fails.",
    ),
    cmd(
        "sb restart [current | <commit>]",
        Who::Main,
        "reload bise safely, like an editor's \"Reload Window\": the hub, every agent's REPL (at its next idle, same session) and the TUI restart on the running version, nothing built, nothing lost. Only when the workspace is bise's own source tree (dev mode), it is unchanged: plain `sb restart` builds the latest commit (HEAD) and restarts on it with the same probation as a switch, `sb restart <commit>` that commit, `sb restart current` restarts the hub on the running version without rebuilding (the agents keep running). Use it ONLY when the user explicitly asks.",
    ),
];

/// The command list of a system prompt: `- `syntax` — doc` per line; a
/// row behind a flag only while `on` holds it.
pub fn command_list(who: &[Who], on: &[Flag]) -> String {
    COMMANDS
        .iter()
        .filter(|c| who.contains(&c.who) && c.flag.is_none_or(|f| on.contains(&f)))
        .map(|c| format!("- `{}` — {}", c.syntax, c.doc))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `sb help`: the syntax of every command, main's last.
pub fn usage() -> String {
    let line = |w: Who| {
        COMMANDS
            .iter()
            .filter(move |c| c.who == w)
            .map(|c| c.syntax)
            .collect::<Vec<_>>()
            .join("\n")
    };
    format!(
        "{}\ntasks only:\n{}\nmain only:\n{}\ntools:
sb worktree <path>|none   (gate.sh new/done) tell the hub you work in that git worktree, or no longer
A text argument `-` reads the text from stdin; <id> is a message id (m_<n>).",
        line(Who::Everyone),
        line(Who::Task),
        line(Who::Main)
    )
}

/// `sb <cmd> --help` (or `-h`): the lines of `usage` for that command,
/// else the whole usage (qa-explore L: `--help` was an unknown option).
pub fn help_for(cmd: &str) -> String {
    let u = usage();
    let pre = format!("sb {}", cmd);
    let mine: Vec<&str> = u
        .lines()
        .filter(|l| l.split(" | ").any(|p| p == pre || p.starts_with(&format!("{} ", pre))))
        .collect();
    if mine.is_empty() {
        u
    } else {
        mine.join("\n")
    }
}

/// Split flags from positional words. `flags` take a value, `switches`
/// do not; a repeated flag accumulates.
/// `sb worktree <path>`: an absolute path must be a git worktree (a
/// `.git` in it) on this machine; the hub checks the rest (absolute,
/// not main). This process runs where the agent works, the hub may not.
/// The answer's tasks when it carries 2+ (sb-core's `several`, architect
/// m_66621 point 3): one line after the result, in the catalog's words,
/// so the agent narrows the next one with --task; "" otherwise.
fn several_line(v: &Value) -> String {
    if v.get("several") != Some(&json!(true)) {
        return String::new();
    }
    let ids: Vec<&str> = v.get("works").and_then(|w| w.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
    format!("\n{}", bise_proto::words::tasks::carries_several(ids.len(), ids.join(", ")))
}

fn worktree_exists(p: &str) -> Result<(), String> {
    let p = p.trim();
    if p.starts_with('/') && !std::path::Path::new(p).join(".git").exists() {
        return Err(format!("sb worktree: {} is not a git worktree (no .git in it)", p));
    }
    Ok(())
}

fn parse_args(
    args: &[String],
    flags: &[&str],
    switches: &[&str],
) -> Result<(Vec<String>, Map<String, Value>), String> {
    let mut pos: Vec<String> = Vec::new();
    let mut opts: Map<String, Value> = Map::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(name) = a.strip_prefix("--") {
            let (name, inline) = match name.split_once('=') {
                Some((n, v)) => (n.to_string(), Some(v.to_string())),
                None => (name.to_string(), None),
            };
            if switches.contains(&name.as_str()) {
                opts.insert(name, json!(true));
            } else if flags.contains(&name.as_str()) {
                let v = match inline {
                    Some(v) => v,
                    None => {
                        i += 1;
                        args.get(i)
                            .cloned()
                            .ok_or(format!("--{} expects a value", name))?
                    }
                };
                match opts.get_mut(&name) {
                    Some(Value::Array(a)) => a.push(json!(v)),
                    Some(prev) => {
                        let p = prev.clone();
                        *prev = json!([p, v]);
                    }
                    None => {
                        opts.insert(name, json!(v));
                    }
                }
            } else {
                return Err(format!("unknown option: --{}", name));
            }
        } else {
            pos.push(a.clone());
        }
        i += 1;
    }
    Ok((pos, opts))
}

fn text_of(words: &[String]) -> Result<String, String> {
    if words.len() == 1 && words[0] == "-" {
        let mut s = String::new();
        std::io::stdin()
            .read_to_string(&mut s)
            .map_err(|e| e.to_string())?;
        return Ok(s.trim().to_string());
    }
    let t = words.join(" ");
    if t.trim().is_empty() {
        return Err("missing text".into());
    }
    Ok(t)
}

fn list_of(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str().map(String::from))
            .collect(),
        Some(Value::String(s)) => vec![s.clone()],
        _ => Vec::new(),
    }
}

/// tasks: `--task <id>` (repeatable, or `a,b`): the works a request
/// carries (docs/tasks.md); none: the caller's turn's.
fn tasks_of(opts: &Map<String, Value>) -> Vec<String> {
    list_of(opts.get("task")).iter().flat_map(|s| s.split(',').map(|x| x.trim().to_string())).filter(|x| !x.is_empty()).collect()
}

/// The first positional word, an agent name (`@name` accepted).
fn agent_arg(pos: &[String], usage: impl Into<String>) -> Result<String, String> {
    pos.first()
        .map(|a| a.trim_start_matches('@').to_string())
        .ok_or_else(|| usage.into())
}

/// `--timeout <s>`, 20 s by default.
fn timeout_of(opts: &Map<String, Value>) -> u64 {
    str_of(opts, "timeout").parse::<u64>().unwrap_or(20)
}

fn str_of(opts: &Map<String, Value>, k: &str) -> String {
    match opts.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a.last().and_then(|x| x.as_str()).unwrap_or("").to_string(),
        _ => String::new(),
    }
}

/// What the agent reads back.
pub fn render(cmd: &str, v: &Value) -> (bool, String) {
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    if v.get("ok") != Some(&json!(true)) {
        let mut e = format!("error: {}", s("error"));
        if !s("hint").is_empty() {
            e.push_str(&format!("\n{}", s("hint")));
        }
        return (false, e);
    }
    let text = match cmd {
        "list" | "tasks" | "inspect" | "history" | "show" | "artifact" => s("text"),
        // `sb project list` answers its text; send and ask, their outbox id
        "project" => match v.get("xid").and_then(|x| x.as_u64()) {
            Some(xid) => format!("sent to {} as x_{} (its answer comes to you from @<project>)", s("project"), xid),
            None => s("text"),
        },
        // issue #4: `sb send <task> --model <id>` alone: the hub's line
        "send" if s("cmd") == "switch" => s("text"),
        "send" => format!("sent {} to {} ({}, thread {}){}", s("message_id"), s("to"), s("delivery"), s("thread"), several_line(v)),
        "ask" | "wait" => match s("type").as_str() {
            // `answers m_8`: the question's id (BISE-110: the TUI hides
            // an `sb ask` box whose question and reply both show)
            "reply" => format!(
                "reply from {} ({}{}{}):\n{}",
                s("from"),
                s("message_id"),
                if s("asked").is_empty() { String::new() } else { format!(", answers {}", s("asked")) },
                if v.get("auto") == Some(&json!(true)) { ", automatic: the end of its turn" } else { "" },
                s("message")
            ),
            _ => format!(
                "incoming message from {} ({}, thread {}{}) — your wait ended so you can answer it:\n{}",
                s("from"),
                s("message_id"),
                s("thread"),
                if v.get("expects_reply") == Some(&json!(true)) { ", expects a reply" } else { "" },
                s("message")
            ),
        },
        "spawn" => format!(
            "agent {} created{}{} — {}; its answer will come back as a message", s("name"),
            // issue #4: `on gpt-9 · low (profile fast)`, or the fallback's words
            if s("model").is_empty() { String::new() } else { format!(" {}", s("model")) },
            v.get("branch").and_then(|b| b.as_str()).map(|b| format!(" in worktree {} (branch {})", s("path"), b)).unwrap_or_default(),
            if v.get("placing") == Some(&json!(true)) { "its worktree is being made: it starts once it is ready (hub-loop)" } else { "it starts now" }
        ) + &several_line(v),
        "switch" => s("text"),
        "drop" => {
            if v.get("dropped") == Some(&json!(true)) {
                "dropped".to_string()
            } else {
                format!("not dropped: {} (notification #{})", s("reason"), v.get("card").and_then(|c| c.as_u64()).unwrap_or(0))
            }
        }
        "withdraw" => format!("notification #{} withdrawn: the user sees why; the question is yours again", v.get("card").and_then(|c| c.as_u64()).unwrap_or(0)),
        "notify" => format!("notification #{} opened for the user", v.get("card").and_then(|c| c.as_u64()).unwrap_or(0)),
        "report" => format!("reported ({})", s("message_id")),
        "follow" if v.get("on") == Some(&json!(false)) => format!("@{} no longer followed", s("agent")),
        "follow" => format!("following @{}: the user hears once when it ends", s("agent")),
        "close" => format!("notification #{} closed", v.get("card").and_then(|c| c.as_u64()).unwrap_or(0)),
        "rename" => format!("renamed: now @{} (the old name still works)", s("name")),
        "restore" => format!("@{} restored", s("name")),
        "isolate" => format!("@{} now works in its own git worktree", s("name")),
        "move" => format!("@{} moved", s("name")),
        // the hub's line: `✓ x landed 1 commit on main (abc1234)`
        "land" => s("text"),
        "every" | "wake" => s("text"),
        "taste" | "people" => s("text"),
        "flow" => s("text"),
        "feature" => s("text"),
        "worktree" if s("path").is_empty() => "the hub knows you work in your own workspace again".to_string(),
        "worktree" => format!("the hub knows you work in {}", s("path")),
        "page" => render_page(v),
        // tasks: list and show answer their text; new its id (the one
        // `--task <id>` takes); the other verbs the task they changed
        "task" if !s("text").is_empty() => s("text"),
        "task" if !s("name").is_empty() => format!("task {} made: {} (your turn serves it; --task {} carries it)", s("id"), s("name"), s("id")),
        "task" if !s("id").is_empty() => format!("task {}: ok", s("id")),
        _ => "ok".to_string(),
    };
    (true, text)
}

/// `sb …` entry point: the process exit code.
/// `sb version [list | switch <commit|id|tree> | rollback]`: the
/// versions of Switchboard itself (a hub op, not an agent request).
fn version(args: &[String]) -> i32 {
    let socket = std::env::var("SB_SOCKET").unwrap_or_default();
    if socket.is_empty() {
        eprintln!("sb : SB_SOCKET manque");
        return 2;
    }
    let what = args.get(1).map(|s| s.as_str()).unwrap_or("list");
    let from = std::env::var("SB_AGENT").unwrap_or_default();
    let req = json!({"op": "version", "do": what, "to": args.get(2).cloned().unwrap_or_default(), "from": from});
    match crate::client::request_retry(
        std::path::Path::new(&socket),
        &req,
        Duration::from_secs(30),
        what == "list",
    ) {
        Ok(v) if v.get("ok") == Some(&json!(false)) => {
            eprintln!(
                "error: {}",
                v.get("error").and_then(|t| t.as_str()).unwrap_or("")
            );
            1
        }
        Ok(v) => {
            println!("{}", v.get("text").and_then(|t| t.as_str()).unwrap_or(""));
            0
        }
        Err(e) => {
            eprintln!("sb : {}", e);
            1
        }
    }
}

pub fn main(args: &[String]) -> i32 {
    if args.first().map(|s| s.as_str()) == Some("version") {
        return version(args);
    }
    if args.first().map(|s| s.as_str()) == Some("restart") {
        // `sb restart [current|<commit>]` (main only): the hub op
        let mut a = vec!["version".to_string(), "restart".to_string()];
        a.extend(args.get(1).cloned());
        return version(&a);
    }
    if let Some(c) = args.first().filter(|_| args.iter().any(|a| a == "--help" || a == "-h")) {
        println!("{}", help_for(c));
        return 0;
    }
    if matches!(args.first().map(String::as_str), Some("help")) {
        println!("{}", usage());
        return 0;
    }
    let req = match build(args) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{}", e);
            return 2;
        }
    };
    let socket = std::env::var("SB_SOCKET").unwrap_or_default();
    let from = std::env::var("SB_AGENT").unwrap_or_default();
    if socket.is_empty() || from.is_empty() {
        eprintln!(
            "sb: SB_SOCKET and SB_AGENT are missing (sb only runs inside a bise agent)"
        );
        return 2;
    }
    let cmd = if matches!(req, bise_proto::sb::Req::Withdraw { .. }) { "withdraw".to_string() } else { args[0].clone() };
    let mut req = req.to_value();
    req["op"] = json!("agent");
    req["from"] = json!(from);
    let own = req.get("timeout_s").and_then(|t| t.as_u64()).unwrap_or(0);
    let (timeout, idempotent) = crate::client::wait_for(&cmd, own);
    match crate::client::request_retry(std::path::Path::new(&socket), &req, timeout, idempotent) {
        Ok(v) => {
            let (ok, text) = render(&cmd, &v);
            if ok {
                println!("{}", text);
                0
            } else {
                eprintln!("{}", text);
                1
            }
        }
        Err(e) => {
            eprintln!("sb : {}", crate::client::said(&cmd, &e));
            1
        }
    }
}

#[cfg(test)]
mod tests;
