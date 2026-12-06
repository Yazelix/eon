import Base
import ./src/lifecycle.bend as Orbit
import ./src/vertical.bend as Vertical
import ./src/admission.bend as Admission
import ./src/selection.bend as Selection
import ./src/management.bend as Management
import ./src/revision.bend as Revision
import ./src/boundary.bend as Boundary
import ./src/session.bend as Session
import ./src/status.bend as Status

# Direct held-publish law (ORB-C8): Session.publish suppresses held publication,
# so this standalone law pins Vertical.publish's held branch directly.
law vertical_nothing_resolves_while_held:
  for slot: Vertical.Slot
  {Vertical.answer(slot, Vertical.Publish{False{}, True{}}) == Vertical.Quiet{} : Vertical.Answer}

# Role admission audit (ORB-C3), owned here so policy edits cannot weaken the
# specification without changing LAWS.bend.
type AdmissionAudit is Data:
  AdmissionClean{slots: Admission.Slots}
  AdmissionBroken{}

def admission_audit_slots(
  signal: Admission.Signal, answer: Admission.Answer, interactive: Bool, observer: Bool
) -> AdmissionAudit:
  match signal answer interactive observer:
    case Admission.Hello{} Admission.Admit{} False{} _:
      AdmissionClean{Admission.Slots{True{}, observer}}
    case Admission.Hello{} Admission.Busy{} True{} _:
      AdmissionClean{Admission.Slots{True{}, observer}}
    case Admission.Observe{} Admission.Observing{} _ False{}:
      AdmissionClean{Admission.Slots{interactive, True{}}}
    case Admission.Observe{} Admission.Busy{} _ True{}:
      AdmissionClean{Admission.Slots{interactive, True{}}}
    case Admission.Malformed{} Admission.Refuse{} _ _:
      AdmissionClean{Admission.Slots{interactive, observer}}
    case Admission.Unsupported{} Admission.Drop{} _ _:
      AdmissionClean{Admission.Slots{interactive, observer}}
    case Admission.Repeat{} Admission.Reject{} True{} _:
      AdmissionClean{Admission.Slots{False{}, observer}}
    case Admission.Repeat{} Admission.Quiet{} False{} _:
      AdmissionClean{Admission.Slots{False{}, observer}}
    case Admission.Crowded{} Admission.TurnAway{} _ _:
      AdmissionClean{Admission.Slots{interactive, observer}}
    case Admission.Spoke{} Admission.Expel{} _ True{}:
      AdmissionClean{Admission.Slots{interactive, False{}}}
    case Admission.Spoke{} Admission.Quiet{} _ False{}:
      AdmissionClean{Admission.Slots{interactive, False{}}}
    case Admission.Stranger{} Admission.Busy{} _ _:
      AdmissionClean{Admission.Slots{interactive, observer}}
    case _ _ _ _:
      AdmissionBroken{}

def admission_audit(
  check: AdmissionAudit, signal: Admission.Signal, answer: Admission.Answer
) -> AdmissionAudit:
  match check:
    case AdmissionBroken{}:
      AdmissionBroken{}
    case AdmissionClean{slots}:
      match slots:
        case Admission.Slots{interactive, observer}:
          admission_audit_slots(signal, answer, interactive, observer)

def admission_run(
  events: List<&2, Admission.Signal>, +slots: Admission.Slots, check: AdmissionAudit
) -> AdmissionAudit:
  match events:
    case Nil{}:
      check
    case Con{+event, rest}:
      admission_run(
        rest, Admission.next(slots, event), admission_audit(check, event, Admission.answer(slots, event))
      )

law admission_answers_are_accounted:
  for events: List<&2, Admission.Signal>
  for +slots: Admission.Slots
  {admission_run(events, slots, AdmissionClean{slots}) == AdmissionClean{Admission.replay(events, slots)} : AdmissionAudit}

# Management lease audit (ORB-C13, C15, C17, C5, C3), owned here so policy
# edits cannot weaken the specification without changing LAWS.bend.
type ManagementAudit is Data:
  ManagementClean{slot: Management.Slot}
  ManagementBroken{}

def management_audit_acquire(
  valid: Bool, slot: Management.Slot, answer: Management.Answer
) -> ManagementAudit:
  match valid slot answer:
    case True{} Management.Negotiating{} Management.Lease{}:
      ManagementClean{Management.Leased{}}
    case False{} Management.Negotiating{} Management.RejectIdentity{}:
      ManagementClean{Management.Closing{}}
    case _ Management.Leased{} Management.RejectRequest{}:
      ManagementClean{Management.Closing{}}
    case _ Management.Free{} Management.Quiet{}:
      ManagementClean{Management.Free{}}
    case _ Management.Closing{} Management.Quiet{}:
      ManagementClean{Management.Closing{}}
    case _ _ _:
      ManagementBroken{}

def management_audit_program(
  live: Bool, slot: Management.Slot, answer: Management.Answer
) -> ManagementAudit:
  match live slot answer:
    case True{} Management.Leased{} Management.Records{}:
      ManagementClean{Management.Leased{}}
    case False{} Management.Leased{} Management.Refuse{}:
      ManagementClean{Management.Leased{}}
    case _ Management.Negotiating{} Management.RejectRequest{}:
      ManagementClean{Management.Closing{}}
    case _ Management.Free{} Management.Quiet{}:
      ManagementClean{Management.Free{}}
    case _ Management.Closing{} Management.Quiet{}:
      ManagementClean{Management.Closing{}}
    case _ _ _:
      ManagementBroken{}

def management_audit_read(
  live: Bool, held: Bool, slot: Management.Slot, answer: Management.Answer
) -> ManagementAudit:
  match live held slot answer:
    case True{} False{} Management.Leased{} Management.Readout{}:
      ManagementClean{Management.Leased{}}
    case _ True{} Management.Leased{} Management.Refuse{}:
      ManagementClean{Management.Leased{}}
    case False{} _ Management.Leased{} Management.Refuse{}:
      ManagementClean{Management.Leased{}}
    case _ _ Management.Negotiating{} Management.RejectRequest{}:
      ManagementClean{Management.Closing{}}
    case _ _ Management.Free{} Management.Quiet{}:
      ManagementClean{Management.Free{}}
    case _ _ Management.Closing{} Management.Quiet{}:
      ManagementClean{Management.Closing{}}
    case _ _ _ _:
      ManagementBroken{}

def management_audit_input(
  live: Bool, slot: Management.Slot, answer: Management.Answer
) -> ManagementAudit:
  match live slot answer:
    case True{} Management.Leased{} Management.Write{}:
      ManagementClean{Management.Leased{}}
    case False{} Management.Leased{} Management.Refuse{}:
      ManagementClean{Management.Leased{}}
    case _ Management.Negotiating{} Management.RejectRequest{}:
      ManagementClean{Management.Closing{}}
    case _ Management.Free{} Management.Quiet{}:
      ManagementClean{Management.Free{}}
    case _ Management.Closing{} Management.Quiet{}:
      ManagementClean{Management.Closing{}}
    case _ _ _:
      ManagementBroken{}

def management_audit_slot(
  signal: Management.Signal, slot: Management.Slot, answer: Management.Answer
) -> ManagementAudit:
  match signal:
    case Management.Acquire{valid}:
      management_audit_acquire(valid, slot, answer)
    case Management.ProgramStatus{live}:
      management_audit_program(live, slot, answer)
    case Management.Read{live, held}:
      management_audit_read(live, held, slot, answer)
    case Management.Input{live}:
      management_audit_input(live, slot, answer)
    case _:
      match signal slot answer:
        case Management.Connect{} Management.Free{} Management.Admit{}:
          ManagementClean{Management.Negotiating{}}
        case Management.Connect{} Management.Negotiating{} Management.Busy{}:
          ManagementClean{Management.Negotiating{}}
        case Management.Connect{} Management.Leased{} Management.Busy{}:
          ManagementClean{Management.Leased{}}
        case Management.Connect{} Management.Closing{} Management.Busy{}:
          ManagementClean{Management.Closing{}}
        case Management.Status{} Management.Leased{} Management.Report{}:
          ManagementClean{Management.Leased{}}
        case Management.Status{} Management.Negotiating{} Management.RejectRequest{}:
          ManagementClean{Management.Closing{}}
        case Management.Stop{} Management.Leased{} Management.Shutdown{}:
          ManagementClean{Management.Leased{}}
        case Management.Stop{} Management.Negotiating{} Management.RejectRequest{}:
          ManagementClean{Management.Closing{}}
        case Management.Allow{} Management.Leased{} Management.Name{}:
          ManagementClean{Management.Leased{}}
        case Management.Allow{} Management.Negotiating{} Management.RejectRequest{}:
          ManagementClean{Management.Closing{}}
        case Management.Invalid{} Management.Leased{} Management.Decline{}:
          ManagementClean{Management.Leased{}}
        case Management.Invalid{} Management.Negotiating{} Management.RejectRequest{}:
          ManagementClean{Management.Closing{}}
        case Management.Bad{} Management.Negotiating{} Management.RejectRequest{}:
          ManagementClean{Management.Closing{}}
        case Management.Bad{} Management.Leased{} Management.RejectRequest{}:
          ManagementClean{Management.Closing{}}
        case Management.Gone{} _ Management.Quiet{}:
          ManagementClean{Management.Free{}}
        case _ Management.Free{} Management.Quiet{}:
          ManagementClean{Management.Free{}}
        case _ Management.Closing{} Management.Quiet{}:
          ManagementClean{Management.Closing{}}
        case _ _ _:
          ManagementBroken{}

law revision_next_is_ahead:
  for r: Revision.Revision
  {Revision.ahead(Revision.next(r), r) == Bool.not(Revision.is_last(r)) : Bool}

# The program status lifetime of ORB-C15 (../eon/orbit/docs/CONTRACTS.md), as
# src/status.bend decides it for each PTY turn.

def edge_drops(decision: Boundary.Decision) -> Bool:
  match decision:
    case Boundary.StatusLifetime{edge, marks}:
      edge
    case _:
      False{}

def bool_eq(a: Bool, b: Bool) -> Bool:
  match a b:
    case True{} True{}:
      True{}
    case False{} False{}:
      True{}
    case _ _:
      False{}

# One PTY turn as the policy hears it.
type Turn is Data:
  Turn{foreground: Boundary.Foreground, marks: Bool}

# Whether a turn's foreground sample drops: only before any prompt mark, when
# the sample finds the child's own group after a sample that found another.
def expected_edge(marked: Bool, child: Bool, foreground: Boundary.Foreground) -> Bool:
  match marked child foreground:
    case False{} False{} Boundary.ForegroundChild{}:
      True{}
    case _ _ _:
      False{}

# Unknown samples preserve the last observed group; child and other update it.
def next_child(child: Bool, foreground: Boundary.Foreground) -> Bool:
  match foreground:
    case Boundary.ForegroundUnknown{}:
      child
    case Boundary.ForegroundChild{}:
      True{}
    case Boundary.ForegroundOther{}:
      False{}

