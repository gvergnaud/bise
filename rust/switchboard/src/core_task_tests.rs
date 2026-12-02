//! tasks (docs/tasks.md): `sb task` verbs and `--task` through the hub,
//! sb-core's journal lines checked. Out of core_tests.rs (its line limit).

use super::super::*;
use bise_proto::sb::Task;

fn task(t: &mut T, from: &str, req: Task) -> Value {
    let (tok, fx) = t.req(from, AgentReq::Task(req));
    reply(&fx, tok).expect("sb task answers at once")
}

fn new(t: &mut T, from: &str, name: &str, goals: &[&str]) -> String {
    let r = task(t, from, Task::New { name: name.into(), why: "he asked".into(), goals: goals.iter().map(|g| g.to_string()).collect() });
    assert_eq!(r["ok"], true, "{r}");
    r["id"].as_str().unwrap().to_string()
}

fn lines(t: &T, kind: &str) -> Vec<Value> {
    t.journal.borrow().iter().filter(|j| j["type"] == kind).cloned().collect()
}

fn last_msg_to(t: &T, to: &str) -> Value {
    lines(t, "message_sent").into_iter().rev().find(|j| j["msg"]["to"] == to).expect("a message").clone()["msg"].clone()
}

fn send(to: &str, text: &str, task: &[&str]) -> AgentReq {
    AgentReq::Send {
        to: to.into(),
        text: text.into(),
        expect_reply: false,
        reply_to: None,
        queued: false,
        why: String::new(),
        switch: None,
        parts: String::new(),
        attach: Vec::new(),
        fwd: None,
        task: task.iter().map(|s| s.to_string()).collect(),
    }
}

/// The feature flag tasks off (its default, docs/flags.md; his m_68210):
/// `sb task` and his gestures are refused with a word, main's state has no
/// `<open_tasks>` and a delivery no `<task_context>`; the tasks recorded
/// before stay, and come back as they were when it turns on again (laws
/// tasks_off_refuses_task_verbs, tasks_off_no_task_context,
/// a_flip_never_deletes_a_work).
#[test]
fn tasks_off_refuses_every_verb_hides_the_tasks_and_keeps_them() {
    let mut off = T::new();
    let r = task(&mut off, MAIN, Task::New { name: "Native mac".into(), why: String::new(), goals: vec![] });
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["error"].as_str().unwrap_or_default().contains("tasks are off"), "{r}");
    assert!(lines(&off, "work_created").is_empty());

    let mut t = T::with_tasks();
    t.spawn_task("auth");
    let a = new(&mut t, MAIN, "Native mac", &["it builds"]);
    let before = t.journal.borrow().len();
    t.go(Input::Flags { on: vec![] });
    assert_eq!(t.journal.borrow().len(), before, "a flip journals nothing");
    for req in [Task::Done { id: a.clone() }, Task::Rename { id: a.clone(), name: "x".into() }, Task::New { name: "y".into(), why: String::new(), goals: vec![] }] {
        let r = task(&mut t, MAIN, req);
        assert!(r["error"].as_str().unwrap_or_default().contains("tasks are off"), "{r}");
    }
    let fx = t.go(Input::ClientWorkAct { client: 1, req: Task::Done { id: a.clone() } });
    assert!(fx.iter().any(|e| format!("{e:?}").contains("tasks are off")), "his gesture is a notice: {fx:?}");
    // nothing of the task reaches an agent: no state block, no context
    t.hub.contexts_flush(t.env.now);
    let main_ctx = t.hub.contexts.text(MAIN).map(str::to_string);
    assert!(main_ctx.as_deref().is_some_and(|c| !c.contains("<open_tasks>")), "{main_ctx:?}");
    let (_, fx) = t.req(MAIN, send("auth", "start with a repro", &[a.as_str()]));
    let first = say_to(&fx, "auth").or_else(|| steer_to(&fx, "auth")).unwrap_or_default();
    assert!(first.contains("start with a repro") && !first.contains("<task_context>"), "{first}");
    assert_eq!(t.hub.st.works.len(), 1, "the task stays");
    t.go(Input::Flags { on: vec!["tasks".into()] });
    assert_eq!(task(&mut t, MAIN, Task::Done { id: a.clone() })["ok"], true, "on again: as it was");
}

#[test]
fn a_new_task_gets_a_free_id_and_its_maker_serves_it() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Native mac", &["it builds", "he tried it"]);
    let b = new(&mut t, MAIN, "Native mac", &[]);
    assert_eq!((a.as_str(), b.as_str()), ("native-mac", "native-mac-2"), "law work_id_unique");
    let made = lines(&t, "work_created");
    assert_eq!(made.len(), 2);
    assert_eq!(made[0]["work"]["by"], MAIN);
    assert_eq!(made[0]["work"]["goals"].as_array().map(Vec::len), Some(2));
    // law work_birth_takes_turn: main's turn serves both from then
    let turns = lines(&t, "work_turn");
    assert_eq!(turns.last().unwrap()["turn"]["agent"], MAIN, "{turns:?}");
    // a message main sends in that turn carries them
    t.spawn_task("docs");
    t.req(MAIN, send("docs", "go", &[]));
    let m = last_msg_to(&t, "docs");
    assert_eq!(m["works"], json!([a, b]), "law sent_in_turn_carries_turn_works: {m}");
}

#[test]
fn the_task_flag_replaces_the_turns_works_and_an_unknown_id_is_refused() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Native mac", &[]);
    let b = new(&mut t, MAIN, "Digest", &[]);
    t.spawn_task("docs");
    t.req(MAIN, send("docs", "only this one", &[&b]));
    assert_eq!(last_msg_to(&t, "docs")["works"], json!([b]), "law task_flag_replaces_turn_works");
    let (tok, fx) = t.req(MAIN, send("docs", "x", &["nope"]));
    let r = reply(&fx, tok).unwrap();
    assert_eq!(r["ok"], false);
    assert!(r["error"].as_str().unwrap().contains("no task nope"), "{r}");
    // a merged id reads its target (law merge_redirects)
    assert_eq!(task(&mut t, MAIN, Task::Merge { id: b.clone(), into: a.clone() })["ok"], true);
    t.req(MAIN, send("docs", "again", &[&b]));
    assert_eq!(last_msg_to(&t, "docs")["works"], json!([a]));
}

#[test]
fn an_agent_ticks_its_done_when_and_only_main_changes_the_rest() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Native mac", &["it builds", "he tried it"]);
    t.spawn_task("docs");
    // docs' brief came in main's turn: its turn serves the task
    let r = task(&mut t, "docs", Task::Done { id: a.clone() });
    assert_eq!(r["ok"], false, "{r}");
    let r = task(&mut t, "docs", Task::Tick { id: a.clone(), n: 3 });
    assert!(r["error"].as_str().unwrap().contains("no done-when #3"), "{r}");
    assert_eq!(task(&mut t, "docs", Task::Tick { id: a.clone(), n: 1 })["ok"], true);
    // law an_agent_never_acts_as_him: the change is the agent's
    let ch = lines(&t, "work_changed");
    assert_eq!(ch.last().unwrap()["by"], "docs", "{ch:?}");
    assert_eq!(task(&mut t, MAIN, Task::Done { id: a.clone() })["ok"], true);
    let r = task(&mut t, MAIN, Task::Reopen { id: "gone".into() });
    assert!(r["error"].as_str().unwrap().contains("no task gone"), "{r}");
}

