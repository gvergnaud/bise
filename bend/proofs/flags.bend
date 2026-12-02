# bend/proofs/flags.bend: the proofs of bend/laws/flags.bend. The gate
# and the flip hold by unfolding (a flip rewrites only the runtime R); a
# set naming tasks ends with its entry, which `on` finds whatever comes
# before (or_true).
import Base
import ../hub/gen/state.bend as HS
import ../hub/core.bend as HC
import ../hub/cx.bend as HX
import ../hub/flags.bend as HFL
import ../laws/flags.bend as Laws

def Laws.tasks_off_refuses_task_verbs(o, cx, a, from, q):
  {==}

def Laws.a_flip_never_deletes_a_work(o, cx, on):
  match cx:
    case HX.Cx{c, r}:
      {==}

def Laws.no_input_is_off(name):
  {==}

def or_true(+b: Bool) -> {Bool.or(b, True{}) == True{} : Bool}:
  match b:
    case True{}:
      {==}
    case False{}:
      {==}

# `on` finds tasks in any list that ends with its entry
def on_tail(+xs: List<&2, HX.Kv>) -> {HFL.on(List.append(&2, HX.Kv, xs, HFL.ons([HFL.TASKS()])), HFL.TASKS()) == True{} : Bool}:
  match xs:
    case Nil{}:
      {==}
    case Con{+h, +t}:
      %Equal.sym(Bool, HFL.on(List.append(&2, HX.Kv, t, HFL.ons([HFL.TASKS()])), HFL.TASKS()), True{}, on_tail(t)) : {Bool.or(Bool.and(String.eq(HX.Kv.key(h), HFL.KEY(HFL.TASKS())), String.eq(HX.Kv.val(h), "1")), _) == True{} : Bool}
      or_true(Bool.and(String.eq(HX.Kv.key(h), HFL.KEY(HFL.TASKS())), String.eq(HX.Kv.val(h), "1")))

def Laws.flags_naming_tasks_turn_it_on(xs):
  on_tail(HFL.drop(xs))

def Laws.flags_without_tasks_turn_it_off():
  {==}

def pick_app(+b: Bool, +x: List<&2, HX.Kv>, +h: HX.Kv, +y: List<&2, HX.Kv>) -> {List.append(&2, HX.Kv, Bool.pick(List<&2, HX.Kv>, b, x, h <> x), y) == Bool.pick(List<&2, HX.Kv>, b, List.append(&2, HX.Kv, x, y), h <> List.append(&2, HX.Kv, x, y)) : List<&2, HX.Kv>}:
  match b:
    case True{}:
      {==}
    case False{}:
      {==}

def Laws.set_keeps_what_is_not_a_flag(k, v, t, on):
  pick_app(HFL.is_key(k), HFL.drop(t), HX.Kv{k, v}, HFL.ons(on))

def Laws.a_flags_input_keeps_the_disk_band(on):
  {==}

def Laws.set_then_on_is_the_names_sent():
  {==}

def Laws.tasks_off_no_task_context(is_main, c):
  match is_main:
    case True{}:
      {==}
    case False{}:
      {==}