# Across any sequence of PTY turns, foreground-return drops are edge-triggered
# (firing once per return to the child's group), unknown samples preserve the
# last group, and any prompt mark permanently silences later foreground drops.
def status_turns_clean(
  turns: List<&2, Turn>, +tracker: Status.Tracker, +marked: Bool, +child: Bool
) -> Bool:
  match turns:
    case Nil{}:
      True{}
    case Con{turn, rest}:
      match turn:
        case Turn{+foreground, +marks}:
          Bool.and(
            bool_eq(
              edge_drops(Status.lifetime(tracker, foreground, marks)),
              expected_edge(marked, child, foreground)
            ),
            status_turns_clean(
              rest,
              Status.after(tracker, foreground, marks),
              Bool.or(marked, marks),
              next_child(child, foreground)
            )
          )

law status_prompt_marks_end_foreground_drops:
  for turns: List<&2, Turn>
  for +marked: Bool
  for +child: Bool
  {status_turns_clean(turns, Status.Tracker{marked, child}, marked, child) == True{} : Bool}

# The lifecycle automaton of ORB-C1, C3, C7, C11, C12, C15 and C16
# (docs/CONTRACTS.md), checked against step's decisions and kept apart from the
# policy.

# The decisions these contracts constrain. Step's other decisions are outside
# them, and the audit ignores them.
type Move is Data:
  Attached{}
  Observed{}
  Busied{}
  RefusedPeer{}
  DroppedPeer{}
  TurnedAway{}
  Expelled{}
  Unobserved{}
  Captured{on: Bool}
  Lifetime{}
  Transferred{start: Bool, retire: Bool}
  # Detach or Dismiss: the attachment ends.
  Ended{}
  Reaping{}
  StopBegun{}
  Finishing{status: U32, explicit: Bool}

def move(decision: Boundary.Decision, rest: List<&2, Move>) -> List<&2, Move>:
  match decision:
    case Boundary.Attach{}:
      Attached{} <> rest
    case Boundary.Observing{}:
      Observed{} <> rest
    case Boundary.Busy{}:
      Busied{} <> rest
    case Boundary.Refuse{}:
      RefusedPeer{} <> rest
    case Boundary.Drop{}:
      DroppedPeer{} <> rest
    case Boundary.TurnAway{}:
      TurnedAway{} <> rest
    case Boundary.RefuseObserver{}:
      Expelled{} <> rest
    case Boundary.DropObserver{}:
      Unobserved{} <> rest
    case Boundary.Capture{on}:
      Captured{on} <> rest
    case Boundary.StatusLifetime{edge, marks}:
      Lifetime{} <> rest
    case Boundary.Transfer{start, retire}:
      Transferred{start, retire} <> rest
    case Boundary.Detach{}:
      Ended{} <> rest
    case Boundary.Dismiss{}:
      Ended{} <> rest
    case Boundary.Reap{}:
      Reaping{} <> rest
    case Boundary.ManageStop{}:
      StopBegun{} <> rest
    case Boundary.Finish{status, explicit}:
      Finishing{status, explicit} <> rest
    case _:
      rest

def moves(decisions: List<&2, Boundary.Decision>) -> List<&2, Move>:
  match decisions:
    case Nil{}:
      Nil{}
    case Con{decision, rest}:
      move(decision, moves(rest))

type Phase is Data:
  # The child runs; whether a client and an observer are attached, and whether
  # the attached client has sent accepted input or a resize.
  Live{client: Bool, observer: Bool, written: Bool}
  # A stop began and waits for the host to reap the child; whether it came
  # through the management lease.
  Stopping{explicit: Bool}
  # The run finished.
  Stopped{}
  # The host sent a fact its protocol rules out in this phase; nothing after
  # it is checked.
  Outside{}
  # A decision broke the contracts.
  Broken{}

def is_end_pair(on: Bool, rest: List<&2, Move>) -> Bool:
  match on rest:
    case False{} Con{second, tail}:
      match second tail:
        case Ended{} Nil{}:
          True{}
        case _ _:
          False{}
    case _ _:
      False{}

def when_answer(ok: Bool, answer: Admission.Answer) -> Maybe<&2, Admission.Answer>:
  match ok:
    case True{}:
      Some{answer}
    case False{}:
      None{}

def only_answer(rest: List<&2, Move>, answer: Admission.Answer) -> Maybe<&2, Admission.Answer>:
  match rest:
    case Nil{}:
      Some{answer}
    case _:
      None{}

# ORB-C3 admission, as the admission audit above states it: the peer's
# moves read as one admission answer (with ORB-C11 capture on attach/reject).
def answer_of(first: Move, rest: List<&2, Move>) -> Maybe<&2, Admission.Answer>:
  match first:
    case Attached{}:
      match rest:
        case Con{second, tail}:
          match second:
            case Captured{on}:
              match on tail:
                case True{} Nil{}:
                  Some{Admission.Admit{}}
                case _ _:
                  None{}
            case _:
              None{}
        case Nil{}:
          None{}
    case Observed{}:
      only_answer(rest, Admission.Observing{})
    case Busied{}:
      only_answer(rest, Admission.Busy{})
    case RefusedPeer{}:
      only_answer(rest, Admission.Refuse{})
    case DroppedPeer{}:
      only_answer(rest, Admission.Drop{})
    case TurnedAway{}:
      only_answer(rest, Admission.TurnAway{})
    case Expelled{}:
      only_answer(rest, Admission.Expel{})
    case Captured{on}:
      when_answer(is_end_pair(on, rest), Admission.Reject{})
    case _:
      None{}

def as_answer(moves: List<&2, Move>) -> Maybe<&2, Admission.Answer>:
  match moves:
    case Nil{}:
      Some{Admission.Quiet{}}
    case Con{first, rest}:
      answer_of(first, rest)

def admitted_written(answer: Admission.Answer, written: Bool) -> Bool:
  match answer:
    case Admission.Admit{}:
      False{}
    case Admission.Reject{}:
      False{}
    case _:
      written

def admitted(check: AdmissionAudit, written: Bool) -> Phase:
  match check:
    case AdmissionClean{slots}:
      match slots:
        case Admission.Slots{client, observer}:
          Live{client, observer, written}
    case AdmissionBroken{}:
      Broken{}

def admission(
  signal: Admission.Signal, answer: Maybe<&2, Admission.Answer>, client: Bool, observer: Bool,
  written: Bool
) -> Phase:
  match answer:
    case Some{+given}:
      admitted(
        admission_audit_slots(signal, given, client, observer),
        admitted_written(given, written)
      )
    case None{}:
      Broken{}

def peer_signal(message: Boundary.FirstMessage) -> Admission.Signal:
  match message:
    case Boundary.FirstMessageHello{}:
      Admission.Hello{}
    case Boundary.FirstMessageObserveMetadata{}:
      Admission.Observe{}
    case Boundary.FirstMessageRefused{}:
      Admission.Malformed{}
    case Boundary.FirstMessageUnsupported{}:
      Admission.Unsupported{}
    case Boundary.FirstMessageStranger{}:
      Admission.Stranger{}

# A fact that changes no role and begins no stop.
def quiet(moves: List<&2, Move>, phase: Phase) -> Phase:
  match moves:
    case Nil{}:
      phase
    case _:
      Broken{}

def only(moves: List<&2, Move>, expected: Move, phase: Phase) -> Phase:
  match moves:
    case Con{first, rest}:
      match first expected:
        case Unobserved{} Unobserved{}:
          quiet(rest, phase)
        case StopBegun{} StopBegun{}:
          quiet(rest, phase)
        case Lifetime{} Lifetime{}:
          quiet(rest, phase)
        case _ _:
          Broken{}
    case Nil{}:
      Broken{}

def when_ok(ok: Bool, phase: Phase) -> Phase:
  match ok:
    case True{}:
      phase
    case False{}:
      Broken{}

# ORB-C1, C7, C11: an attachment that ends disables clipboard capture first.
def must_end(moves: List<&2, Move>, observer: Bool) -> Phase:
  match moves:
    case Con{first, rest}:
      match first:
        case Captured{on}:
          when_ok(is_end_pair(on, rest), Live{False{}, observer, False{}})
        case _:
          Broken{}
    case Nil{}:
      Broken{}

# ORB-C1: a Selection fact from the attached client may end the attachment on
# terminal-routed PTY overflow and does nothing else to the lifecycle.
def may_end(moves: List<&2, Move>, observer: Bool, written: Bool) -> Phase:
  match moves:
    case Nil{}:
      Live{True{}, observer, written}
    case _:
      must_end(moves, observer)

def client_phase(client: Bool, phase: Phase) -> Phase:
  match client:
    case True{}:
      phase
    case False{}:
      Outside{}

def closed_live(
  full: Bool, written: Bool, moves: List<&2, Move>, observer: Bool
) -> Phase:
  match full written:
    case False{} True{}:
      quiet(moves, Live{True{}, observer, True{}})
    case _ _:
      must_end(moves, observer)

def applied_live(
  effect: Boundary.Effect, moves: List<&2, Move>, observer: Bool, written: Bool
) -> Phase:
  match effect:
    case Boundary.EffectFull{}:
      must_end(moves, observer)
    case Boundary.EffectWrite{}:
      quiet(moves, Live{True{}, observer, True{}})
    case Boundary.EffectResize{}:
      quiet(moves, Live{True{}, observer, True{}})
    case Boundary.EffectKey{}:
      quiet(moves, Live{True{}, observer, True{}})
    case _:
      quiet(moves, Live{True{}, observer, written})

def wheel_live(
  routed: Bool, input: Boundary.WheelInput, moves: List<&2, Move>, observer: Bool, written: Bool
) -> Phase:
  match routed input:
    case True{} Boundary.WheelInputFits{}:
      quiet(moves, Live{True{}, observer, True{}})
    case True{} Boundary.WheelInputPtyFull{}:
      must_end(moves, observer)
    case _ _:
      quiet(moves, Live{True{}, observer, written})

def output_live(
  moves: List<&2, Move>, client: Bool, overflow: Bool, observer: Bool, written: Bool
) -> Phase:
  match moves:
    case Con{first, rest}:
      match first client overflow:
        case Lifetime{} True{} True{}:
          must_end(rest, observer)
        case Lifetime{} _ _:
          quiet(rest, Live{client, observer, written})
        case _ _ _:
          Broken{}
    case Nil{}:
      Broken{}

# ORB-C16: exact checks Transfer fields (delivered=False live, Stopping); else presence.
def transfer(
  moves: List<&2, Move>, exact: Bool, want_start: Bool, want_retire: Bool, phase: Phase
) -> Phase:
  match moves:
    case Con{first, rest}:
      match first rest:
        case Transferred{start, retire} Nil{}:
          match exact:
            case True{}:
              when_ok(Bool.and(bool_eq(start, want_start), bool_eq(retire, want_retire)), phase)
            case False{}:
              phase
        case _ _:
          Broken{}
    case Nil{}:
      Broken{}