#[test]
fn a_report_ticks_a_done_when_of_its_turns_task() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Native mac", &["it builds"]);
    t.spawn_task("docs");
    t.go(Input::ReplReady { agent: "docs".into() });
    let report = AgentReq::Report { kind: "progress".into(), summary: "built".into(), decisions: vec![], step: None, result: None, done_when: Some(1), task: vec![a.clone()] };
    t.req("docs", report);
    let ch = lines(&t, "work_changed");
    let tick = ch.iter().find(|j| j["id"] == a.as_str()).expect("a tick");
    assert_eq!(tick["by"], "docs", "{tick}");
}

#[test]
fn list_and_show_read_the_status_sb_core_computed() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Native mac", &["it builds"]);
    let w = &t.hub.st.works[&a];
    assert_eq!(w.work.name, "Native mac", "the step's view carries the work it made");
    // nobody runs a turn of it yet: Waiting, quiet since its birth
    assert_eq!((w.status.as_str(), w.why.as_str(), w.at), ("waiting", "quiet", Some(t.env.now)), "{w:?}");
    // docs' brief came in main's turn: the turn it starts serves it (law
    // delivered_sets_turn_works): Working, and who
    t.spawn_task("docs");
    let w = &t.hub.st.works[&a];
    assert_eq!(w.work.agents, ["main", "docs"], "{w:?}");
    assert_eq!((w.status.as_str(), w.who.as_str()), ("working", "docs"), "{w:?}");
    let r = task(&mut t, MAIN, Task::List { all: false, check: false });
    let text = r["text"].as_str().unwrap();
    assert!(text.starts_with("native-mac · Native mac · working · docs"), "{text}");
    let r = task(&mut t, MAIN, Task::Show { id: a.clone(), log: false });
    assert!(r["text"].as_str().unwrap().contains("1. [ ] it builds"), "{r}");
    // main sees it in its state, to put new work on it
    let ctx = crate::board::main_context(&t.hub.st, t.env.now, &[], &[], true);
    assert!(ctx.contains("<open_tasks>\nnative-mac · Native mac · working · docs · main, docs\n</open_tasks>"), "{ctx}");
    // done: out of the list, in --all
    assert_eq!(task(&mut t, MAIN, Task::Done { id: a.clone() })["ok"], true);
    let ctx = crate::board::main_context(&t.hub.st, t.env.now, &[], &[], true);
    assert!(!ctx.contains("<open_tasks>"), "a done task is not open: {ctx}");
    assert_eq!(t.hub.st.works[&a].status, "done");
    let open = task(&mut t, MAIN, Task::List { all: false, check: false })["text"].as_str().unwrap().to_string();
    assert!(!open.contains("native-mac"), "{open}");
    let all = task(&mut t, MAIN, Task::List { all: true, check: false })["text"].as_str().unwrap().to_string();
    assert!(all.contains("native-mac · Native mac · done · today"), "{all}");
    let r = task(&mut t, MAIN, Task::Show { id: "nope".into(), log: false });
    assert_eq!(r["ok"], false, "{r}");
}

#[test]
fn his_page_waits_make_needs_you_and_a_ragged_input_is_refused() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Native mac", &[]);
    let b = new(&mut t, MAIN, "Digest", &[]);
    t.go(Input::PageWaits { works: vec![a.clone()], ns: vec![2] });
    assert_eq!((t.hub.st.works[&a].status.as_str(), t.hub.st.works[&a].needs), ("needs_you", 2));
    let r = task(&mut t, MAIN, Task::List { all: false, check: false });
    assert!(r["text"].as_str().unwrap().starts_with("native-mac · Native mac · needs you · 2 questions"), "{r}");
    // the other work's row is untouched: still its last one
    assert_eq!(t.hub.st.works[&b].status, "waiting");
    // two lists of different lengths: refused, the page waits kept
    t.go(Input::PageWaits { works: vec![a.clone(), b.clone()], ns: vec![1] });
    assert_eq!(t.hub.st.works[&a].needs, 2, "a short list is never zipped");
    // his waits answered: back to its status
    t.go(Input::PageWaits { works: vec![], ns: vec![] });
    assert_eq!(t.hub.st.works[&a].status, "waiting");
}

/// his pick on page tasks-fresh (architect m_66713, m_67541): a task
/// whose linked PRs are all merged reads To review about 'merged', never
/// done; one open PR (a draft counts as open) keeps it out; his page wait
/// reads first; the input is the whole set, a ragged one refused.
#[test]
fn a_task_whose_prs_all_merged_reads_merged_never_done() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Native mac", &[]);
    let b = new(&mut t, MAIN, "Digest", &[]);
    let row = |t: &T, id: &str| (t.hub.st.works[id].status.clone(), t.hub.st.works[id].why.clone());
    t.go(Input::PrStates { works: vec![a.clone(), b.clone()], open: vec![0, 1], merged: vec![2, 1] });
    assert_eq!(row(&t, &a), ("to_review".to_string(), "merged".to_string()));
    assert_ne!(row(&t, &b).1, "merged", "an open PR never reads merged");
    assert!(t.hub.st.works[&a].work.done.is_none(), "merged is never done: done is his word");
    // his page wait on it reads first
    t.go(Input::PageWaits { works: vec![a.clone()], ns: vec![1] });
    assert_eq!(row(&t, &a).0, "needs_you");
    t.go(Input::PageWaits { works: vec![], ns: vec![] });
    assert_eq!(row(&t, &a).1, "merged");
    // a ragged input: refused, the counts kept
    t.go(Input::PrStates { works: vec![a.clone(), b.clone()], open: vec![0], merged: vec![1, 1] });
    assert_eq!(row(&t, &a).1, "merged");
    // the whole set: a task no longer in it has no PRs counted
    t.go(Input::PrStates { works: vec![b.clone()], open: vec![0], merged: vec![1] });
    assert_ne!(row(&t, &a).1, "merged");
    assert_eq!(row(&t, &b), ("to_review".to_string(), "merged".to_string()));
}

fn notice_to(fx: &[Effect], client: ClientId) -> Option<String> {
    fx.iter().find_map(|e| match e {
        Effect::ToClient { client: c, body } if *c == client && body["ev"] == "notice" => body["text"].as_str().map(String::from),
        _ => None,
    })
}

#[test]
fn his_gesture_on_a_task_is_made_as_him_and_a_refusal_is_his_notice() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Native mac", &[]);
    // his pause from the desktop: by the user, never an agent
    let fx = t.go(Input::ClientWorkAct { client: 7, req: Task::Pause { id: a.clone(), until_ms: None } });
    assert_eq!(notice_to(&fx, 7), None, "{fx:?}");
    let ch = lines(&t, "work_changed");
    assert_eq!((ch.last().unwrap()["op"].as_str(), ch.last().unwrap()["by"].as_str()), (Some("pause"), Some("user")), "{ch:?}");
    assert_eq!(t.hub.st.works[&a].status, "paused");
    // his gesture starts no turn: no agent serves what he made
    let turns = lines(&t, "work_turn").len();
    let fx = t.go(Input::ClientWorkAct { client: 7, req: Task::New { name: "Digest".into(), why: String::new(), goals: vec![] } });
    assert_eq!(notice_to(&fx, 7), None, "{fx:?}");
    assert_eq!(lines(&t, "work_created").last().unwrap()["work"]["by"], "user");
    assert_eq!(lines(&t, "work_turn").len(), turns, "his new work joins no agent's turn");
    // an unknown task: refused, its word to his client only
    let fx = t.go(Input::ClientWorkAct { client: 7, req: Task::Done { id: "nope".into() } });
    assert!(notice_to(&fx, 7).is_some_and(|n| n.contains("no task nope")), "{fx:?}");
    // the reads are the hub's: a gesture never asks for them
    let fx = t.go(Input::ClientWorkAct { client: 7, req: Task::List { all: false, check: false } });
    assert!(notice_to(&fx, 7).is_some(), "{fx:?}");
}

