# hub/flags.bend — feature flags in sb-core (docs/flags.md, architect
# m_65250). The shell resolves the machine's flags (bise_proto::flags) and
# sends IFlags{on} at its boot before any client, then when the set
# changes. They are a runtime fact, never journaled: kept in the core's
# R.last, one key per flag that is on (KEY(name) = "1"; no agent name has
# a '/', as disk.bend's key). A flag no input named is off. Pure; its laws
# are in bend/laws/flags.bend.
import Base

import ./cx.bend as X

# the task center (`sb task`'s create and change verbs)
def TASKS() -> String:
  "tasks"

# the runtime key of flag `name` in R.last
def KEY(+name: String) -> String:
  String.append("flag/", name)

# whether a key of R.last is a flag's
def is_key(+k: String) -> Bool:
  String.starts_with(k, "flag/")

# R.last without any flag
def drop(xs: List<&2, X.Kv>) -> List<&2, X.Kv>:
  match xs:
    case Nil{}:
      Nil{}
    case Con{+h, +t}:
      +rest = drop(t)
      Bool.pick(List<&2, X.Kv>, is_key(X.Kv.key(h)), rest, h <> rest)

# one entry per flag that is on
def ons(on: List<&2, String>) -> List<&2, X.Kv>:
  match on:
    case Nil{}:
      Nil{}
    case Con{+h, +t}:
      X.Kv{KEY(h), "1"} <> ons(t)

# R.last after IFlags{on}: the flags before are forgotten, `on` are on
def set(xs: List<&2, X.Kv>, +on: List<&2, String>) -> List<&2, X.Kv>:
  List.append(&2, X.Kv, drop(xs), ons(on))

# whether flag `name` is on in R.last
def on(xs: List<&2, X.Kv>, +name: String) -> Bool:
  match xs:
    case Nil{}:
      False{}
    case Con{+h, +t}:
      Bool.or(Bool.and(String.eq(X.Kv.key(h), KEY(name)), String.eq(X.Kv.val(h), "1")), on(t, name))

# the task context of a delivery (core.bend's pump.batch, wctx.bend's
# `c`): none for main, none while tasks is off
def task_ctx(+on: Bool, +is_main: Bool, c: String) -> String:
  Bool.pick(String, Bool.or(is_main, Bool.not(on)), "", c)

# what `sb task` says when the task center is off
def TASKS_OFF() -> String:
  "sb task: tasks are off in this bise (feature flag tasks; docs/flags.md)"