# ORB-C12: the child's exit begins a stop that waits on the reap, after
# ending the attachment if its last output overflowed the clipboard bound; a
# child not reaped is waited on again the same way.
def reaping(moves: List<&2, Move>, explicit: Bool) -> Phase:
  match moves:
    case Con{first, rest}:
      match first rest:
        case Reaping{} Nil{}:
          Stopping{explicit}
        case _ _:
          Broken{}
    case Nil{}:
      Broken{}

def exit_begun(moves: List<&2, Move>, client: Bool) -> Phase:
  match moves:
    case Con{first, rest}:
      match first:
        case Reaping{}:
          quiet(rest, Stopping{False{}})
        case Captured{on}:
          match on rest:
            case False{} Con{second, tail}:
              match second client:
                case Ended{} True{}:
                  reaping(tail, False{})
                case _ _:
                  Broken{}
            case _ _:
              Broken{}
        case _:
          Broken{}
    case Nil{}:
      Broken{}

# ORB-C12, C13: Stop may begin an explicit stop; no other management event detaches.
def managed(event: Boundary.ManagementEvent, moves: List<&2, Move>, phase: Phase) -> Phase:
  match event:
    case Boundary.ManagementEventStop{}:
      match moves:
        case Nil{}:
          phase
        case _:
          only(moves, StopBegun{}, Stopping{True{}})
    case _:
      quiet(moves, phase)

def live(
  fact: Boundary.Fact, flags: Boundary.Flags, moves: List<&2, Move>,
  client: Bool, observer: Bool, written: Bool
) -> Phase:
  match fact:
    # ORB-C3, reusing the admission audit.
    case Boundary.Peer{message}:
      admission(peer_signal(message), as_answer(moves), client, observer, written)
    case Boundary.Crowded{}:
      admission(Admission.Crowded{}, as_answer(moves), client, observer, written)
    case Boundary.ObserverMessage{}:
      admission(Admission.Spoke{}, as_answer(moves), client, observer, written)
    case Boundary.RoleRepeated{}:
      admission(Admission.Repeat{}, as_answer(moves), client, observer, written)
    # A gone observer frees its slot; the host may report it more than once.
    case Boundary.ObserverGone{}:
      only(moves, Unobserved{}, Live{client, False{}, written})
    case Boundary.Closed{full}:
      client_phase(client, closed_live(full, written, moves, observer))
    case Boundary.Applied{effect}:
      client_phase(client, applied_live(effect, moves, observer, written))
    case Boundary.Pressured{}:
      client_phase(client, must_end(moves, observer))
    case Boundary.Refused{version}:
      client_phase(client, must_end(moves, observer))
    case Boundary.PreviewVertical{revision, direction}:
      client_phase(client, quiet(moves, Live{True{}, observer, written}))
    case Boundary.PreviewSuperseded{revision, direction}:
      client_phase(client, quiet(moves, Live{True{}, observer, written}))
    case Boundary.ScrollVertical{revision, rows}:
      client_phase(client, quiet(moves, Live{True{}, observer, written}))
    case Boundary.ReturnToLive{}:
      client_phase(client, quiet(moves, Live{True{}, observer, written}))
    case Boundary.Wheel{input}:
      client_phase(client, wheel_live(Boundary.routed(flags), input, moves, observer, written))
    case Boundary.Selection{kind, revision}:
      client_phase(client, may_end(moves, observer, written))
    case Boundary.Selected{outcome, presented}:
      client_phase(client, quiet(moves, Live{True{}, observer, written}))
    case Boundary.Tick{state, direction, x, y}:
      client_phase(client, quiet(moves, Live{True{}, observer, written}))
    # ORB-C15, C11: leads with StatusLifetime; detaches iff attached and clipboard overflowed.
    case Boundary.Output{foreground, marks}:
      output_live(moves, client, Boundary.clipboard_overflow(flags), observer, written)
    # ORB-C1: a closed PTY alone does not stop the session.
    case Boundary.PtyClosed{}:
      quiet(moves, Live{client, observer, written})
    case Boundary.Expired{}:
      quiet(moves, Live{client, observer, written})
    # The child is ready before any client attaches.
    case Boundary.Started{pid}:
      client_phase(Bool.not(client), quiet(moves, Live{False{}, observer, written}))
    case Boundary.ChildExited{drained}:
      exit_begun(moves, client)
    case Boundary.Management{event}:
      managed(event, moves, Live{client, observer, written})
    # ORB-C15: a ProgramStatus answer leads with StatusLifetime and changes no lifecycle.
    case Boundary.ProgramStatus{foreground}:
      only(moves, Lifetime{}, Live{client, observer, written})
    # ORB-C16: attached client's resource plane emits Transfer and never ends the attachment.
    case Boundary.Resources{delivered, idle, capped, due}:
      client_phase(client, transfer(
        moves, Bool.not(delivered), Bool.and(idle, Bool.not(capped)), due,
        Live{True{}, observer, written}
      ))
    # The host reports a reap only after Bend asks for one.
    case _:
      Outside{}

# ORB-C12: finish only on reap with its status and explicit-stop bit; until then
# only observer loss, queued tick/host phase, Transfer{False, False} resource
# reports, or NotReaped (answered with another Reap) arrive.
def same_status(equal: Bool, rest: List<&2, Move>) -> Phase:
  match equal:
    case True{}:
      quiet(rest, Stopped{})
    case False{}:
      Broken{}

def finish_checked(ok: Bool, code: U32, status: U32, rest: List<&2, Move>) -> Phase:
  match ok:
    case True{}:
      same_status(U32.is_eq(code, status), rest)
    case False{}:
      Broken{}

def finished(moves: List<&2, Move>, status: U32, expected: Bool) -> Phase:
  match moves:
    case Con{first, rest}:
      match first:
        case Finishing{code, explicit}:
          finish_checked(bool_eq(explicit, expected), code, status, rest)
        case _:
          Broken{}
    case Nil{}:
      Broken{}

def stopping(fact: Boundary.Fact, moves: List<&2, Move>, explicit: Bool) -> Phase:
  match fact:
    case Boundary.Reaped{status}:
      finished(moves, status, explicit)
    case Boundary.ExitedBeforeStop{status}:
      finished(moves, status, False{})
    # ORB-C12: a child the escalation did not reap is waited on again.
    case Boundary.NotReaped{}:
      reaping(moves, explicit)
    case Boundary.ObserverGone{}:
      only(moves, Unobserved{}, Stopping{explicit})
    case Boundary.Tick{state, direction, x, y}:
      quiet(moves, Stopping{explicit})
    case Boundary.Selected{outcome, presented}:
      quiet(moves, Stopping{explicit})
    case Boundary.Resources{delivered, idle, capped, due}:
      transfer(moves, True{}, False{}, False{}, Stopping{explicit})
    case _:
      Outside{}

def check(
  phase: Phase, fact: Boundary.Fact, flags: Boundary.Flags, moves: List<&2, Move>
) -> Phase:
  match phase:
    case Live{client, observer, written}:
      live(fact, flags, moves, client, observer, written)
    case Stopping{explicit}:
      stopping(fact, moves, explicit)
    # The host sends nothing for Bend to decide after the finish.
    case Stopped{}:
      Outside{}
    case Outside{}:
      Outside{}
    case Broken{}:
      Broken{}

# The phase a session state starts the automaton in.
def phase(state: Session.State) -> Phase:
  match state:
    case Session.State{session, shown, status}:
      match session:
        case Session.Session{life, written, observer, explicit, waiting, pointer, manage}:
          match life:
            case Orbit.Detached{pid}:
              Live{False{}, observer, written}
            case Orbit.Attached{pid}:
              Live{True{}, observer, written}
            case Orbit.Stopping{pid}:
              Stopping{explicit}
            case Orbit.Stopped{pid}:
              Stopped{}

def after(pair: Session.Stepped()) -> Session.State:
  (state, decisions) = pair
  state

def decided(pair: Session.Stepped()) -> List<&2, Boundary.Decision>:
  (state, decisions) = pair
  decisions

# Every in-order step's resulting session state must agree with the automaton's
# phase; any disagreement breaks the law directly rather than only in a lemma.
def align_phase(next: Phase, actual: Phase) -> Phase:
  match next:
    case Outside{}:
      Outside{}
    case Broken{}:
      Broken{}
    case Stopping{+explicit}:
      match actual:
        case Stopping{sexplicit}:
          when_ok(bool_eq(explicit, sexplicit), Stopping{explicit})
        case _:
          Broken{}
    case Stopped{}:
      match actual:
        case Stopped{}:
          Stopped{}
        case _:
          Broken{}
    case Live{+client, +observer, +written}:
      match actual:
        case Live{sclient, sobserver, swritten}:
          when_ok(
            Bool.and(bool_eq(client, sclient), Bool.and(bool_eq(observer, sobserver), bool_eq(written, swritten))),
            Live{client, observer, written}
          )
        case _:
          Broken{}

def run(lines: List<&2, Boundary.Line>, +state: Session.State, current: Phase) -> Phase:
  match lines:
    case Nil{}:
      current
    case Con{line, rest}:
      match line:
        case Boundary.Line{+fact, +flags}:
          run(
            rest, after(Session.step(fact, flags, state)),
            align_phase(
              check(current, fact, flags, moves(decided(Session.step(fact, flags, state)))),
              phase(after(Session.step(fact, flags, state)))
            )
          )

def kept(phase: Phase) -> Bool:
  match phase:
    case Broken{}:
      False{}
    case _:
      True{}

law lifecycle_follows_its_contracts:
  for lines: List<&2, Boundary.Line>
  for +state: Session.State
  {kept(run(lines, state, phase(state))) == True{} : Bool}

# The view automaton of ORB-C8 and C9 (docs/CONTRACTS.md), with the advance
# and stamping of authority's revision (ORB-C4, C8, C9, C17) they name,
# checked against step's decisions. Step must carry out the independent
# vertical and selection specifications; every wheel, applied input, pointer
# phase, host outcome, and malformed request gets its typed outcome, and the
# waiting slot, pointer route, copy, and revision follow the contracts.

# The decisions these contracts constrain. Step's other decisions are outside
# them, and the automaton ignores them.
type Act is Data:
  # Stamped publications and reads, and the end of a synchronized update.
  Framed{revision: Revision.Revision}
  MetadataOut{revision: Revision.Revision}
  ReadOut{revision: Revision.Revision}
  Released{}
  # The host selection is cleared; whether authority advances for it.
  Cleared{advance: Bool}
  # The viewport moves: a key return to live, a scroll/live commit, or a wheel.
  Bottomed{}
  MovedAt{revision: Revision.Revision}
  WheelMoved{revision: Revision.Revision}
  # A vertical answer that moves nothing: a preview, a terminal-owned commit,
  # a tick or retick for the host to apply, or a no-room/owned failure.
  AnsweredAt{revision: Revision.Revision}
  TickedAt{revision: Revision.Revision}
  Reticked{}
  NoRoomAnswer{}
  # A request from a revision ahead of authority, and a vertical request
  # while one waits.
  TooEarly{}
  Occupied{}
  # A wheel the terminal owns.
  WheelRouted{revision: Revision.Revision}
  # A press during a sequence, a phase without one, and a copy without one.
  InSequence{}
  NoSequence{}
  Uncopied{}
  # A phase refused for its position or the client's room before anything
  # moves.
  Unplaced{}
  # A pointer phase carried out on the host or the terminal, and the copied
  # text for the standard clipboard or the selection clipboard.
  OnHost{}
  OnTerminal{}
  CopiedOut{}
  SelectionCopied{}
  # Single-answer replies for plain input, finished selection, and malformed requests.
  AcceptedOut{}
  FinishedSelection{revision: Revision.Revision}
  RefusedReq{}
  # Any other failure.
  Refusal{}
  SupersededPreview{}
  # The client attaches, its attachment ends, or a stop begins.
  Joined{}
  Departed{}
  Halted{}