#[test]
fn his_move_of_an_artifact_or_a_card_is_journaled_and_an_unknown_one_refused() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Native mac", &[]);
    let fx = t.go(Input::ClientWorkMove { client: 7, card: None, art: "a_41".into(), page: false, works: vec![a.clone()] });
    assert_eq!(notice_to(&fx, 7), None, "{fx:?}");
    let m = lines(&t, "art_moved");
    assert_eq!(m.last().unwrap()["moved"], json!({"art": "a_41", "works": [a]}), "{m:?}");
    // the store's Meta is told (its one owner): sb-core keeps no map
    assert!(fx.contains(&Effect::ArtWorks { art: "a_41".into(), works: vec![a.clone()], page: false }), "{fx:?}");
    // a page: typed from the row he acted on, all the way to the store
    let fx = t.go(Input::ClientWorkMove { client: 7, card: None, art: "a_41".into(), page: true, works: vec![a.clone()] });
    assert_eq!(lines(&t, "art_moved").last().unwrap()["moved"]["page"], true);
    assert!(fx.contains(&Effect::ArtWorks { art: "a_41".into(), works: vec![a.clone()], page: true }), "{fx:?}");
    // out of every task: an empty list
    t.go(Input::ClientWorkMove { client: 7, card: None, art: "a_41".into(), page: false, works: vec![] });
    assert_eq!(lines(&t, "art_moved").last().unwrap()["moved"]["art"], "a_41");
    // an unknown card or task: nothing moved, his notice
    let fx = t.go(Input::ClientWorkMove { client: 7, card: Some(99), art: String::new(), page: false, works: vec![a.clone()] });
    assert!(notice_to(&fx, 7).is_some_and(|n| n.contains("no card #99")), "{fx:?}");
    let fx = t.go(Input::ClientWorkMove { client: 7, card: None, art: "a_42".into(), page: false, works: vec!["nope".into()] });
    assert!(notice_to(&fx, 7).is_some(), "{fx:?}");
    assert_eq!(lines(&t, "card_moved").len(), 0);
    assert_eq!(lines(&t, "art_moved").len(), 3);
}

fn interrupted(fx: &[Effect], agent: &str) -> bool {
    fx.iter().any(|e| matches!(e, Effect::Interrupt { agent: a, .. } if a == agent))
}

fn sent_to(t: &T, to: &str) -> Vec<Value> {
    lines(t, "message_sent").into_iter().map(|j| j["msg"].clone()).filter(|m| m["to"] == to).collect()
}

#[test]
fn a_paused_task_notes_its_turn_holds_its_messages_and_stops_it_after_the_grace() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Native mac", &[]);
    // docs's turn serves it (its brief inherits main's turn)
    t.spawn_task("docs");
    assert_eq!(lines(&t, "work_turn").last().unwrap()["turn"]["works"], json!([a]));
    let before = sent_to(&t, "docs").len();
    t.go(Input::ClientWorkAct { client: 7, req: Task::Pause { id: a.clone(), until_ms: None } });
    // the note first (no work: a steer), and one resume note carrying [a]
    let new: Vec<Value> = sent_to(&t, "docs").into_iter().skip(before).collect();
    assert_eq!(new.len(), 2, "{new:?}");
    assert!(new[0]["text"].as_str().unwrap().starts_with(&format!("task {a} is paused: save your work")), "{new:?}");
    assert_eq!(new[0]["works"], Value::Null, "the note carries no work");
    assert_eq!(new[1]["works"], json!([a]), "law pause_queues_one_resume_note_per_agent");
    let note = new[1]["id"].as_u64().unwrap();
    assert!(matches!(t.hub.st.msg_state()[&note], MsgState::Queued { .. }), "held while paused");
    // main's next word on that task waits too (law paused_work_holds_its_deliveries)
    t.req(MAIN, send("docs", "and the icon", &[&a]));
    let held = sent_to(&t, "docs").last().unwrap()["id"].as_u64().unwrap();
    assert!(matches!(t.hub.st.msg_state()[&held], MsgState::Queued { .. }));
    // within the grace: never stopped
    t.env.now += 60_000;
    assert!(!interrupted(&t.go(Input::Tick), "docs"), "law pause_interrupts_only_after_grace");
    // past it, still busy: stopped once, its turn serves nothing
    t.env.now += 61_000;
    assert!(interrupted(&t.go(Input::Tick), "docs"));
    let turn = lines(&t, "work_turn").last().unwrap()["turn"].clone();
    assert_eq!((turn["agent"].as_str(), turn["works"].clone()), (Some("docs"), json!([])), "{turn}");
    t.env.now += 1_000;
    assert!(!interrupted(&t.go(Input::Tick), "docs"), "one stop, never again");
    // his resume: the held messages go, the resume note with them
    t.go(Input::ClientWorkAct { client: 7, req: Task::Resume { id: a.clone() } });
    assert_ne!(t.hub.st.works[&a].status, "paused");
    for id in [note, held] {
        assert_eq!(t.hub.st.msg_state()[&id], MsgState::Delivered, "law work_resume_delivers_held");
    }
}

#[test]
fn a_turn_with_another_open_task_is_never_stopped() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Native mac", &[]);
    let b = new(&mut t, MAIN, "Digest", &[]);
    t.spawn_task("docs");
    assert_eq!(lines(&t, "work_turn").last().unwrap()["turn"]["works"], json!([a, b]));
    t.go(Input::ClientWorkAct { client: 7, req: Task::Pause { id: a.clone(), until_ms: None } });
    let note = sent_to(&t, "docs").into_iter().find(|m| m["text"].as_str().unwrap_or("").contains("is paused")).unwrap();
    assert!(note["text"].as_str().unwrap().ends_with(&format!("then go on with {b}.")), "{note}");
    t.env.now += 200_000;
    assert!(!interrupted(&t.go(Input::Tick), "docs"), "law pause_never_stops_an_agent_with_an_open_work");
}

#[test]
fn a_pause_until_a_time_resumes_by_itself_and_a_stale_end_does_nothing() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Native mac", &[]);
    let until = t.env.now + 10_000;
    t.go(Input::ClientWorkAct { client: 7, req: Task::Pause { id: a.clone(), until_ms: Some(until) } });
    let act = lines(&t, "act_set").last().unwrap()["act"].clone();
    assert_eq!((act["due"].as_u64(), act["what"].clone()), (Some(until), json!({"kind": "work_resume", "work": a})), "law pause_until_is_a_timer");
    assert_eq!(t.hub.st.works[&a].work.until_timer, act["id"].as_u64());
    // paused again with no end: the old act does nothing
    t.go(Input::ClientWorkAct { client: 7, req: Task::Pause { id: a.clone(), until_ms: None } });
    t.env.now = until + 1;
    t.go(Input::Tick);
    assert_eq!(t.hub.st.works[&a].status, "paused", "law pause_without_end_never_resumes");
    // a new end: it resumes when it comes, by bise
    let until = t.env.now + 5_000;
    t.go(Input::ClientWorkAct { client: 7, req: Task::Pause { id: a.clone(), until_ms: Some(until) } });
    t.env.now = until;
    t.go(Input::Tick);
    let ch = lines(&t, "work_changed").last().unwrap().clone();
    assert_eq!((ch["op"].as_str(), ch["by"].as_str()), (Some("resume"), Some("switchboard")), "by bise: {ch}");
    assert_ne!(t.hub.st.works[&a].status, "paused");
}

