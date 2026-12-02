# bend/laws/flags.bend: feature flags in sb-core (hub/flags.bend, core.bend's
# req_task.gate and flags_in; docs/flags.md, architect m_65250). Closed by
# bend/proofs/flags.bend; the gate checks every bend/proofs/*.bend.
import Base
import ../vendor/json.bend as J
import ../hub/gen/state.bend as HS
import ../hub/core.bend as HC
import ../hub/cx.bend as HX
import ../hub/flags.bend as HFL
import ../hub/disk.bend as HDK
# sb-core reads its words by their area's name (tests/words_read_check.py)
import ../hub/gen/words.bend as core

# LAW: with the flag tasks off, `sb task` (an agent's request, or his
# gesture in the app) is refused with a word, whatever its verb, and
# nothing else happens: no work is made or changed.
law tasks_off_refuses_task_verbs:
  for -o: HS.St
  for +cx: HX.Cx<o>
  for +a: HC.TAsk
  for +from: String
  for +q: J.Json
  {HC.req_task.gate(o, False{}, cx, a, from, q) == HC.task_err(o, a, cx, core.tasks_off()) : HX.Cx<o>}

# LAW: a flip of the flags (IFlags) changes only the runtime: the hub's
# state (its works included) and the step's effects stay as they were,
# so turning tasks off never deletes a work or journals a line.
law a_flip_never_deletes_a_work:
  for -o: HS.St
  for +cx: HX.Cx<o>
  for +on: List<&2, String>
  {HX.Cx.c(o, HC.flags_in(o, cx, on)) == HX.Cx.c(o, cx) : HX.Core<o>}

# LAW: a core no IFlags reached has every flag off (a flag unknown is off).
law no_input_is_off:
  for +name: String
  {HFL.on(Nil{}, name) == False{} : Bool}

# LAW: after IFlags naming tasks, tasks is on, whatever the runtime held.
law flags_naming_tasks_turn_it_on:
  for +xs: List<&2, HX.Kv>
  {HFL.on(HFL.set(xs, [HFL.TASKS()]), HFL.TASKS()) == True{} : Bool}

# LAW: an IFlags without tasks turns a tasks that was on off.
law flags_without_tasks_turn_it_off:
  {HFL.on(HFL.set([HX.Kv{HFL.KEY(HFL.TASKS()), "1"}], Nil{}), HFL.TASKS()) == False{} : Bool}

# LAW: the 'flag/' keys are flags.bend's alone, and a flags input keeps
# every other entry of R.last as it was (architect m_65393): an entry that
# is not a flag's comes out of set() in its place, whatever `on` says.
law set_keeps_what_is_not_a_flag:
  for +k: String
  for +v: String
  for +t: List<&2, HX.Kv>
  for +on: List<&2, String>
  {HFL.set(HX.Kv{k, v} <> t, on) == Bool.pick(List<&2, HX.Kv>, HFL.is_key(k), HFL.set(t, on), HX.Kv{k, v} <> HFL.set(t, on)) : List<&2, HX.Kv>}

# LAW: disk.bend's band survives a flags input (no other key is a flag's).
law a_flags_input_keeps_the_disk_band:
  for +on: List<&2, String>
  {HFL.set([HX.Kv{HDK.KEY(), "1"}], on) == HX.Kv{HDK.KEY(), "1"} <> HFL.ons(on) : List<&2, HX.Kv>}

# LAW: after set(), `on` answers exactly the names sent: tasks sent, on;
# another name sent, tasks off; a flag that was on and not sent again, off.
law set_then_on_is_the_names_sent:
  {Bool.and(Bool.and(HFL.on(HFL.set(Nil{}, ["tasks"]), "tasks"), Bool.not(HFL.on(HFL.set(Nil{}, ["other"]), "tasks"))), Bool.not(HFL.on(HFL.set([HX.Kv{HFL.KEY("tasks"), "1"}, HX.Kv{HFL.KEY("other"), "1"}], ["other"]), "tasks"))) == True{} : Bool}

# LAW: with tasks off, a delivery carries no task context, whoever gets
# it (core.bend's pump.batch reads task_ctx): an agent never hears of a
# task he can't see.
law tasks_off_no_task_context:
  for +is_main: Bool
  for c: String
  {HFL.task_ctx(False{}, is_main, c) == "" : String}