def reason_act(reason: Boundary.Reason) -> Act:
  match reason:
    case Boundary.ReasonVerticalBusy{}:
      Occupied{}
    case Boundary.ReasonPreviewSuperseded{}:
      SupersededPreview{}
    case Boundary.ReasonVerticalAhead{}:
      TooEarly{}
    case Boundary.ReasonScrollNoRoom{}:
      NoRoomAnswer{}
    case Boundary.ReasonLiveOwned{}:
      NoRoomAnswer{}
    case Boundary.ReasonLiveNoRoom{}:
      NoRoomAnswer{}
    case Boundary.ReasonTickNoRoom{}:
      NoRoomAnswer{}
    case Boundary.ReasonSelectionAhead{}:
      TooEarly{}
    case Boundary.ReasonSelectionActive{}:
      InSequence{}
    case Boundary.ReasonUpdateIdle{}:
      NoSequence{}
    case Boundary.ReasonFinishIdle{}:
      NoSequence{}
    case Boundary.ReasonNoCopy{}:
      Uncopied{}
    case Boundary.ReasonSelectionOutside{}:
      Unplaced{}
    case Boundary.ReasonSelectionNoRoom{}:
      Unplaced{}
    case Boundary.ReasonPointerNoRoom{}:
      Unplaced{}
    case _:
      Refusal{}

def copied(selection: Bool) -> Act:
  match selection:
    case True{}:
      SelectionCopied{}
    case False{}:
      CopiedOut{}

def act(decision: Boundary.Decision, rest: List<&2, Act>) -> List<&2, Act>:
  match decision:
    case Boundary.Frame{revision}:
      Framed{revision} <> rest
    case Boundary.Metadata{revision, ordered}:
      MetadataOut{revision} <> rest
    case Boundary.ManageRead{revision}:
      ReadOut{revision} <> rest
    case Boundary.Release{}:
      Released{} <> rest
    case Boundary.Unselect{advance}:
      Cleared{advance} <> rest
    case Boundary.Bottom{}:
      Bottomed{} <> rest
    case Boundary.LiveAnswer{revision}:
      MovedAt{revision} <> rest
    case Boundary.ScrollAnswer{rows, routed, revision}:
      match routed:
        case True{}:
          AnsweredAt{revision} <> rest
        case False{}:
          MovedAt{revision} <> rest
    case Boundary.WheelAnswer{routed, revision}:
      match routed:
        case True{}:
          WheelRouted{revision} <> rest
        case False{}:
          WheelMoved{revision} <> rest
    case Boundary.PreviewAnswer{direction, routed, revision}:
      AnsweredAt{revision} <> rest
    case Boundary.TickAnswer{direction, x, y, revision}:
      TickedAt{revision} <> rest
    case Boundary.Retick{direction, x, y}:
      Reticked{} <> rest
    case Boundary.Accepted{}:
      AcceptedOut{} <> rest
    case Boundary.SelectionFinished{revision}:
      FinishedSelection{revision} <> rest
    case Boundary.RefuseRequest{}:
      RefusedReq{} <> rest
    case Boundary.Reject{reason}:
      reason_act(reason) <> rest
    case Boundary.SelectHost{}:
      OnHost{} <> rest
    case Boundary.SelectTerminal{}:
      OnTerminal{} <> rest
    case Boundary.Copied{selection}:
      copied(selection) <> rest
    case Boundary.Attach{}:
      Joined{} <> rest
    case Boundary.Detach{}:
      Departed{} <> rest
    case Boundary.Dismiss{}:
      Departed{} <> rest
    case Boundary.Reap{}:
      Halted{} <> rest
    case Boundary.ManageStop{}:
      Halted{} <> rest
    case _:
      rest

def acts(decisions: List<&2, Boundary.Decision>) -> List<&2, Act>:
  match decisions:
    case Nil{}:
      Nil{}
    case Con{decision, rest}:
      act(decision, acts(rest))

# The vertical request that waits, by kind: once a frame resolves it, its kind
# decides whether its answer may move.
type Pending is Data:
  Unrequested{}
  PreviewPending{}
  ScrollPending{}
  LivePending{}
  TickPending{}

def occupies(waiting: Pending) -> Bool:
  match waiting:
    case Unrequested{}:
      False{}
    case _:
      True{}

# ORB-C8: the alternate screen and a terminal-routed wheel own scrolling, so a
# return to live counts them as routed.
def terminal_owned(+flags: Boundary.Flags) -> Bool:
  Bool.or(Boundary.routed(flags), Boundary.alternate(flags))

# ORB-C8: whether a request's answer must not move. A preview never moves, nor
# a tick, which the host applies; a scroll moves only while the terminal does
# not own scrolling and the client has room for its outcome, and a return to
# live only while the terminal does not own scrolling and the client has room
# for a frame.
def unmoving(kind: Pending, +flags: Boundary.Flags) -> Bool:
  match kind:
    case Unrequested{}:
      True{}
    case PreviewPending{}:
      True{}
    case ScrollPending{}:
      Bool.or(Boundary.routed(flags), Bool.not(Boundary.room(flags)))
    case LivePending{}:
      Bool.or(terminal_owned(flags), Bool.not(Boundary.frame_room(flags)))
    case TickPending{}:
      True{}

type View is Data:
  # Whether a client is attached, which vertical request waits, the pointer
  # route, whether a copy exists, authority's revision, and whether a
  # synchronized update was held at the last fact.
  Viewing{
    client: Bool, waiting: Pending, route: Selection.Route, copied: Bool,
    revision: Revision.Revision, held: Bool
  }
  # A stop began; the lifecycle law covers what follows.
  Ending{}
  # The host sent a fact its protocol rules out; nothing after it is checked.
  Unordered{}
  # A decision broke the contracts.
  Violated{}

# How the next act is read: as carrying out the fact, as the answer to a
# vertical request, which may not move when it must be still, or as the move
# that answer's clear announced. Once a request is answered, nothing else in
# the fact clears or moves (ORB-C8).
type Pace is Data:
  Plain{answered: Bool}
  Answering{still: Bool}
  Moving{}

# ORB-C9: a clear ends a host sequence; a terminal sequence keeps its route,
# since only the host selection clears.
def cleared_route(route: Selection.Route) -> Selection.Route:
  match route:
    case Selection.Idle{}:
      Selection.Idle{}
    case Selection.Host{}:
      Selection.Idle{}
    case Selection.Terminal{}:
      Selection.Terminal{}

def advanced(advance: Bool, revision: Revision.Revision) -> Revision.Revision:
  match advance:
    case True{}:
      Revision.next(revision)
    case False{}:
      revision

def rev_eq(a: Revision.Revision, b: Revision.Revision) -> Bool:
  match a b:
    case Revision.Revision{ah, al} Revision.Revision{bh, bl}:
      Bool.and(U32.is_eq(ah, bh), U32.is_eq(al, bl))

def when_rev(ok: Bool, view: View) -> View:
  match ok:
    case True{}:
      view
    case False{}:
      Violated{}

def settled_view(
  ok: Bool, owed: Bool, halted: Bool, client: Bool, waiting: Pending, route: Selection.Route,
  copied: Bool, revision: Revision.Revision, holding: Bool
) -> View:
  match owed:
    case True{}:
      Violated{}
    case False{}:
      match halted:
        case True{}:
          when_rev(ok, Ending{})
        case False{}:
          when_rev(ok, Viewing{client, waiting, route, copied, revision, holding})

# Reads the acts in order. A frame never shows while a synchronized update is
# held (ORB-C4); a frame published while a request waits resolves it, so its
# answer comes next (ORB-C8); every stamped decision names the authoritative
# revision it presents (ORB-C4, C8, C9, C17); a viewport move advances
# authority once, and a clear advances it as it says; a copy goes out only when
# one is owed, to the selection clipboard (ORB-C9); losing the client discards
# its request, sequence and copy. Resolving tells whether the waiting request's
# answer must be still (ORB-C8).
def fold(
  acts: List<&2, Act>, ok: Bool, pace: Pace, owed: Bool, halted: Bool, client: Bool,
  waiting: Pending, route: Selection.Route, copied: Bool, +revision: Revision.Revision,
  holding: Bool, +resolving: Bool
) -> View:
  match acts:
    case Nil{}:
      match pace:
        case Plain{answered}:
          settled_view(ok, owed, halted, client, waiting, route, copied, revision, holding)
        case _:
          Violated{}
    case Con{first, rest}:
      match first pace:
        case Framed{rev} Plain{answered}:
          match waiting holding:
            case _ True{}:
              Violated{}
            case Unrequested{} False{}:
              fold(
                rest, Bool.and(ok, rev_eq(rev, revision)), Plain{answered}, owed, halted, client,
                Unrequested{}, route, copied, revision, False{}, resolving
              )
            case _ False{}:
              fold(
                rest, Bool.and(ok, rev_eq(rev, revision)), Answering{resolving}, owed, halted,
                client, Unrequested{}, route, copied, revision, False{}, resolving
              )
        case MetadataOut{rev} Plain{answered}:
          fold(
            rest, Bool.and(ok, rev_eq(rev, revision)), Plain{answered}, owed, halted, client,
            waiting, route, copied, revision, holding, resolving
          )
        case MetadataOut{rev} Answering{still}:
          fold(
            rest, Bool.and(ok, rev_eq(rev, revision)), Answering{still}, owed, halted, client,
            waiting, route, copied, revision, holding, resolving
          )
        case ReadOut{rev} Plain{answered}:
          fold(
            rest, Bool.and(ok, rev_eq(rev, revision)), Plain{answered}, owed, halted, client,
            waiting, route, copied, revision, holding, resolving
          )
        case Released{} Plain{answered}:
          fold(
            rest, ok, Plain{answered}, owed, halted, client, waiting, route, copied, revision,
            False{}, resolving
          )
        case Cleared{advance} Plain{answered}:
          match answered:
            case True{}:
              Violated{}
            case False{}:
              fold(
                rest, ok, Plain{False{}}, owed, halted, client, waiting, cleared_route(route),
                copied, advanced(advance, revision), holding, resolving
              )
        case Bottomed{} Plain{answered}:
          match answered:
            case True{}:
              Violated{}
            case False{}:
              fold(
                rest, ok, Plain{False{}}, owed, halted, client, waiting, route, copied,
                Revision.next(revision), holding, resolving
              )
        case SelectionCopied{} Plain{answered}:
          match owed:
            case True{}:
              fold(
                rest, ok, Plain{answered}, False{}, halted, client, waiting, route, copied,
                revision, holding, resolving
              )
            case False{}:
              Violated{}
        case Joined{} Plain{answered}:
          fold(
            rest, ok, Plain{answered}, owed, halted, True{}, waiting, route, copied, revision,
            holding, resolving
          )
        case Departed{} Plain{answered}:
          fold(
            rest, ok, Plain{answered}, owed, halted, False{}, Unrequested{}, Selection.Idle{},
            False{}, revision, holding, resolving
          )
        case Halted{} Plain{answered}:
          fold(
            rest, ok, Plain{answered}, owed, True{}, client, waiting, route, copied, revision,
            holding, resolving
          )
        case AnsweredAt{rev} Answering{still}:
          fold(
            rest, Bool.and(ok, rev_eq(rev, revision)), Plain{True{}}, owed, halted, client,
            waiting, route, copied, revision, holding, resolving
          )
        case TickedAt{rev} Answering{still}:
          fold(
            rest, Bool.and(ok, rev_eq(rev, Revision.next(revision))), Plain{True{}}, owed, halted,
            client, waiting, route, copied, revision, holding, resolving
          )
        case Reticked{} Answering{still}:
          fold(
            rest, ok, Plain{True{}}, owed, halted, client, waiting, route, copied, revision,
            holding, resolving
          )
        case NoRoomAnswer{} Answering{still}:
          fold(
            rest, ok, Plain{True{}}, owed, halted, client, waiting, route, copied, revision,
            holding, resolving
          )
        case Cleared{advance} Answering{still}:
          match still:
            case True{}:
              Violated{}
            case False{}:
              fold(
                rest, ok, Moving{}, owed, halted, client, waiting, cleared_route(route), copied,
                advanced(advance, revision), holding, resolving
              )
        case MovedAt{rev} Moving{}:
          fold(
            rest, Bool.and(ok, rev_eq(rev, Revision.next(revision))), Plain{True{}}, owed, halted,
            client, waiting, route, copied, Revision.next(revision), holding, resolving
          )
        case _ _:
          Violated{}

