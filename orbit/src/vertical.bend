# The vertical request slot of ORB-C8. Rust reports facts and carries out each
# answer; these pure functions decide every answer and are proved in PROOF.bend.

type Slot is Data:
  Empty{}
  Waiting{}

type Signal is Data:
  Request{future: Bool, routed: Bool, held: Bool}
  Publish{routed: Bool, held: Bool}

type Answer is Data:
  Reply{}
  Defer{}
  Resolve{}
  RejectBusy{}
  RejectAhead{}
  Quiet{}

def slot_of(occupied: Bool) -> Slot:
  match occupied:
    case True{}:
      Waiting{}
    case False{}:
      Empty{}

def occupied(slot: Slot) -> Bool:
  match slot:
    case Empty{}:
      False{}
    case Waiting{}:
      True{}

# A future revision fails first, a terminal-routed request is answered at
# once, and otherwise one request may wait for a synchronized update to end.
def request(future: Bool, routed: Bool, slot: Slot, held: Bool) -> Answer:
  match future:
    case True{}:
      RejectAhead{}
    case False{}:
      match routed:
        case True{}:
          Reply{}
        case False{}:
          match slot:
            case Empty{}:
              match held:
                case True{}:
                  Defer{}
                case False{}:
                  Reply{}
            case Waiting{}:
              RejectBusy{}

# A published frame resolves the waiting request unless the update is still held.
def publish(slot: Slot, routed: Bool, held: Bool) -> Answer:
  match slot:
    case Empty{}:
      Quiet{}
    case Waiting{}:
      match routed:
        case True{}:
          Resolve{}
        case False{}:
          match held:
            case True{}:
              Quiet{}
            case False{}:
              Resolve{}

def answer(slot: Slot, signal: Signal) -> Answer:
  match signal:
    case Request{future, routed, held}:
      request(future, routed, slot, held)
    case Publish{routed, held}:
      publish(slot, routed, held)

def after(slot: Slot, answer: Answer) -> Slot:
  match answer:
    case Defer{}:
      Waiting{}
    case Resolve{}:
      Empty{}
    case _:
      slot

def next(+slot: Slot, signal: Signal) -> Slot:
  after(slot, answer(slot, signal))

def replay(events: List<&2, Signal>, slot: Slot) -> Slot:
  match events:
    case Nil{}:
      slot
    case Con{event, rest}:
      replay(rest, next(slot, event))
