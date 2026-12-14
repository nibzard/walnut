---- MODULE WasmReplay ----
EXTENDS Naturals, FiniteSets
CONSTANT Heartbeat
VARIABLES owner, expired, phase, cursor, localApplied, localLogged, extStarted, extCommitted, extLogged, extAfterLog, extStartAfterLog, extKeys, replayDiverged, ended, failures
vars == <<owner, expired, phase, cursor, localApplied, localLogged, extStarted, extCommitted, extLogged, extAfterLog, extStartAfterLog, extKeys, replayDiverged, ended, failures>>
W == 1..2

Init == /\ owner = 0 /\ expired = FALSE /\ failures = 0
        /\ phase = [w \in W |-> "idle"]
        /\ cursor = [w \in W |-> 0]
        /\ localApplied = FALSE /\ localLogged = FALSE
        /\ extStarted = FALSE /\ extCommitted = 0 /\ extLogged = FALSE
        /\ extAfterLog = FALSE /\ extStartAfterLog = FALSE /\ extKeys = {}
        /\ replayDiverged = FALSE /\ ended = FALSE

Claim(w) ==
    /\ ~ended /\ phase[w] = "idle" /\ (owner = 0 \/ expired)
    /\ owner' = w /\ expired' = FALSE
    /\ phase' = [phase EXCEPT ![w] = "running"]
    /\ cursor' = [cursor EXCEPT ![w] = 0]
    /\ UNCHANGED <<localApplied, localLogged, extStarted, extCommitted, extLogged, extAfterLog, extStartAfterLog, extKeys, replayDiverged, ended, failures>>

ReplayLocal(w) ==
    /\ phase[w] = "running" /\ cursor[w] = 0 /\ localLogged
    /\ cursor' = [cursor EXCEPT ![w] = 1]
    /\ UNCHANGED <<owner, expired, phase, localApplied, localLogged, extStarted, extCommitted, extLogged, extAfterLog, extStartAfterLog, extKeys, replayDiverged, ended, failures>>

ReplayLocalMismatch(w) ==
    /\ phase[w] = "running" /\ cursor[w] = 0 /\ localLogged /\ ~localApplied
    /\ replayDiverged' = TRUE
    /\ UNCHANGED <<owner, expired, phase, cursor, localApplied, localLogged, extStarted, extCommitted, extLogged, extAfterLog, extStartAfterLog, extKeys, ended, failures>>

CommitLocal(w) ==
    /\ phase[w] = "running" /\ cursor[w] = 0 /\ ~localLogged /\ owner = w
    /\ localApplied' = TRUE /\ localLogged' = TRUE
    /\ cursor' = [cursor EXCEPT ![w] = 1]
    /\ expired' = FALSE
    /\ UNCHANGED <<owner, phase, extStarted, extCommitted, extLogged, extAfterLog, extStartAfterLog, extKeys, replayDiverged, ended, failures>>

ReplayExternal(w) ==
    /\ phase[w] = "running" /\ cursor[w] = 1 /\ extLogged
    /\ cursor' = [cursor EXCEPT ![w] = 2]
    /\ UNCHANGED <<owner, expired, phase, localApplied, localLogged, extStarted, extCommitted, extLogged, extAfterLog, extStartAfterLog, extKeys, replayDiverged, ended, failures>>

BeginExternal(w) ==
    /\ phase[w] = "running" /\ cursor[w] = 1 /\ ~extLogged /\ owner = w
    /\ extStarted' = TRUE
    /\ extStartAfterLog' = (extStartAfterLog \/ extLogged)
    /\ expired' = FALSE
    /\ phase' = [phase EXCEPT ![w] = "ext_calling"]
    /\ UNCHANGED <<owner, cursor, localApplied, localLogged, extCommitted, extLogged, extAfterLog, extKeys, replayDiverged, ended, failures>>

RunExternal(w) ==
    /\ phase[w] = "ext_calling"
    /\ extKeys' = extKeys \cup {"turn-call-seq-2"}
    /\ extAfterLog' = (extAfterLog \/ extLogged)
    /\ phase' = [phase EXCEPT ![w] = "ext_ready"]
    /\ UNCHANGED <<owner, expired, cursor, localApplied, localLogged, extStarted, extCommitted, extLogged, extStartAfterLog, replayDiverged, ended, failures>>

CommitExternal(w) ==
    /\ phase[w] = "ext_ready" /\ owner = w /\ ~extLogged
    /\ extCommitted' = extCommitted + 1
    /\ extLogged' = TRUE
    /\ cursor' = [cursor EXCEPT ![w] = 2]
    /\ expired' = FALSE
    /\ phase' = [phase EXCEPT ![w] = "running"]
    /\ UNCHANGED <<owner, localApplied, localLogged, extStarted, extAfterLog, extStartAfterLog, extKeys, replayDiverged, ended, failures>>

Finish(w) ==
    /\ phase[w] = "running" /\ cursor[w] = 2 /\ owner = w
    /\ ended' = TRUE
    /\ expired' = FALSE
    /\ phase' = [phase EXCEPT ![w] = "idle"]
    /\ UNCHANGED <<owner, cursor, localApplied, localLogged, extStarted, extCommitted, extLogged, extAfterLog, extStartAfterLog, extKeys, replayDiverged, failures>>

AbortStale(w) ==
    /\ phase[w] \in {"running", "ext_calling", "ext_ready"} /\ owner # w
    /\ phase' = [phase EXCEPT ![w] = "idle"]
    /\ cursor' = [cursor EXCEPT ![w] = 0]
    /\ UNCHANGED <<owner, expired, localApplied, localLogged, extStarted, extCommitted, extLogged, extAfterLog, extStartAfterLog, extKeys, replayDiverged, ended, failures>>

Interrupt(crash) ==
    /\ owner # 0 /\ ~expired /\ failures < 2 /\ ~ended /\ (crash \/ ~Heartbeat)
    /\ expired' = TRUE /\ failures' = failures + 1
    /\ phase' = IF crash THEN [phase EXCEPT ![owner] = "idle"] ELSE phase
    /\ cursor' = IF crash THEN [cursor EXCEPT ![owner] = 0] ELSE cursor
    /\ UNCHANGED <<owner, localApplied, localLogged, extStarted, extCommitted, extLogged, extAfterLog, extStartAfterLog, extKeys, replayDiverged, ended>>

Work == \E w \in W :
    Claim(w) \/ ReplayLocal(w) \/ ReplayLocalMismatch(w) \/ CommitLocal(w)
    \/ ReplayExternal(w) \/ BeginExternal(w) \/ RunExternal(w) \/ CommitExternal(w)
    \/ Finish(w) \/ AbortStale(w)

Next == Work \/ Interrupt(TRUE) \/ Interrupt(FALSE)
Spec == Init /\ [][Next]_vars /\ WF_vars(Work)

AtomicLocal == localApplied = localLogged
OnceCommitted == extCommitted <= 1
NoReplayAfterLog == ~extAfterLog
NoStartAfterLog == ~extStartAfterLog
StableKey == Cardinality(extKeys) <= 1
ExactReplay == ~replayDiverged
Progress == <>ended
====