# The acts that carry out a fact, carrying prior revision checks into fold.
def plain_ok(
  ok: Bool, acts: List<&2, Act>, +flags: Boundary.Flags, owed: Bool, client: Bool,
  +waiting: Pending, route: Selection.Route, copied: Bool, revision: Revision.Revision
) -> View:
  fold(
    acts, ok, Plain{False{}}, owed, False{}, client, waiting, route, copied, revision,
    Boundary.held(flags), unmoving(waiting, flags)
  )

# The acts that carry out a fact, from an update the host reports open or not.
def plain(
  acts: List<&2, Act>, +flags: Boundary.Flags, owed: Bool, client: Bool, +waiting: Pending,
  route: Selection.Route, copied: Bool, revision: Revision.Revision
) -> View:
  plain_ok(True{}, acts, flags, owed, client, waiting, route, copied, revision)

# The remaining acts after an outcome that must not move or clear again.
def still_ok(
  ok: Bool, acts: List<&2, Act>, +flags: Boundary.Flags, client: Bool, waiting: Pending,
  route: Selection.Route, copied: Bool, revision: Revision.Revision
) -> View:
  fold(
    acts, ok, Plain{True{}}, False{}, False{}, client, waiting, route, copied, revision,
    Boundary.held(flags), True{}
  )

# Whether an act is the one expected.
def leads(expected: Act, first: Act) -> Bool:
  match expected first:
    case TooEarly{} TooEarly{}:
      True{}
    case Occupied{} Occupied{}:
      True{}
    case InSequence{} InSequence{}:
      True{}
    case NoSequence{} NoSequence{}:
      True{}
    case Uncopied{} Uncopied{}:
      True{}
    case CopiedOut{} CopiedOut{}:
      True{}
    case AcceptedOut{} AcceptedOut{}:
      True{}
    case RefusedReq{} RefusedReq{}:
      True{}
    case Refusal{} Refusal{}:
      True{}
    case _ _:
      False{}

# The acts carry out the fact, if the check before them passed.
def plain_if(
  yes: Bool, acts: List<&2, Act>, +flags: Boundary.Flags, client: Bool, waiting: Pending,
  route: Selection.Route, copied: Bool, revision: Revision.Revision
) -> View:
  match yes:
    case True{}:
      plain(acts, flags, False{}, client, waiting, route, copied, revision)
    case False{}:
      Violated{}

# The acts begin with the expected one, and the rest carry out the fact.
def led(
  expected: Act, acts: List<&2, Act>, +flags: Boundary.Flags, client: Bool, waiting: Pending,
  route: Selection.Route, copied: Bool, revision: Revision.Revision
) -> View:
  match acts:
    case Con{first, rest}:
      plain_if(leads(expected, first), rest, flags, client, waiting, route, copied, revision)
    case Nil{}:
      Violated{}

# ORB-C8: a deferred request is answered nothing until a frame resolves it.
def deferred(
  kind: Pending, acts: List<&2, Act>, +flags: Boundary.Flags, client: Bool,
  route: Selection.Route, copied: Bool, revision: Revision.Revision
) -> View:
  match acts:
    case Nil{}:
      plain(Nil{}, flags, False{}, client, kind, route, copied, revision)
    case Con{first, rest}:
      Violated{}

# Independent vertical request specification (ORB-C8), kept apart from
# Vertical.request so held deferral cannot become circular.
def expected_vertical(
  future: Bool, routed: Bool, occupied: Bool, held: Bool
) -> Vertical.Answer:
  match future:
    case True{}:
      Vertical.RejectAhead{}
    case False{}:
      match routed:
        case True{}:
          Vertical.Reply{}
        case False{}:
          match occupied:
            case True{}:
              Vertical.RejectBusy{}
            case False{}:
              match held:
                case True{}:
                  Vertical.Defer{}
                case False{}:
                  Vertical.Reply{}

def replied(
  answer: Vertical.Answer, still: Bool, kind: Pending, acts: List<&2, Act>,
  +flags: Boundary.Flags, client: Bool, +waiting: Pending, route: Selection.Route,
  copied: Bool, revision: Revision.Revision
) -> View:
  match answer:
    case Vertical.RejectAhead{}:
      led(TooEarly{}, acts, flags, client, waiting, route, copied, revision)
    case Vertical.RejectBusy{}:
      led(Occupied{}, acts, flags, client, waiting, route, copied, revision)
    case Vertical.Defer{}:
      deferred(kind, acts, flags, client, route, copied, revision)
    case Vertical.Reply{}:
      fold(
        acts, True{}, Answering{still}, False{}, False{}, client, waiting, route, copied, revision,
        Boundary.held(flags), unmoving(waiting, flags)
      )
    case _:
      Violated{}

# What the policy treats as routed: for a return to live, any terminal-owned
# scrolling; a tick is never routed.
def routing(kind: Pending, +flags: Boundary.Flags) -> Bool:
  match kind:
    case LivePending{}:
      terminal_owned(flags)
    case TickPending{}:
      False{}
    case _:
      Boundary.routed(flags)

# ORB-C8: a vertical request follows the independent vertical contract: a
# future revision fails, a terminal-routed request is answered at once without
# moving, an occupied slot fails busy, and a clear slot defers while held or
# answers at once otherwise. A request's answer moves only when it may.
def request(
  +kind: Pending, future: Bool, +flags: Boundary.Flags, acts: List<&2, Act>, client: Bool,
  +waiting: Pending, route: Selection.Route, copied: Bool, revision: Revision.Revision
) -> View:
  replied(
    expected_vertical(future, routing(kind, flags), occupies(waiting), Boundary.held(flags)),
    unmoving(kind, flags), kind, acts, flags, client, waiting, route, copied, revision
  )

def holds_gesture(route: Selection.Route, alternate: Bool) -> Bool:
  match route:
    case Selection.Host{}:
      Bool.not(alternate)
    case _:
      False{}

# ORB-C9: a selection tick runs only for a held host gesture on the primary
# screen and from the top row, as a vertical request that is never routed; a
# lost anchor clears the host selection, ends the sequence, and fails.
def tick_with(
  gesture: Bool, state: Boundary.TickState, +flags: Boundary.Flags, acts: List<&2, Act>,
  client: Bool, waiting: Pending, route: Selection.Route, copied: Bool, revision: Revision.Revision
) -> View:
  match gesture:
    case False{}:
      led(Refusal{}, acts, flags, client, waiting, route, copied, revision)
    case True{}:
      match state:
        case Boundary.TickStateFits{}:
          request(TickPending{}, False{}, flags, acts, client, waiting, route, copied, revision)
        case Boundary.TickStateWrongEdge{}:
          led(Refusal{}, acts, flags, client, waiting, route, copied, revision)
        case Boundary.TickStateAnchorLost{}:
          match acts:
            case Con{first, rest}:
              match first:
                case Cleared{advance}:
                  led(
                    Refusal{}, rest, flags, client, waiting, Selection.Idle{}, copied,
                    advanced(advance, revision)
                  )
                case _:
                  Violated{}
            case Nil{}:
              Violated{}

def tick(
  state: Boundary.TickState, +flags: Boundary.Flags, acts: List<&2, Act>, client: Bool,
  waiting: Pending, +route: Selection.Route, copied: Bool, revision: Revision.Revision
) -> View:
  tick_with(
    holds_gesture(route, Boundary.alternate(flags)), state, flags, acts, client, waiting, route,
    copied, revision
  )

# Input the PTY cannot take ends the attachment, which first clears the host
# selection.
def overflowed(
  advance: Bool, rest: List<&2, Act>, before: Selection.Route, +flags: Boundary.Flags,
  client: Bool, waiting: Pending, copied: Bool, revision: Revision.Revision
) -> View:
  match rest:
    case Con{first, more}:
      match first:
        case Refusal{}:
          still_ok(
            True{}, more, flags, client, waiting, cleared_route(before), copied,
            advanced(advance, revision)
          )
        case _:
          Violated{}
    case Nil{}:
      Violated{}

# ORB-C8: a terminal-owned wheel moves nothing, nor one during a held update
# or without room for a frame; every wheel gets exactly one typed outcome.
def wheel_still(+flags: Boundary.Flags) -> Bool:
  Bool.or(Boundary.routed(flags), Bool.or(Boundary.held(flags), Bool.not(Boundary.frame_room(flags))))

def wheel_moved(
  acts: List<&2, Act>, +next_rev: Revision.Revision, +flags: Boundary.Flags, client: Bool,
  waiting: Pending, route: Selection.Route, copied: Bool
) -> View:
  match acts:
    case Con{first, rest}:
      match first:
        case WheelMoved{rev}:
          still_ok(rev_eq(rev, next_rev), rest, flags, client, waiting, route, copied, next_rev)
        case _:
          Violated{}
    case Nil{}:
      Violated{}

