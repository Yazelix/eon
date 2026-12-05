# The management lease of ORB-C13: one management connection at a time, one
# validated lease, and Stop, ORB-C15's ProgramStatus, ORB-C17's ReadVisible
# and ReadHistory, ORB-C5's lease input and ORB-C3's AttachAllow only through
# it. Rust
# owns the record, the management socket and every identity check, reports
# each event, and carries out each answer; these pure functions decide every
# answer and are proved in PROOF.bend.

type Slot is Data:
  Free{}
  # A connection that has not acquired the lease yet.
  Negotiating{}
  Leased{}
  # A refused connection, which keeps the slot until its Failure is written
  # and it closes.
  Closing{}

type Signal is Data:
  # A new management connection.
  Connect{}
  # An Acquire request, and whether its identity matched the live run.
  Acquire{valid: Bool}
  Status{}
  Stop{}
  # A ProgramStatus request (ORB-C15), and whether the child still runs: once
  # a stop has begun or the child exited, its records end with the run.
  ProgramStatus{live: Bool}
  # A ReadVisible or ReadHistory request (ORB-C17), whether the child still
  # runs, and whether a synchronized update is held; the host reports it only
  # once none is.
  Read{live: Bool, held: Bool}
  # A lease input request (ORB-C5), and whether the child still runs.
  Input{live: Bool}
  # An AttachAllow request naming the process ORB-C3 may admit.
  Allow{}
  # A whole request that does not decode, or one sent while another was in
  # flight (ORB-C17).
  Invalid{}
  # A request that breaks framing: a bad header, or a payload over its kind's
  # bound.
  Bad{}
  # The connection closed, or its one-second negotiation bound passed.
  Gone{}

type Answer is Data:
  # Start the one-second negotiation bound.
  Admit{}
  # Answer Busy and close the new connection.
  Busy{}
  Lease{}
  # Failure(InvalidIdentity), then close.
  RejectIdentity{}
  # Failure(InvalidRequest), then close.
  RejectRequest{}
  Report{}
  # Answer ProgramStatus with the terminal's records.
  Records{}
  # Answer Busy on the lease, which stays.
  Refuse{}
  # Answer the read with its text: Visible or History (ORB-C17).
  Readout{}
  # Write the lease input and answer Input (ORB-C5).
  Write{}
  # Record the named process and answer Allowed (ORB-C13).
  Name{}
  # Answer Refused(InvalidRequest) on the lease, which stays.
  Decline{}
  # Stop the session through ORB-C12 and answer Stopped.
  Shutdown{}
  Quiet{}

# A request outside the lease: refused while negotiating, and answered
# nothing without a connection or on a refused one.
def unleased(slot: Slot) -> Answer:
  match slot:
    case Leased{}:
      Quiet{}
    case Free{}:
      Quiet{}
    case Negotiating{}:
      RejectRequest{}
    case Closing{}:
      Quiet{}

# A request is admitted only in the state it belongs to: Acquire while
# negotiating, Status, ProgramStatus, a text read, lease input, AttachAllow
# and Stop under the lease. ProgramStatus and lease input are answered while
# the child runs and refused Busy after, and a text read also while a
# synchronized update is held; none waits. A request that does not decode, or
# a pipelined one, is declined and keeps the lease.
def decide(signal: Signal, slot: Slot) -> Answer:
  match signal:
    case Connect{}:
      match slot:
        case Free{}:
          Admit{}
        case Negotiating{}:
          Busy{}
        case Leased{}:
          Busy{}
        case Closing{}:
          Busy{}
    case Acquire{valid}:
      match valid:
        case True{}:
          match slot:
            case Negotiating{}:
              Lease{}
            case Free{}:
              Quiet{}
            case Leased{}:
              RejectRequest{}
            case Closing{}:
              Quiet{}
        case False{}:
          match slot:
            case Negotiating{}:
              RejectIdentity{}
            case Free{}:
              Quiet{}
            case Leased{}:
              RejectRequest{}
            case Closing{}:
              Quiet{}
    case Status{}:
      match slot:
        case Leased{}:
          Report{}
        case Free{}:
          Quiet{}
        case Negotiating{}:
          RejectRequest{}
        case Closing{}:
          Quiet{}
    case Stop{}:
      match slot:
        case Leased{}:
          Shutdown{}
        case Free{}:
          Quiet{}
        case Negotiating{}:
          RejectRequest{}
        case Closing{}:
          Quiet{}
    case ProgramStatus{live}:
      match live:
        case True{}:
          match slot:
            case Leased{}:
              Records{}
            case Free{}:
              Quiet{}
            case Negotiating{}:
              RejectRequest{}
            case Closing{}:
              Quiet{}
        case False{}:
          match slot:
            case Leased{}:
              Refuse{}
            case Free{}:
              Quiet{}
            case Negotiating{}:
              RejectRequest{}
            case Closing{}:
              Quiet{}
    case Read{live, held}:
      match live held slot:
        case True{} False{} Leased{}:
          Readout{}
        case _ _ Leased{}:
          Refuse{}
        case _ _ other:
          unleased(other)
    case Input{live}:
      match live slot:
        case True{} Leased{}:
          Write{}
        case _ Leased{}:
          Refuse{}
        case _ other:
          unleased(other)
    case Allow{}:
      match slot:
        case Leased{}:
          Name{}
        case other:
          unleased(other)
    case Invalid{}:
      match slot:
        case Leased{}:
          Decline{}
        case other:
          unleased(other)
    case Bad{}:
      match slot:
        case Free{}:
          Quiet{}
        case Negotiating{}:
          RejectRequest{}
        case Leased{}:
          RejectRequest{}
        case Closing{}:
          Quiet{}
    case Gone{}:
      Quiet{}

def answer(slot: Slot, signal: Signal) -> Answer:
  decide(signal, slot)

# The slot after Rust carries out the answer: a refused connection holds the
# slot until it closes, a busy one never took the slot,
# and a stop keeps the lease until the run ends.
def after(answer: Answer, signal: Signal, slot: Slot) -> Slot:
  match answer:
    case Admit{}:
      Negotiating{}
    case Lease{}:
      Leased{}
    case RejectIdentity{}:
      Closing{}
    case RejectRequest{}:
      Closing{}
    case Busy{}:
      slot
    case Report{}:
      slot
    case Records{}:
      slot
    case Refuse{}:
      slot
    case Readout{}:
      slot
    case Write{}:
      slot
    case Name{}:
      slot
    case Decline{}:
      slot
    case Shutdown{}:
      slot
    case Quiet{}:
      match signal:
        case Gone{}:
          Free{}
        case _:
          slot

def next(+slot: Slot, +signal: Signal) -> Slot:
  after(answer(slot, signal), signal, slot)

def replay(events: List<&2, Signal>, +slot: Slot) -> Slot:
  match events:
    case Nil{}:
      slot
    case Con{+event, rest}:
      replay(rest, next(slot, event))