fn his_words(t: &mut T, to: &str, text: &str) {
    t.go(Input::ClientInput { client: 1, focus: to.into(), text: text.into(), queued: false, parts: String::new(), from: String::new(), works: Vec::new() });
}

fn his_parts(t: &mut T, to: &str, text: &str, parts: &str) {
    t.go(Input::ClientInput { client: 1, focus: to.into(), text: text.into(), queued: false, parts: parts.into(), from: String::new(), works: Vec::new() });
}

/// His m_65766, architect m_65793: Work.said is his words from the
/// message's parts, never the model's template (an image's tag, its
/// path); an image alone says nothing, and the context has no quote line.
#[test]
fn a_tasks_said_is_his_words_never_an_images_tag() {
    let mut t = T::with_tasks();
    let tag = r#"<image name="[Image #1]" path="/Users/g/.bise/images/f8.png" mime="image/png" b64="/h/images/f8.b64">"#;
    let img = r#"{"kind":"image","name":"[Image #1]","source":"/Users/g/.bise/images/f8.png","mime":"image/png"}"#;
    his_parts(&mut t, MAIN, &format!("{tag} the chat takes too much space"), &format!(r#"[{img},{{"kind":"text","text":" the chat takes too much space"}}]"#));
    new(&mut t, MAIN, "Fold the chat", &[]);
    let born = lines(&t, "work_created").last().unwrap().clone();
    assert_eq!(born["work"]["said"], "the chat takes too much space", "{born}");
    // an older message (no parts): its text read back into parts
    his_words(&mut t, MAIN, &format!("{tag} fold it"));
    new(&mut t, MAIN, "Fold it", &[]);
    assert_eq!(lines(&t, "work_created").last().unwrap()["work"]["said"], "fold it");
    // an image alone: no words, no quote line in the joining context
    t.spawn_task("kb");
    his_parts(&mut t, MAIN, tag, &format!("[{img}]"));
    let a = new(&mut t, MAIN, "Look at this", &[]);
    assert!(lines(&t, "work_created").last().unwrap()["work"].get("said").is_none_or(|s| s == ""));
    let ctx = first_delivery(&mut t, "kb", "see", &a);
    assert!(!ctx.contains("He asked") && !ctx.contains("/Users/g/.bise"), "{ctx}");
}

fn his_task_words(t: &mut T, to: &str, text: &str, works: &[&str]) -> Vec<Effect> {
    t.go(Input::ClientInput { client: 1, focus: to.into(), text: text.into(), queued: false, parts: String::new(), from: String::new(), works: works.iter().map(|w| w.to_string()).collect() })
}

#[test]
fn his_task_tab_words_carry_its_task_a_merged_ones_target_and_an_unknown_one_refuses() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Login timeout", &[]);
    let b = new(&mut t, MAIN, "Pricing", &[]);
    // explicit works: exactly them, whatever main's turn serves (law his_task_tab_words_carry_its_task)
    his_task_words(&mut t, MAIN, "new agent on Login timeout: repro on 3G", &[&a]);
    let his = sent_to(&t, MAIN).last().unwrap().clone();
    assert_eq!((his["text"].as_str(), his["works"].clone()), (Some("new agent on Login timeout: repro on 3G"), json!([a])), "{his}");
    // a merged id reads as the task it went into (the --task path)
    let c = new(&mut t, MAIN, "Old login", &[]);
    assert_eq!(task(&mut t, MAIN, Task::Merge { id: c.clone(), into: b.clone() })["ok"], true);
    his_task_words(&mut t, MAIN, "new agent on Old login: the copy", &[&c]);
    assert_eq!(sent_to(&t, MAIN).last().unwrap()["works"], json!([b]));
    // an unknown id: refused with a word, nothing sent (his draft stays in his window)
    let n = sent_to(&t, MAIN).len();
    let fx = his_task_words(&mut t, MAIN, "new agent on Gone: hi", &["gone"]);
    assert_eq!(sent_to(&t, MAIN).len(), n, "nothing sent");
    assert!(format!("{fx:?}").contains("no task gone"), "{fx:?}");
}

#[test]
fn his_task_tab_words_to_a_paused_task_are_never_held() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "WhatsApp", &[]);
    t.spawn_task("wa");
    t.go(Input::ClientWorkAct { client: 7, req: Task::Pause { id: a.clone(), until_ms: None } });
    // his word with works=[the paused one] goes through (law his_words_are_never_held)
    his_task_words(&mut t, "wa", "one more thing", &[&a]);
    let his = sent_to(&t, "wa").last().unwrap().clone();
    assert_eq!(his["works"], json!([a]));
    assert_eq!(t.hub.st.msg_state()[&his["id"].as_u64().unwrap()], MsgState::Delivered);
}

#[test]
fn his_words_reach_a_paused_tasks_agent_and_a_closed_task_releases_what_it_held() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Native mac", &[]);
    t.spawn_task("docs");
    t.go(Input::ClientWorkAct { client: 7, req: Task::Pause { id: a.clone(), until_ms: None } });
    // his word on it goes, paused or not (law his_words_are_never_held)
    his_words(&mut t, "docs", "one more thing");
    let his = sent_to(&t, "docs").last().unwrap().clone();
    assert_eq!((his["text"].as_str(), his["works"].clone()), (Some("one more thing"), json!([a])), "{his}");
    assert_eq!(t.hub.st.msg_state()[&his["id"].as_u64().unwrap()], MsgState::Delivered);
    // main's word on it waits; done on the paused task: what it held goes
    t.req(MAIN, send("docs", "and the icon", &[&a]));
    let held = sent_to(&t, "docs").last().unwrap()["id"].as_u64().unwrap();
    assert!(matches!(t.hub.st.msg_state()[&held], MsgState::Queued { .. }));
    assert_eq!(task(&mut t, MAIN, Task::Done { id: a.clone() })["ok"], true);
    assert_eq!(t.hub.st.works[&a].work.paused, None, "law a_closed_work_holds_nothing");
    assert_eq!(t.hub.st.msg_state()[&held], MsgState::Delivered);
}

#[test]
fn a_merged_paused_task_sends_what_it_held_to_its_target() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Native mac", &[]);
    t.spawn_task("docs");
    t.go(Input::ReplIdle { agent: "docs".into(), leftover: false });
    let b = new(&mut t, MAIN, "Mac app", &[]);
    t.go(Input::ClientWorkAct { client: 7, req: Task::Pause { id: a.clone(), until_ms: None } });
    t.req(MAIN, send("docs", "and the icon", &[&a]));
    let held = sent_to(&t, "docs").last().unwrap()["id"].as_u64().unwrap();
    assert_eq!(task(&mut t, MAIN, Task::Merge { id: a.clone(), into: b.clone() })["ok"], true);
    assert_eq!(t.hub.st.msg_state()[&held], MsgState::Delivered, "law a_merged_work_holds_nothing");
    // delivered, it starts docs's turn and serves the target
    // (merge_redirects at the delivery)
    let turn = lines(&t, "work_turn").last().unwrap()["turn"].clone();
    assert_eq!(turn["agent"], "docs");
    assert!(turn["works"].as_array().unwrap().contains(&json!(b)), "{turn}");
}

