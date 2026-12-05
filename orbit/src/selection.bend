# Pointer sequences of ORB-C9: one left-pointer sequence at a time, routed when
# it begins to host selection or to the terminal, and kept on that route
# through Finish or Cancel. The worker's session (src/main.bend) stores the
# route, and Rust carries out each answer; these pure functions decide every
# answer and are proved in PROOF.bend.

type Route is Data:
  Idle{}
  Host{}
  Terminal{}

type Signal is Data:
  # A press from a presented revision: whether that revision is ahead of
  # authority, whether the terminal tracks the mouse, and whether Shift is held.
  Begin{future: Bool, tracking: Bool, shift: Bool}
  Update{}
  Finish{}
  Cancel{}
  # A request for the frozen copy, and whether one exists.
  Copy{copied: Bool}

type Answer is Data:
  # Failure(InvalidInput): a future revision, a press during a sequence, or
  # an update or finish with none.
  RejectAhead{}
  RejectActive{}
  RejectIdle{}
  RejectNoCopy{}
  # Carry the phase out on the sequence's route.
  HostPhase{}
  TerminalPhase{}
  Cancelled{}
  Copied{}
  Quiet{}

# Host selection unless the terminal tracks the mouse and Shift is not held.
def route_of(shift: Bool, tracking: Bool) -> Route:
  match shift:
    case True{}:
      Host{}
    case False{}:
      match tracking:
        case True{}:
          Terminal{}
        case False{}:
          Host{}

def phase(route: Route) -> Answer:
  match route:
    case Idle{}:
      RejectIdle{}
    case Host{}:
      HostPhase{}
    case Terminal{}:
      TerminalPhase{}

def begin(future: Bool, route: Route, tracking: Bool, shift: Bool) -> Answer:
  match future:
    case True{}:
      RejectAhead{}
    case False{}:
      match route:
        case Idle{}:
          phase(route_of(shift, tracking))
        case Host{}:
          RejectActive{}
        case Terminal{}:
          RejectActive{}

def answer(route: Route, signal: Signal) -> Answer:
  match signal:
    case Begin{future, tracking, shift}:
      begin(future, route, tracking, shift)
    case Update{}:
      phase(route)
    case Finish{}:
      phase(route)
    case Cancel{}:
      Cancelled{}
    case Copy{copied}:
      match copied:
        case True{}:
          Copied{}
        case False{}:
          RejectNoCopy{}

# The route after Rust carries out the answer.
def after(answer: Answer, signal: Signal, route: Route) -> Route:
  match answer:
    case HostPhase{}:
      match signal:
        case Finish{}:
          Idle{}
        case _:
          Host{}
    case TerminalPhase{}:
      match signal:
        case Finish{}:
          Idle{}
        case _:
          Terminal{}
    case Cancelled{}:
      Idle{}
    case Quiet{}:
      Idle{}
    case _:
      route

def next(+route: Route, +signal: Signal) -> Route:
  after(answer(route, signal), signal, route)

def replay(events: List<&2, Signal>, +route: Route) -> Route:
  match events:
    case Nil{}:
      route
    case Con{+event, rest}:
      replay(rest, next(route, event))