def wheel(
  still: Bool, acts: List<&2, Act>, +flags: Boundary.Flags, client: Bool, waiting: Pending,
  route: Selection.Route, copied: Bool, +revision: Revision.Revision
) -> View:
  match still:
    case True{}:
      match acts:
        case Con{first, rest}:
          match first:
            case WheelRouted{rev}:
              still_ok(rev_eq(rev, revision), rest, flags, client, waiting, route, copied, revision)
            case Refusal{}:
              still_ok(True{}, rest, flags, client, waiting, route, copied, revision)
            case Cleared{advance}:
              overflowed(advance, rest, route, flags, client, waiting, copied, revision)
            case _:
              Violated{}
        case Nil{}:
          Violated{}
    case False{}:
      match acts:
        case Con{first, rest}:
          match first:
            case Cleared{advance}:
              wheel_moved(
                rest, Revision.next(advanced(advance, revision)), flags, client, waiting,
                cleared_route(route), copied
              )
            case _:
              Violated{}
        case Nil{}:
          Violated{}

# Independent pointer sequence routing specification (ORB-C9), kept apart from
# Selection.answer.
type SelectionStep is Data:
  SelStep{answer: Selection.Answer, next: Selection.Route}

def expected_begin(
  future: Bool, route: Selection.Route, tracking: Bool, shift: Bool
) -> SelectionStep:
  match future route:
    case True{} _:
      SelStep{Selection.RejectAhead{}, route}
    case False{} Selection.Host{}:
      SelStep{Selection.RejectActive{}, Selection.Host{}}
    case False{} Selection.Terminal{}:
      SelStep{Selection.RejectActive{}, Selection.Terminal{}}
    case False{} Selection.Idle{}:
      match tracking shift:
        case _ True{}:
          SelStep{Selection.HostPhase{}, Selection.Host{}}
        case False{} False{}:
          SelStep{Selection.HostPhase{}, Selection.Host{}}
        case True{} False{}:
          SelStep{Selection.TerminalPhase{}, Selection.Terminal{}}

def expected_selection(signal: Selection.Signal, route: Selection.Route) -> SelectionStep:
  match signal:
    case Selection.Begin{future, tracking, shift}:
      expected_begin(future, route, tracking, shift)
    case Selection.Update{}:
      match route:
        case Selection.Idle{}:
          SelStep{Selection.RejectIdle{}, Selection.Idle{}}
        case Selection.Host{}:
          SelStep{Selection.HostPhase{}, Selection.Host{}}
        case Selection.Terminal{}:
          SelStep{Selection.TerminalPhase{}, Selection.Terminal{}}
    case Selection.Finish{}:
      match route:
        case Selection.Idle{}:
          SelStep{Selection.RejectIdle{}, Selection.Idle{}}
        case Selection.Host{}:
          SelStep{Selection.HostPhase{}, Selection.Idle{}}
        case Selection.Terminal{}:
          SelStep{Selection.TerminalPhase{}, Selection.Idle{}}
    case Selection.Cancel{}:
      SelStep{Selection.Cancelled{}, Selection.Idle{}}
    case Selection.Copy{copied}:
      match copied:
        case True{}:
          SelStep{Selection.Copied{}, route}
        case False{}:
          SelStep{Selection.RejectNoCopy{}, route}

def pointer_signal(
  kind: Boundary.SelectionKind, copied: Bool, future: Bool, +flags: Boundary.Flags
) -> Selection.Signal:
  match kind:
    case Boundary.SelectionKindBegin{}:
      Selection.Begin{future, Boundary.tracking(flags), Boundary.shift(flags)}
    case Boundary.SelectionKindUpdate{}:
      Selection.Update{}
    case Boundary.SelectionKindFinish{}:
      Selection.Finish{}
    case Boundary.SelectionKindCancel{}:
      Selection.Cancel{}
    case Boundary.SelectionKindCopy{}:
      Selection.Copy{copied}

# A host phase is carried out on the route the specification gives, or refused
# before anything moves, keeping the route it had.
def on_host(
  acts: List<&2, Act>, next: Selection.Route, before: Selection.Route, +flags: Boundary.Flags,
  client: Bool, waiting: Pending, copied: Bool, revision: Revision.Revision
) -> View:
  match acts:
    case Con{first, rest}:
      match first:
        case OnHost{}:
          plain(rest, flags, False{}, client, waiting, next, copied, revision)
        case Unplaced{}:
          plain(rest, flags, False{}, client, waiting, before, copied, revision)
        case _:
          Violated{}
    case Nil{}:
      Violated{}

def pressed(
  advance: Bool, rest: List<&2, Act>, next: Selection.Route, before: Selection.Route,
  +flags: Boundary.Flags, client: Bool, waiting: Pending, copied: Bool,
  revision: Revision.Revision
) -> View:
  match rest:
    case Con{second, more}:
      match second:
        case OnTerminal{}:
          led(
            AcceptedOut{}, more, flags, client, waiting, cleared_route(next), False{},
            advanced(advance, revision)
          )
        case _:
          overflowed(advance, rest, before, flags, client, waiting, copied, revision)
    case Nil{}:
      Violated{}

# A terminal press clears the host selection and its copy before it reaches
# the terminal; every phase returns its typed reply, or is refused before
# anything moves, or ends the attachment when the PTY cannot take it.
def on_terminal(
  kind: Boundary.SelectionKind, acts: List<&2, Act>, next: Selection.Route,
  before: Selection.Route, +flags: Boundary.Flags, client: Bool, waiting: Pending,
  copied: Bool, +revision: Revision.Revision
) -> View:
  match kind:
    case Boundary.SelectionKindBegin{}:
      match acts:
        case Con{first, rest}:
          match first:
            case Cleared{advance}:
              pressed(advance, rest, next, before, flags, client, waiting, copied, revision)
            case Unplaced{}:
              plain(rest, flags, False{}, client, waiting, before, copied, revision)
            case _:
              Violated{}
        case Nil{}:
          Violated{}
    case Boundary.SelectionKindFinish{}:
      match acts:
        case Con{first, rest}:
          match first:
            case OnTerminal{}:
              match rest:
                case Con{second, more}:
                  match second:
                    case FinishedSelection{rev}:
                      plain_ok(
                        rev_eq(rev, revision), more, flags, False{}, client, waiting, next, copied,
                        revision
                      )
                    case _:
                      Violated{}
                case Nil{}:
                  Violated{}
            case Unplaced{}:
              plain(rest, flags, False{}, client, waiting, before, copied, revision)
            case Cleared{advance}:
              overflowed(advance, rest, before, flags, client, waiting, copied, revision)
            case _:
              Violated{}
        case Nil{}:
          Violated{}
    case _:
      match acts:
        case Con{first, rest}:
          match first:
            case OnTerminal{}:
              led(AcceptedOut{}, rest, flags, client, waiting, next, copied, revision)
            case Unplaced{}:
              plain(rest, flags, False{}, client, waiting, before, copied, revision)
            case Cleared{advance}:
              overflowed(advance, rest, before, flags, client, waiting, copied, revision)
            case _:
              Violated{}
        case Nil{}:
          Violated{}

# A Cancel clears the host selection, ends the sequence, and replies Accepted,
# or is refused before anything moves.
def cancelled(
  acts: List<&2, Act>, next: Selection.Route, before: Selection.Route, +flags: Boundary.Flags,
  client: Bool, waiting: Pending, copied: Bool, revision: Revision.Revision
) -> View:
  match acts:
    case Con{first, rest}:
      match first:
        case Cleared{advance}:
          led(
            AcceptedOut{}, rest, flags, client, waiting, cleared_route(next), copied,
            advanced(advance, revision)
          )
        case Unplaced{}:
          plain(rest, flags, False{}, client, waiting, before, copied, revision)
        case _:
          Violated{}
    case Nil{}:
      Violated{}

def carried_out(
  step: SelectionStep, kind: Boundary.SelectionKind, acts: List<&2, Act>,
  before: Selection.Route, +flags: Boundary.Flags, client: Bool, waiting: Pending,
  copied: Bool, revision: Revision.Revision
) -> View:
  match step:
    case SelStep{answer, next}:
      match answer:
        case Selection.RejectAhead{}:
          led(TooEarly{}, acts, flags, client, waiting, next, copied, revision)
        case Selection.RejectActive{}:
          led(InSequence{}, acts, flags, client, waiting, next, copied, revision)
        case Selection.RejectIdle{}:
          led(NoSequence{}, acts, flags, client, waiting, next, copied, revision)
        case Selection.RejectNoCopy{}:
          led(Uncopied{}, acts, flags, client, waiting, next, copied, revision)
        case Selection.Copied{}:
          led(CopiedOut{}, acts, flags, client, waiting, next, copied, revision)
        case Selection.HostPhase{}:
          on_host(acts, next, before, flags, client, waiting, copied, revision)
        case Selection.TerminalPhase{}:
          on_terminal(kind, acts, next, before, flags, client, waiting, copied, revision)
        case Selection.Cancelled{}:
          cancelled(acts, next, before, flags, client, waiting, copied, revision)
        case Selection.Quiet{}:
          Violated{}

# ORB-C9: a pointer phase follows the independent selection specification; a
# copy is returned only when one exists.
def pointing(
  +kind: Boundary.SelectionKind, future: Bool, +flags: Boundary.Flags, acts: List<&2, Act>,
  client: Bool, waiting: Pending, +route: Selection.Route, +copied: Bool,
  revision: Revision.Revision
) -> View:
  carried_out(
    expected_selection(pointer_signal(kind, copied, future, flags), route), kind, acts, route,
    flags, client, waiting, copied, revision
  )

# ORB-C9: what the host reports of a host phase: applied/began reply Accepted,
# a finish names the authoritative revision and freezes a copy exactly when a
# selection is presented, a failure refuses and ends the sequence, and a ticked
# outcome was already answered by TickAnswer.
def host_outcome(
  outcome: Boundary.Selected, +presented: Bool, +flags: Boundary.Flags, acts: List<&2, Act>,
  client: Bool, waiting: Pending, route: Selection.Route, copied: Bool,
  +revision: Revision.Revision
) -> View:
  match outcome:
    case Boundary.SelectedApplied{}:
      led(AcceptedOut{}, acts, flags, client, waiting, route, copied, revision)
    case Boundary.SelectedFinished{}:
      match acts:
        case Con{first, rest}:
          match first:
            case FinishedSelection{rev}:
              plain_ok(
                rev_eq(rev, revision), rest, flags, presented, client, waiting, route, presented,
                revision
              )
            case _:
              Violated{}
        case Nil{}:
          Violated{}
    case Boundary.SelectedFailed{}:
      led(Refusal{}, acts, flags, client, waiting, Selection.Idle{}, copied, revision)
    case Boundary.SelectedBegan{}:
      led(AcceptedOut{}, acts, flags, client, waiting, route, False{}, revision)
    case Boundary.SelectedTicked{}:
      plain(acts, flags, False{}, client, waiting, route, copied, revision)