#[test]
fn a_timer_of_a_paused_task_waits_and_fires_once_at_its_resume() {
    use crate::every::MIN_MS;
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Digest", &[]);
    t.spawn_task("docs");
    // main's timer carries its turn's work (law timer_carries_turn_works)
    let (tok, fx) = t.req(MAIN, AgentReq::Every(EveryReq::Add { to: "docs".into(), text: "the digest".into(), every_ms: Some(MIN_MS), daily_min: None, until_ms: None, times: Some(2), page: None, name: None }));
    assert_eq!(reply(&fx, tok).unwrap()["ok"], true);
    t.go(Input::ClientWorkAct { client: 7, req: Task::Pause { id: a.clone(), until_ms: None } });
    let fired = |t: &T| lines(t, "every_fired");
    for k in 1..=3 {
        t.env.now += MIN_MS + 1;
        t.go(Input::Tick);
        assert_eq!(fired(&t).len(), 0, "tick {k}: held while its task is paused");
    }
    t.go(Input::ClientWorkAct { client: 7, req: Task::Resume { id: a.clone() } });
    t.env.now += 1_000;
    t.go(Input::Tick);
    assert_eq!(fired(&t).len(), 1, "the missed ones fire once");
    assert_eq!(fired(&t)[0]["fired"], 1, "--times counts the catch-up as one");
    t.env.now += 1_000;
    t.go(Input::Tick);
    assert_eq!(fired(&t).len(), 1);
}

#[test]
fn a_timer_whose_end_passed_while_paused_ends_and_never_fires() {
    use crate::every::MIN_MS;
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Digest", &[]);
    t.spawn_task("docs");
    let end = t.env.now + 2 * MIN_MS + 500;
    let (tok, fx) = t.req(MAIN, AgentReq::Every(EveryReq::Add { to: "docs".into(), text: "the digest".into(), every_ms: Some(MIN_MS), daily_min: None, until_ms: Some(end), times: None, page: None, name: None }));
    assert_eq!(reply(&fx, tok).unwrap()["ok"], true);
    t.go(Input::ClientWorkAct { client: 7, req: Task::Pause { id: a.clone(), until_ms: None } });
    for _ in 0..4 {
        t.env.now += MIN_MS + 1;
        t.go(Input::Tick);
    }
    let stop = lines(&t, "every_stop");
    assert_eq!(stop.last().map(|s| s["why"].clone()), Some(json!("its end time passed")), "{stop:?}");
    t.go(Input::ClientWorkAct { client: 7, req: Task::Resume { id: a.clone() } });
    t.env.now += 1_000;
    t.go(Input::Tick);
    assert!(lines(&t, "every_fired").is_empty(), "law until_passed_while_paused_never_fires");
}

/// architect m_64926: a watch carries its setter's turn's works; its hit
/// goes out with them (law watch_carries_turn_works), and a done task
/// never holds it (law a_done_works_watch_is_never_held).
#[test]
fn a_watch_carries_its_turns_works_and_a_done_task_never_holds_its_wake() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Digest", &[]);
    let spec = crate::wake::Spec { what: crate::wake::What::Pid { pid: 4242, start: String::new() }, tail: None, note: "the build".into() };
    t.req(MAIN, AgentReq::Wake(WakeReq::Add { spec: spec.json(), max_ms: Some(crate::wake::MAX_DEFAULT_MS), then: None }));
    let set = lines(&t, "wake_set");
    let w = &set.last().expect("a wake_set line")["watch"];
    assert_eq!(w["works"], json!([a]), "{w}");
    let id = w["id"].as_u64().unwrap();
    assert_eq!(task(&mut t, MAIN, Task::Done { id: a.clone() })["ok"], true);
    t.go(Input::WakeHit { id, text: "pid 4242 ended · after 5s · the build".into(), rc: None, tail: vec![], after_ms: 5_000 });
    let m = last_msg_to(&t, MAIN);
    assert_eq!((m["from"].as_str(), m["works"].clone()), (Some("switchboard"), json!([a])), "{m}");
    assert!(!matches!(t.hub.st.msg_state()[&m["id"].as_u64().unwrap()], MsgState::Queued { .. }), "a done task holds nothing");
}

fn report(t: &mut T, from: &str, kind: &str, summary: &str) {
    t.req(from, AgentReq::Report { kind: kind.into(), summary: summary.into(), decisions: vec![], step: None, result: None, done_when: None, task: Vec::new() });
}

fn report_cards(t: &T, agent: &str) -> Vec<u64> {
    t.hub.st.cards.values().filter(|c| c.from_report && c.agent == agent).map(|c| c.id).collect()
}

/// spec tasks-center row 63, architect m_64926/m_64931: an agent's `sb
/// report blocked` opens ONE card for him (law
/// blocked_report_opens_one_card), main's notice names it; his answer
/// reaches that agent with the card's works and closes it (law
/// his_answer_on_a_blocked_card_reaches_its_agent); a progress report
/// closes the next one (law blocked_card_ends_when_it_moves_on).
#[test]
fn a_blocked_report_is_one_card_his_answer_reaches_its_agent_and_moving_on_closes_it() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Shared KB", &[]);
    t.spawn_task("kb");
    t.go(Input::ReplIdle { agent: "kb".into(), leftover: false });
    t.req(MAIN, send("kb", "build the KB", &[a.as_str()]));
    report(&mut t, "kb", "blocked", "create the KB bise-poc first");
    let ids = report_cards(&t, "kb");
    assert_eq!(ids.len(), 1, "{:?}", t.hub.st.cards);
    let c = &t.hub.st.cards[&ids[0]];
    assert_eq!((c.kind.as_str(), c.works.clone()), ("blocked", vec![a.clone()]), "the wire kind stays, the card carries its task");
    let named = format!("card #{}", ids[0]);
    assert!(t.hub.st.msgs().values().any(|m| m.to == MAIN && t.hub.st.text(m.id).contains(&named)), "main's notice names the card");
    report(&mut t, "kb", "blocked", "still blocked");
    assert_eq!(t.hub.st.cards.values().filter(|c| c.agent == "kb").count(), 1, "one card, never two");
    t.go(Input::UserCmd { client: 1, focus: MAIN.into(), cmd: UserCmd::Answer { card: ids[0], text: "done, it's created".into(), parts: String::new() } });
    assert!(t.hub.st.cards.is_empty(), "answering closes it");
    let m = last_msg_to(&t, "kb");
    assert_eq!((m["from"].as_str(), m["works"].clone()), (Some("user"), json!([a])), "{m}");
    report(&mut t, "kb", "blocked", "a key now");
    assert_eq!(report_cards(&t, "kb").len(), 1);
    report(&mut t, "kb", "progress", "unblocked");
    assert!(report_cards(&t, "kb").is_empty(), "it moved on: its card closes");
}

/// architect m_64931: the fact decides, never the kind: main's own card
/// of kind "blocked" stays when its agent moves on (law
/// a_notify_blocked_card_never_ends_on_moved_on).
#[test]
fn a_blocked_card_main_opened_stays_when_the_agent_moves_on() {
    let mut t = T::with_tasks();
    t.spawn_task("kb");
    t.req("kb", AgentReq::Status { status: Declared::Blocked, note: "need a key".into() });
    assert!(t.hub.st.cards.is_empty(), "sb status blocked opens no card");
    report(&mut t, "kb", "blocked", "need a key");
    let id = report_cards(&t, "kb")[0];
    t.req("kb", AgentReq::Status { status: Declared::Working, note: String::new() });
    assert!(!t.hub.st.cards.contains_key(&id), "status working closes it");
}

/// tasks-qa (architect m_65127): an agent's blocked report is HIS card:
/// it reaches the client's cards (model::user_card) and an sb-core
/// restarted on the journal keeps it open (cardkind.bend user_card: laws
/// a_report_blocked_card_reaches_his_inbox, legacy_blocked_still_closes_at_boot).
/// On a live hub it was dropped from hub/cards and closed at boot while
/// its task said Needs you.
#[test]
fn a_blocked_report_card_reaches_his_inbox_and_survives_a_restart() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Shared KB", &[]);
    t.spawn_task("kb");
    t.go(Input::ReplIdle { agent: "kb".into(), leftover: false });
    t.req(MAIN, send("kb", "build the KB", &[a.as_str()]));
    report(&mut t, "kb", "blocked", "create the KB bise-poc first");
    let ids = report_cards(&t, "kb");
    assert_eq!(ids.len(), 1);
    let (his, _) = crate::proto_view::cards(&t.hub.snapshot(1_000), "p", 1_000, crate::model::user_kind);
    assert!(his.iter().any(|c| c.id == ids[0]), "his inbox has the blocked card: {his:?}");
    let journal = t.journal.clone();
    t.hub.set_revive(Revive::new(Box::new(move || journal.borrow().clone()), Box::new(|_| {})));
    t.hub.kill_core();
    t.user(MAIN, "hello");
    assert!(t.hub.st.cards.contains_key(&ids[0]), "the card survives the restart: {:?}", t.hub.st.cards);
    assert_eq!(t.hub.st.works[&a].status, "needs_you");
}

/// tasks-qa (architect m_65127): a mid-turn birth (an agent's `sb task
/// new`) updates that agent's row: the shell's mirror of its turn_works,
/// which stamps the artifacts, pages and lands of the rest of the turn
/// (daemon/art.rs art_turn_works). On a live hub the artifact added right
/// after carried none.
#[test]
fn a_mid_turn_birth_reaches_the_shells_turn_works() {
    let mut t = T::with_tasks();
    t.spawn_task("docs");
    t.go(Input::ReplIdle { agent: "docs".into(), leftover: false });
    his_words(&mut t, "docs", "the docs look stale");
    let b = new(&mut t, "docs", "Docs cleanup", &[]);
    assert_eq!(t.hub.st.agents["docs"].turn_works.clone().unwrap_or_default(), vec![b], "the mirror's turn_works has the new task");
}

/// tasks-qa (architect m_65127): his plain words to main carry no task,
/// even when main's turn serves exactly one (law
/// his_plain_words_to_main_carry_no_works); main's new task's agent,
/// sent with --task <new id>, serves that one alone. On a live hub the
/// new agent's brief carried the old task and the new one.
#[test]
fn his_new_ask_to_main_after_a_report_starts_a_task_alone() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Login timeout", &[]);
    t.spawn_task("fixer");
    t.go(Input::ReplIdle { agent: "fixer".into(), leftover: false });
    assert_eq!(t.hub.st.agents[MAIN].turn_works.clone().unwrap_or_default(), vec![a.clone()], "main's turn serves one task");
    his_words(&mut t, MAIN, "also: write the release notes");
    assert_eq!(sent_to(&t, MAIN).last().unwrap()["works"], Value::Null, "his plain words to main carry none");
    let b = new(&mut t, MAIN, "Release notes", &[]);
    t.spawn_task("writer");
    t.req(MAIN, send("writer", "write them", &[b.as_str()]));
    assert_eq!(last_msg_to(&t, "writer")["works"], json!([b]), "--task <new id> replaces the turn's works");
    // to another agent, the single-task rule still holds
    t.req(MAIN, send("fixer", "go", &[a.as_str()]));
    his_words(&mut t, "fixer", "one more thing");
    assert_eq!(sent_to(&t, "fixer").last().unwrap()["works"], json!([a]));
}

/// roma idea 5 (laws work_context_only_for_new_works,
/// work_context_for_a_joined_work): an agent's first delivery for a task
/// it never served carries the task's context in front of its messages
/// (Fx deliver's ctx, a hub part); its next one for the same task none.
#[test]
fn a_joining_agent_gets_its_tasks_context_once() {
    let mut t = T::with_tasks();
    // spawned before the task: its brief serves none
    t.spawn_task("auth");
    let a = new(&mut t, MAIN, "Fix the login timeout", &["it logs in on 3G"]);
    let (_, fx) = t.req(MAIN, send("auth", "start with a repro", &[a.as_str()]));
    let first = say_to(&fx, "auth").or_else(|| steer_to(&fx, "auth")).unwrap_or_default();
    assert!(first.contains("<task_context>"), "the first delivery joins it: {first}");
    assert!(first.contains(&format!("## Task `{a}`: Fix the login timeout")), "{first}");
    assert!(first.contains("- [ ] it logs in on 3G"), "{first}");
    // the context comes before the message, never inside it
    assert!(first.find("</task_context>").unwrap() < first.find("start with a repro").unwrap(), "{first}");
    let m = last_msg_to(&t, "auth");
    let sent = lines(&t, "message_sent").into_iter().rev().find(|j| j["msg"]["id"] == m["id"]).unwrap();
    assert!(!sent["text"].as_str().unwrap_or_default().contains("task_context"), "his words stay his: {sent}");
    t.turn("auth", "repro done");
    let (_, fx) = t.req(MAIN, send("auth", "and now the fix", &[a.as_str()]));
    let next = say_to(&fx, "auth").or_else(|| steer_to(&fx, "auth")).unwrap_or_default();
    assert!(next.contains("and now the fix") && !next.contains("<task_context>"), "it serves it already: {next}");
}

/// roma idea 5: an agent spawned for a task (its brief carries the task)
/// joins it at its brief: the brief's delivery has the context.
#[test]
fn an_agent_spawned_for_a_task_reads_its_context_with_its_brief() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Write the pricing page v2", &[]);
    t.spawn_task("pricing");
    // the brief went out in the spawn's steps; the agent's first turn reads it
    let fx = t.turn("pricing", "on it");
    let _ = fx;
    let sent = lines(&t, "message_sent").into_iter().find(|j| j["msg"]["to"] == "pricing").expect("its brief");
    assert_eq!(sent["msg"]["works"], json!([a]), "its brief carries its task: {sent}");
    let turns = lines(&t, "work_turn");
    assert!(turns.iter().any(|j| j["turn"]["agent"] == "pricing"), "it joined at its brief: {turns:?}");
}