# Facts the host sends only from the attached client.
def client_only(client: Bool, view: View) -> View:
  match client:
    case True{}:
      view
    case False{}:
      Unordered{}

# Every applied input gets one reply; a resize ends a sequence on either route.
def applied(
  effect: Boundary.Effect, +flags: Boundary.Flags, acts: List<&2, Act>, client: Bool,
  waiting: Pending, route: Selection.Route, copied: Bool, revision: Revision.Revision
) -> View:
  match effect:
    case Boundary.EffectResize{}:
      match acts:
        case Con{first, rest}:
          match first:
            case Cleared{advance}:
              led(
                AcceptedOut{}, rest, flags, client, waiting, Selection.Idle{}, copied,
                advanced(advance, revision)
              )
            case _:
              Violated{}
        case Nil{}:
          Violated{}
    case Boundary.EffectFull{}:
      match acts:
        case Con{first, rest}:
          match first:
            case Cleared{advance}:
              overflowed(advance, rest, route, flags, client, waiting, copied, revision)
            case _:
              Violated{}
        case Nil{}:
          Violated{}
    case Boundary.EffectClosed{}:
      led(Refusal{}, acts, flags, client, waiting, route, copied, revision)
    case _:
      led(AcceptedOut{}, acts, flags, client, waiting, route, copied, revision)

def role_repeated(
  acts: List<&2, Act>, +flags: Boundary.Flags, client: Bool, waiting: Pending,
  route: Selection.Route, copied: Bool, revision: Revision.Revision
) -> View:
  match acts:
    case Con{first, rest}:
      match first:
        case Cleared{advance}:
          overflowed(advance, rest, route, flags, client, waiting, copied, revision)
        case _:
          Violated{}
    case Nil{}:
      Violated{}

def refused(
  acts: List<&2, Act>, version: Bool, +flags: Boundary.Flags, client: Bool, waiting: Pending,
  route: Selection.Route, copied: Bool, revision: Revision.Revision
) -> View:
  match acts:
    case Con{first, rest}:
      match first:
        case Cleared{advance}:
          match version:
            case False{}:
              led(
                RefusedReq{}, rest, flags, client, waiting, cleared_route(route), copied,
                advanced(advance, revision)
              )
            case True{}:
              plain(
                rest, flags, False{}, client, waiting, cleared_route(route), copied,
                advanced(advance, revision)
              )
        case _:
          Violated{}
    case Nil{}:
      Violated{}

def is_preview_supersession(acts: List<&2, Act>) -> Bool:
  match acts:
    case Con{first, rest}:
      match first rest:
        case SupersededPreview{} Nil{}:
          True{}
        case _ _:
          False{}
    case Nil{}:
      False{}

def by_fact(
  fact: Boundary.Fact, +flags: Boundary.Flags, acts: List<&2, Act>, future: Bool, +client: Bool,
  waiting: Pending, route: Selection.Route, copied: Bool, revision: Revision.Revision
) -> View:
  match fact:
    case Boundary.Started{pid}:
      match client:
        case True{}:
          Unordered{}
        case False{}:
          plain(acts, flags, False{}, False{}, waiting, route, copied, revision)
    # A closed PTY ends a sequence on either route.
    case Boundary.PtyClosed{}:
      plain(acts, flags, False{}, client, waiting, Selection.Idle{}, copied, revision)
    case Boundary.Applied{effect}:
      client_only(client, applied(effect, flags, acts, client, waiting, route, copied, revision))
    case Boundary.Closed{full}:
      client_only(client, plain(acts, flags, False{}, client, waiting, route, copied, revision))
    case Boundary.Pressured{}:
      client_only(client, plain(acts, flags, False{}, client, waiting, route, copied, revision))
    case Boundary.RoleRepeated{}:
      client_only(client, role_repeated(acts, flags, client, waiting, route, copied, revision))
    case Boundary.Refused{version}:
      client_only(client, refused(acts, version, flags, client, waiting, route, copied, revision))
    case Boundary.PreviewVertical{named, direction}:
      client_only(
        client, request(PreviewPending{}, future, flags, acts, client, waiting, route, copied, revision)
      )
    case Boundary.PreviewSuperseded{named, direction}:
      client_only(
        client,
        plain_if(is_preview_supersession(acts), Nil{}, flags, client, waiting, route, copied, revision)
      )
    case Boundary.ScrollVertical{named, rows}:
      client_only(
        client, request(ScrollPending{}, future, flags, acts, client, waiting, route, copied, revision)
      )
    case Boundary.ReturnToLive{}:
      client_only(
        client, request(LivePending{}, False{}, flags, acts, client, waiting, route, copied, revision)
      )
    case Boundary.Wheel{input}:
      client_only(
        client, wheel(wheel_still(flags), acts, flags, client, waiting, route, copied, revision)
      )
    case Boundary.Selection{kind, named}:
      client_only(client, pointing(kind, future, flags, acts, client, waiting, route, copied, revision))
    case Boundary.Selected{outcome, presented}:
      client_only(
        client, host_outcome(outcome, presented, flags, acts, client, waiting, route, copied, revision)
      )
    case Boundary.Tick{state, direction, x, y}:
      client_only(client, tick(state, flags, acts, client, waiting, route, copied, revision))
    # ORB-C16: a resource whose last chunk was written publishes as output
    # does.
    case Boundary.Resources{delivered, idle, capped, due}:
      client_only(client, plain(acts, flags, False{}, client, waiting, route, copied, revision))
    # The host reports these only after Bend asks, and Fault only in place of
    # Started, for a worker that dies at once.
    case Boundary.Reaped{status}:
      Unordered{}
    case Boundary.ExitedBeforeStop{status}:
      Unordered{}
    case Boundary.NotReaped{}:
      Unordered{}
    case Boundary.Finished{}:
      Unordered{}
    case Boundary.Fault{pid}:
      Unordered{}
    case _:
      plain(acts, flags, False{}, client, waiting, route, copied, revision)

# ORB-C9: output that left no valid anchor, or newly enabled mouse tracking,
# clears the host selection before the fact is decided.
def unanchored_acts(
  acts: List<&2, Act>, fact: Boundary.Fact, +flags: Boundary.Flags, future: Bool, client: Bool,
  waiting: Pending, route: Selection.Route, copied: Bool, revision: Revision.Revision
) -> View:
  match acts:
    case Con{first, rest}:
      match first:
        case Cleared{advance}:
          by_fact(
            fact, flags, rest, future, client, waiting, cleared_route(route), copied,
            advanced(advance, revision)
          )
        case _:
          Violated{}
    case Nil{}:
      Violated{}

def anchoring(
  unanchored: Bool, fact: Boundary.Fact, +flags: Boundary.Flags, acts: List<&2, Act>,
  future: Bool, client: Bool, waiting: Pending, route: Selection.Route, copied: Bool,
  revision: Revision.Revision
) -> View:
  match unanchored:
    case True{}:
      unanchored_acts(acts, fact, flags, future, client, waiting, route, copied, revision)
    case False{}:
      by_fact(fact, flags, acts, future, client, waiting, route, copied, revision)

def fed(held: Bool, revision: Revision.Revision) -> Revision.Revision:
  match held:
    case True{}:
      revision
    case False{}:
      Revision.next(revision)

# ORB-C4: a fact the host applied before Bend answers changes presented state
# once: a PTY turn that fed output to the terminal, or a resource whose last
# chunk was written (ORB-C16), unless an update was held before it, a resize,
# and a host phase or tick that applied.
def fact_advance(
  fact: Boundary.Fact, held: Bool, revision: Revision.Revision
) -> Revision.Revision:
  match fact:
    case Boundary.Output{foreground, marks}:
      fed(held, revision)
    case Boundary.ChildExited{drained}:
      match drained:
        case True{}:
          fed(held, revision)
        case False{}:
          revision
    case Boundary.Resources{delivered, idle, capped, due}:
      match delivered:
        case True{}:
          fed(held, revision)
        case False{}:
          revision
    case Boundary.Applied{effect}:
      match effect:
        case Boundary.EffectResize{}:
          Revision.next(revision)
        case _:
          revision
    case Boundary.Selected{outcome, presented}:
      match outcome:
        case Boundary.SelectedFailed{}:
          revision
        case _:
          Revision.next(revision)
    case _:
      revision

def viewing(
  +fact: Boundary.Fact, +flags: Boundary.Flags, acts: List<&2, Act>, future: Bool, client: Bool,
  waiting: Pending, route: Selection.Route, copied: Bool, revision: Revision.Revision, held: Bool
) -> View:
  anchoring(
    Boundary.unanchored(flags), fact, flags, acts, future, client, waiting, route, copied,
    fact_advance(fact, held, revision)
  )

# Once a stop began, the host sends only the reap, an observer's loss, a
# tick or host phase that was already queued, and the resource plane's
# reports.
def ended_view(fact: Boundary.Fact) -> View:
  match fact:
    case Boundary.Reaped{status}:
      Ending{}
    case Boundary.ExitedBeforeStop{status}:
      Ending{}
    case Boundary.ObserverGone{}:
      Ending{}
    case Boundary.Tick{state, direction, x, y}:
      Ending{}
    case Boundary.Selected{outcome, presented}:
      Ending{}
    case Boundary.Resources{delivered, idle, capped, due}:
      Ending{}
    case _:
      Unordered{}

def view_check(
  view: View, fact: Boundary.Fact, +flags: Boundary.Flags, acts: List<&2, Act>, future: Bool
) -> View:
  match view:
    case Viewing{client, waiting, route, copied, revision, held}:
      viewing(fact, flags, acts, future, client, waiting, route, copied, revision, held)
    case Ending{}:
      ended_view(fact)
    case Unordered{}:
      Unordered{}
    case Violated{}:
      Violated{}

def pending(waiting: Session.Waiting) -> Pending:
  match waiting:
    case Session.Clear{}:
      Unrequested{}
    case Session.Waiting{request}:
      match request:
        case Session.PreviewRequest{direction}:
          PreviewPending{}
        case Session.ScrollRequest{rows}:
          ScrollPending{}
        case Session.LiveRequest{}:
          LivePending{}
        case Session.TickRequest{direction, x, y}:
          TickPending{}

def viewed(
  client: Bool, waiting: Session.Waiting, pointer: Session.Pointer, shown: Session.Shown
) -> View:
  match pointer:
    case Session.Pointer{route, presented, copied}:
      match shown:
        case Session.Shown{revision, held}:
          Viewing{client, pending(waiting), route, copied, revision, held}

# The view a session state starts the automaton in.
def view(state: Session.State) -> View:
  match state:
    case Session.State{session, shown, status}:
      match session:
        case Session.Session{life, written, observer, explicit, waiting, pointer, manage}:
          match life:
            case Orbit.Detached{pid}:
              viewed(False{}, waiting, pointer, shown)
            case Orbit.Attached{pid}:
              viewed(True{}, waiting, pointer, shown)
            case Orbit.Stopping{pid}:
              Ending{}
            case Orbit.Stopped{pid}:
              Ending{}