/// chunk 2b (architect m_65554, m_65555): Restart is its own fact. His
/// Restart journals `restart` by him; its failed agent is restored once
/// and told, with works exactly [id]; its idle one told; the failure's
/// lifecycle line carries the turn's works (the Log's Break). Main's
/// restart is by main and says so. A paused or done task refuses it. A
/// restored agent that fails again stays failed: no retry of its own.
#[test]
fn a_restart_restores_its_failed_agent_once_tells_the_idle_one_and_says_who() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Fix the login timeout", &[]);
    t.spawn_task("auth");
    t.spawn_task("kb");
    t.go(Input::ReplIdle { agent: "auth".into(), leftover: false });
    t.go(Input::ReplIdle { agent: "kb".into(), leftover: false });
    t.req(MAIN, send("auth", "fix it", &[a.as_str()]));
    t.req(MAIN, send("kb", "find the cause", &[a.as_str()]));
    report(&mut t, "auth", "failed", "the proxy is down");
    let broke = lines(&t, "lifecycle").into_iter().rev().find(|j| j["name"] == "auth").unwrap();
    assert_eq!((broke["lifecycle"].as_str(), broke["works"].clone()), (Some("failed"), json!([a])), "the Break's stamp: {broke}");
    assert_eq!(t.hub.st.agents["auth"].lifecycle, Lifecycle::Failed);
    t.turn("kb", "looked");
    let before = lines(&t, "message_sent").len();
    t.go(Input::ClientWorkAct { client: 7, req: Task::Restart { id: a.clone() } });
    let ch = lines(&t, "work_changed").last().unwrap().clone();
    assert_eq!((ch["op"].as_str(), ch["by"].as_str()), (Some("restart"), Some("user")), "his typed fact: {ch}");
    assert_eq!(t.hub.st.agents["auth"].lifecycle, Lifecycle::Active, "its failed agent restored");
    let notes: Vec<Value> = lines(&t, "message_sent").into_iter().skip(before).map(|j| j["msg"].clone()).filter(|m| m["from"] == "switchboard" || m["from"] == "hub").collect();
    let to: Vec<&str> = notes.iter().map(|m| m["to"].as_str().unwrap_or_default()).collect();
    assert!(to.contains(&"auth") && to.contains(&"kb") && !to.contains(&MAIN), "one note each, main aside: {notes:?}");
    assert!(notes.iter().all(|m| m["works"] == json!([a])), "law restart_note_carries_only_its_work: {notes:?}");
    let said = t.hub.st.text(notes[0]["id"].as_u64().unwrap());
    assert!(said.starts_with("The user restarted task"), "{said}");
    // it fails again: it stays failed until the next Restart, his act again
    report(&mut t, "auth", "failed", "still down");
    t.go(Input::Tick);
    assert_eq!(t.hub.st.agents["auth"].lifecycle, Lifecycle::Failed, "no retry of its own");
    // main's restart is main's, said as main's
    let r = task(&mut t, MAIN, Task::Restart { id: a.clone() });
    assert_eq!(r["ok"], true, "{r}");
    let ch = lines(&t, "work_changed").last().unwrap().clone();
    assert_eq!(ch["by"], "main", "law a_restart_by_main_never_says_him");
    let last = lines(&t, "message_sent").into_iter().rev().find(|j| j["msg"]["to"] == "auth").unwrap();
    assert!(last["msg"]["text"].as_str().unwrap_or_default().starts_with("main restarted task"), "{last}");
    // refused on a paused task, then on a done one
    t.go(Input::ClientWorkAct { client: 7, req: Task::Pause { id: a.clone(), until_ms: None } });
    let fx = t.go(Input::ClientWorkAct { client: 7, req: Task::Restart { id: a.clone() } });
    assert!(notice_to(&fx, 7).is_some_and(|n| n.contains("is paused")), "{:?}", notice_to(&fx, 7));
    t.go(Input::ClientWorkAct { client: 7, req: Task::Done { id: a.clone() } });
    let fx = t.go(Input::ClientWorkAct { client: 7, req: Task::Restart { id: a.clone() } });
    assert!(notice_to(&fx, 7).is_some_and(|n| n.contains("reopen it first")), "{:?}", notice_to(&fx, 7));
}

/// Move to task… F9e (architect m_65565): main's `sb task move` on his
/// word is the same step as his gesture, journaled by main (the Log
/// says "main moved…"); an agent's is refused; his own carries no `by`.
#[test]
fn main_moves_on_his_word_by_main_and_an_agent_never_moves() {
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Fix the login timeout", &[]);
    let b = new(&mut t, MAIN, "Write the PDF export", &[]);
    t.spawn_task("auth");
    let r = task(&mut t, MAIN, Task::Move { card: None, art: "a_41".into(), page: false, works: vec![b.clone()] });
    assert_eq!(r["ok"], true, "{r}");
    let m = lines(&t, "art_moved").last().unwrap().clone();
    assert_eq!((m["moved"]["works"].clone(), m["moved"]["by"].as_str()), (json!([b]), Some("main")), "law a_move_by_main_says_main: {m}");
    let r = task(&mut t, "auth", Task::Move { card: None, art: "a_41".into(), page: false, works: vec![a.clone()] });
    assert_eq!(r["ok"], false, "an agent never moves: {r}");
    assert_eq!(lines(&t, "art_moved").len(), 1);
    let r = task(&mut t, MAIN, Task::Move { card: Some(99), art: String::new(), page: false, works: vec![a.clone()] });
    assert_eq!(r["ok"], false, "no such card: {r}");
    // his gesture: no `by` on its line (an older line reads the same)
    t.go(Input::ClientWorkMove { client: 7, card: None, art: "a_41".into(), page: false, works: vec![a.clone()] });
    let m = lines(&t, "art_moved").last().unwrap().clone();
    assert_eq!(m["moved"].get("by"), None, "{m}");
}

fn first_delivery(t: &mut T, to: &str, text: &str, a: &str) -> String {
    let (_, fx) = t.req(MAIN, send(to, text, &[a]));
    say_to(&fx, to).or_else(|| steer_to(&fx, to)).unwrap_or_default()
}

/// roma idea 5, chunk 3b (tasks-ux m_65542, architect m_65544): the
/// context quotes his words (Work.said: the shell reads them, sb-core
/// stamps them once at birth), says what waits on him and who does what
/// before the reports, and its last line points to the task's Log, kept
/// when the cap cuts the rest.
#[test]
fn a_joining_agents_context_quotes_him_says_what_waits_and_ends_on_its_log() {
    let mut t = T::with_tasks();
    t.spawn_task("kb");
    t.spawn_task("auth");
    t.go(Input::ReplIdle { agent: "kb".into(), leftover: false });
    his_words(&mut t, MAIN, "the login  times out on 3G: fix it");
    let a = new(&mut t, MAIN, "Fix the login timeout", &[]);
    let born = lines(&t, "work_created").last().unwrap().clone();
    assert_eq!(born["work"]["said"], "the login times out on 3G: fix it", "his words, one line: {born}");
    t.req(MAIN, send("kb", "find the cause", &[a.as_str()]));
    report(&mut t, "kb", "blocked", "need the 3G trace from you");
    t.req("kb", AgentReq::Status { status: Declared::Blocked, note: "reading the proxy logs".into() });
    let ctx = first_delivery(&mut t, "auth", "write the fix", &a);
    let at = |s: &str| ctx.find(s).unwrap_or_else(|| panic!("{s:?} missing: {ctx}"));
    // the order a cut keeps: his words, what waits on him, its agents, then the reports
    let order = [
        "He asked: “the login times out on 3G: fix it”",
        "Waiting on the user now",
        "- blocked: need the 3G trace from you",
        "Its agents:",
        "- kb: reading the proxy logs",
        "Its agents' newest reports:",
    ];
    assert!(order.windows(2).all(|p| at(p[0]) < at(p[1])), "{ctx}");
    let more = format!("More: sb task show {a} --activity");
    let block = &ctx[..at("</task_context>")];
    assert!(block.trim_end().ends_with(&more), "the Activity's pointer is its last line: {ctx}");
    // a task over the cap: cut from the end, the pointer stays last
    let long = "word ".repeat(600);
    let r = task(&mut t, MAIN, Task::New { name: "Rewrite the docs".into(), why: long, goals: vec![] });
    let b = r["id"].as_str().unwrap().to_string();
    let ctx = first_delivery(&mut t, "auth", "and the docs", &b);
    let inner = ctx.split("<task_context>").nth(1).and_then(|s| s.split("</task_context>").next()).unwrap_or_default().trim();
    assert!(inner.chars().count() <= 2000, "capped: {}", inner.chars().count());
    assert!(inner.starts_with(&format!("## Task `{b}`")) && inner.ends_with(&format!("More: sb task show {b} --activity")), "{inner}");
}

/// page tasks-true (his dashboard, architect m_67725): a task whose own
/// agent said done reads To review about 'finished', whatever main's own
/// watch (law mains_waits_never_count), a long-running agent's timer set
/// for another task (law a_wait_counts_for_its_own_works) and an agent
/// once steered in that moved on (law an_agent_that_moved_on_never_holds_review).
#[test]
fn a_finished_task_reads_to_review_whatever_mains_watch_and_agents_that_moved_on() {
    use crate::every::MIN_MS;
    let mut t = T::with_tasks();
    let a = new(&mut t, MAIN, "Rename the bots", &[]);
    let b = new(&mut t, MAIN, "Monitor the runtime", &[]);
    let row = |t: &T, id: &str| (t.hub.st.works[id].status.clone(), t.hub.st.works[id].why.clone());
    // its own agent works on a, then says done
    t.spawn_task("own");
    t.go(Input::ReplIdle { agent: "own".into(), leftover: false });
    t.req(MAIN, send("own", "rename them", &[&a]));
    // a long-running agent once on a, now on b, still working, with a timer for b
    t.spawn_task("rev");
    t.go(Input::ReplIdle { agent: "rev".into(), leftover: false });
    t.req(MAIN, send("rev", "review the rename", &[&a]));
    t.go(Input::ReplIdle { agent: "rev".into(), leftover: false });
    t.req(MAIN, send("rev", "watch the runtime", &[&b]));
    t.req("rev", AgentReq::Status { status: Declared::Working, note: String::new() });
    let (tok, fx) = t.req("rev", AgentReq::Every(EveryReq::Add { to: "rev".into(), text: "poll".into(), every_ms: Some(MIN_MS), daily_min: None, until_ms: None, times: None, page: None, name: None }));
    assert_eq!(reply(&fx, tok).unwrap()["ok"], true);
    // main's own watch (its RAM alarm), its turn on every task
    let spec = crate::wake::Spec { what: crate::wake::What::Pid { pid: 4242, start: String::new() }, tail: None, note: "RAM".into() };
    t.req(MAIN, AgentReq::Wake(WakeReq::Add { spec: spec.json(), max_ms: Some(crate::wake::MAX_DEFAULT_MS), then: None }));
    assert!(t.hub.st.works[&a].work.agents.contains(&"rev".to_string()), "rev was steered in");
    t.go(Input::ReplIdle { agent: "own".into(), leftover: false });
    t.go(Input::ReplIdle { agent: MAIN.into(), leftover: false });
    t.req("own", AgentReq::Status { status: Declared::Done, note: String::new() });
    assert_eq!(row(&t, &a), ("to_review".to_string(), "finished".to_string()), "{:?}", t.hub.st.works[&a]);
    assert!(t.hub.st.works[&a].work.done.is_none(), "finished is never done: done is his word");
    // b: rev works on it; idle, its timer set for b makes b wait
    assert_eq!(row(&t, &b), ("working".to_string(), "agent".to_string()));
    t.go(Input::ReplIdle { agent: "rev".into(), leftover: false });
    assert_eq!(row(&t, &b), ("waiting".to_string(), "timer".to_string()));
}

/// tasks-ux m_67726's guard: his dashboard's shapes (fake names), every
/// cause of page tasks-true's audit at once: main's own watch on every
/// task, a long-running reviewer steered into all of them then moved on
/// with its own timer, a page wait. The list counts what is true: the
/// finished ones To review, the live one Working, his page's Needs you,
/// the one whose own agent waits on its watch Waiting, his done Done.
#[test]
fn his_dashboards_shapes_read_true_counts() {
    use crate::every::MIN_MS;
    let mut t = T::with_tasks();
    let ids: Vec<String> = ["fin-1", "fin-2", "fin-3", "live", "his", "watching", "closed"].iter().map(|n| new(&mut t, MAIN, n, &[])).collect();
    let spec = |note: &str| crate::wake::Spec { what: crate::wake::What::Pid { pid: 4242, start: String::new() }, tail: None, note: note.into() };
    // main's RAM alarm, its turn on every task
    t.req(MAIN, AgentReq::Wake(WakeReq::Add { spec: spec("RAM").json(), max_ms: Some(crate::wake::MAX_DEFAULT_MS), then: None }));
    // each task's own agent
    for (i, id) in ids.iter().enumerate() {
        let a = format!("own-{i}");
        t.spawn_task(&a);
        t.go(Input::ReplIdle { agent: a.clone(), leftover: false });
        t.req(MAIN, send(&a, "do it", &[id]));
    }
    // a reviewer steered into every task, then on to its own one, with a timer
    t.spawn_task("rev");
    for id in &ids {
        t.req(MAIN, send("rev", "review it", &[id]));
    }
    t.go(Input::ReplIdle { agent: "rev".into(), leftover: false });
    t.req(MAIN, send("rev", "keep watching", &[&ids[3]]));
    t.req("rev", AgentReq::Every(EveryReq::Add { to: "rev".into(), text: "poll".into(), every_ms: Some(MIN_MS), daily_min: None, until_ms: None, times: None, page: None, name: None }));
    t.go(Input::ReplIdle { agent: "rev".into(), leftover: false });
    t.go(Input::ReplIdle { agent: MAIN.into(), leftover: false });
    // the finished ones' agents said done; 'his' agent too; 'closed' he marked done
    for i in [0, 1, 2, 4, 6] {
        let a = format!("own-{i}");
        t.go(Input::ReplIdle { agent: a.clone(), leftover: false });
        t.req(&a, AgentReq::Status { status: Declared::Done, note: String::new() });
    }
    assert_eq!(task(&mut t, MAIN, Task::Done { id: ids[6].clone() })["ok"], true);
    // 'watching': its own agent waits on its build, idle
    t.req("own-5", AgentReq::Wake(WakeReq::Add { spec: spec("the build").json(), max_ms: Some(crate::wake::MAX_DEFAULT_MS), then: None }));
    t.go(Input::ReplIdle { agent: "own-5".into(), leftover: false });
    // 'live': its own agent is in a turn (own-3 stays busy); 'his': a step of his on its page
    t.go(Input::PageWaits { works: vec![ids[4].clone()], ns: vec![1] });
    let st = |id: &str| (t.hub.st.works[id].status.clone(), t.hub.st.works[id].why.clone());
    let got: Vec<(String, String)> = ids.iter().map(|id| st(id)).collect();
    let want = |s: &str, w: &str| (s.to_string(), w.to_string());
    assert_eq!(
        got,
        vec![
            want("to_review", "finished"),
            want("to_review", "finished"),
            want("to_review", "finished"),
            want("working", "agent"),
            want("needs_you", ""),
            want("waiting", "watch"),
            want("done", ""),
        ],
        "the audit's shapes, counted true"
    );
}