# Authority as the automaton keeps it.
def view_revision(view: View) -> Revision.Revision:
  match view:
    case Viewing{client, waiting, route, copied, revision, held}:
      revision
    case _:
      Revision.Revision{0, 0}

# A request names the revision of the frame it was made on; it is from the
# future when that revision is ahead of the automaton's authority, so a step
# whose revision departs from the automaton's answers some request wrongly.
def ahead_of(fact: Boundary.Fact, authority: Revision.Revision) -> Bool:
  match fact:
    case Boundary.PreviewVertical{named, direction}:
      Revision.ahead(named, authority)
    case Boundary.ScrollVertical{named, rows}:
      Revision.ahead(named, authority)
    case Boundary.Selection{kind, named}:
      Revision.ahead(named, authority)
    case _:
      False{}

def view_run(lines: List<&2, Boundary.Line>, +state: Session.State, +view: View) -> View:
  match lines:
    case Nil{}:
      view
    case Con{line, rest}:
      match line:
        case Boundary.Line{+fact, +flags}:
          view_run(
            rest, after(Session.step(fact, flags, state)),
            view_check(
              view, fact, flags, acts(decided(Session.step(fact, flags, state))),
              ahead_of(fact, view_revision(view))
            )
          )

def view_kept(view: View) -> Bool:
  match view:
    case Violated{}:
      False{}
    case _:
      True{}

law requests_and_view_follow_their_contracts:
  for lines: List<&2, Boundary.Line>
  for +state: Session.State
  {view_kept(view_run(lines, state, view(state))) == True{} : Bool}

# The management lease automaton of ORB-C13, C3, C5, C15 and C17 (docs/CONTRACTS.md),
# checked in both live and post-stop phases. Paired with lifecycle_follows_its_contracts
# (Stranger->Busy, Management{Gone/Bad/Allow} never detaches) and
# requests_and_view_follow_their_contracts (ManageRead stamped revision in live states).

# The management answers among step's decisions. Step's other decisions are
# outside this contract, and the automaton ignores them.
def reply(
  decision: Boundary.Decision, rest: List<&2, Management.Answer>
) -> List<&2, Management.Answer>:
  match decision:
    case Boundary.ManageAdmit{}:
      Management.Admit{} <> rest
    case Boundary.ManageBusy{}:
      Management.Busy{} <> rest
    case Boundary.ManageLease{}:
      Management.Lease{} <> rest
    case Boundary.ManageRejectIdentity{}:
      Management.RejectIdentity{} <> rest
    case Boundary.ManageReject{}:
      Management.RejectRequest{} <> rest
    case Boundary.ManageStatus{}:
      Management.Report{} <> rest
    case Boundary.ManageProgramStatus{}:
      Management.Records{} <> rest
    case Boundary.ManageRefuse{}:
      Management.Refuse{} <> rest
    case Boundary.ManageStop{}:
      Management.Shutdown{} <> rest
    case Boundary.ManageRead{revision}:
      Management.Readout{} <> rest
    case Boundary.ManageInput{}:
      Management.Write{} <> rest
    case Boundary.ManageAllow{}:
      Management.Name{} <> rest
    case Boundary.ManageDecline{}:
      Management.Decline{} <> rest
    case _:
      rest

def replies(decisions: List<&2, Boundary.Decision>) -> List<&2, Management.Answer>:
  match decisions:
    case Nil{}:
      Nil{}
    case Con{decision, rest}:
      reply(decision, replies(rest))

type Lease is Data:
  # Whether the child still runs and the management slot, as the management
  # audit keeps it.
  Leasing{live: Bool, slot: Management.Slot}
  # The host sent a fact its protocol rules out; nothing after it is checked.
  Disordered{}
  # A decision broke the contract.
  Breached{}

def management_signal(event: Boundary.ManagementEvent, live: Bool, held: Bool) -> Management.Signal:
  match event:
    case Boundary.ManagementEventConnect{}:
      Management.Connect{}
    case Boundary.ManagementEventAcquireValid{}:
      Management.Acquire{True{}}
    case Boundary.ManagementEventAcquireInvalid{}:
      Management.Acquire{False{}}
    case Boundary.ManagementEventStatus{}:
      Management.Status{}
    case Boundary.ManagementEventStop{}:
      Management.Stop{}
    case Boundary.ManagementEventBad{}:
      Management.Bad{}
    case Boundary.ManagementEventGone{}:
      Management.Gone{}
    case Boundary.ManagementEventRead{}:
      Management.Read{live, held}
    case Boundary.ManagementEventInput{}:
      Management.Input{live}
    case Boundary.ManagementEventAllow{}:
      Management.Allow{}
    case Boundary.ManagementEventInvalid{}:
      Management.Invalid{}

# An accepted Stop ends live execution (ORB-C12) while keeping the management
# slot; any other answer keeps live and the slot the audit gives.
def audited_lease(live: Bool, check: ManagementAudit, answer: Management.Answer) -> Lease:
  match check:
    case ManagementBroken{}:
      Breached{}
    case ManagementClean{slot}:
      match answer:
        case Management.Shutdown{}:
          Leasing{False{}, slot}
        case _:
          Leasing{live, slot}

# A management event gets at most one answer, and the management audit checks
# it from the slot the automaton keeps.
def answered_event(
  live: Bool, signal: Management.Signal, slot: Management.Slot,
  replies: List<&2, Management.Answer>
) -> Lease:
  match replies:
    case Nil{}:
      audited_lease(live, management_audit_slot(signal, slot, Management.Quiet{}), Management.Quiet{})
    case Con{+answer, rest}:
      match rest:
        case Nil{}:
          audited_lease(live, management_audit_slot(signal, slot, answer), answer)
        case _:
          Breached{}

# Any other fact answers nothing on the management socket.
def unanswered(replies: List<&2, Management.Answer>, lease: Lease) -> Lease:
  match replies:
    case Nil{}:
      lease
    case _:
      Breached{}

def on_lease(
  fact: Boundary.Fact, flags: Boundary.Flags, replies: List<&2, Management.Answer>,
  slot: Management.Slot
) -> Lease:
  match fact:
    case Boundary.Management{event}:
      answered_event(True{}, management_signal(event, True{}, Boundary.held(flags)), slot, replies)
    case Boundary.ProgramStatus{foreground}:
      answered_event(True{}, Management.ProgramStatus{True{}}, slot, replies)
    # ORB-C12: the child's exit begins the stop.
    case Boundary.ChildExited{drained}:
      unanswered(replies, Leasing{False{}, slot})
    # The host reports a reap only after Bend asks for one.
    case Boundary.Reaped{status}:
      Disordered{}
    case Boundary.ExitedBeforeStop{status}:
      Disordered{}
    case _:
      unanswered(replies, Leasing{True{}, slot})

# Post-stop: management/ProgramStatus audit with live=False; valid facts stay unanswered.
def post_stop_lease(
  fact: Boundary.Fact, flags: Boundary.Flags, replies: List<&2, Management.Answer>,
  slot: Management.Slot
) -> Lease:
  match fact:
    case Boundary.Management{event}:
      answered_event(False{}, management_signal(event, False{}, Boundary.held(flags)), slot, replies)
    case Boundary.ProgramStatus{foreground}:
      answered_event(False{}, Management.ProgramStatus{False{}}, slot, replies)
    case Boundary.Reaped{status}:
      unanswered(replies, Leasing{False{}, slot})
    case Boundary.ExitedBeforeStop{status}:
      unanswered(replies, Leasing{False{}, slot})
    case Boundary.NotReaped{}:
      unanswered(replies, Leasing{False{}, slot})
    case Boundary.ObserverGone{}:
      unanswered(replies, Leasing{False{}, slot})
    case Boundary.Tick{state, direction, x, y}:
      unanswered(replies, Leasing{False{}, slot})
    case Boundary.Selected{outcome, presented}:
      unanswered(replies, Leasing{False{}, slot})
    case Boundary.Resources{delivered, idle, capped, due}:
      unanswered(replies, Leasing{False{}, slot})
    case Boundary.Finished{}:
      unanswered(replies, Leasing{False{}, slot})
    case _:
      Disordered{}

def lease_check(
  lease: Lease, fact: Boundary.Fact, flags: Boundary.Flags,
  replies: List<&2, Management.Answer>
) -> Lease:
  match lease:
    case Leasing{live, slot}:
      match live:
        case True{}:
          on_lease(fact, flags, replies, slot)
        case False{}:
          post_stop_lease(fact, flags, replies, slot)
    case Disordered{}:
      Disordered{}
    case Breached{}:
      Breached{}

# The lease state a session state starts the automaton in.
def lease(state: Session.State) -> Lease:
  match state:
    case Session.State{session, shown, status}:
      match session:
        case Session.Session{life, written, observer, explicit, waiting, pointer, manage}:
          match life:
            case Orbit.Detached{pid}:
              Leasing{True{}, manage}
            case Orbit.Attached{pid}:
              Leasing{True{}, manage}
            case Orbit.Stopping{pid}:
              Leasing{False{}, manage}
            case Orbit.Stopped{pid}:
              Leasing{False{}, manage}

def slot_eq(a: Management.Slot, b: Management.Slot) -> Bool:
  match a b:
    case Management.Free{} Management.Free{}:
      True{}
    case Management.Negotiating{} Management.Negotiating{}:
      True{}
    case Management.Leased{} Management.Leased{}:
      True{}
    case Management.Closing{} Management.Closing{}:
      True{}
    case _ _:
      False{}

def when_lease(ok: Bool, lease: Lease) -> Lease:
  match ok:
    case True{}:
      lease
    case False{}:
      Breached{}

# Resulting session state must agree with the automaton's lease.
def align_lease(next: Lease, actual: Lease) -> Lease:
  match next:
    case Disordered{}:
      Disordered{}
    case Breached{}:
      Breached{}
    case Leasing{+live, +slot}:
      match actual:
        case Leasing{slive, sslot}:
          when_lease(Bool.and(bool_eq(live, slive), slot_eq(slot, sslot)), Leasing{live, slot})
        case _:
          Breached{}

def lease_run(lines: List<&2, Boundary.Line>, +state: Session.State, current: Lease) -> Lease:
  match lines:
    case Nil{}:
      current
    case Con{line, rest}:
      match line:
        case Boundary.Line{+fact, +flags}:
          lease_run(
            rest, after(Session.step(fact, flags, state)),
            align_lease(
              lease_check(current, fact, flags, replies(decided(Session.step(fact, flags, state)))),
              lease(after(Session.step(fact, flags, state)))
            )
          )

def lease_kept(lease: Lease) -> Bool:
  match lease:
    case Breached{}:
      False{}
    case _:
      True{}

law lease_authority_follows_its_contract:
  for lines: List<&2, Boundary.Line>
  for +state: Session.State
  {lease_kept(lease_run(lines, state, lease(state))) == True{} : Bool}
