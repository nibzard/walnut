---- MODULE Runtime ----
EXTENDS Naturals
CONSTANT Heartbeat
VARIABLES owner, expired, phase, effects, journal, failures, ended, writer, wasted
vars == <<owner, expired, phase, effects, journal, failures, ended, writer, wasted>>
W == 1..2
Init == /\ owner = 0 /\ expired = FALSE /\ failures = 0
        /\ phase = [w \in W |-> "idle"]
        /\ effects = 0 /\ journal = FALSE /\ ended = FALSE /\ writer = 0
        /\ wasted = FALSE
Claim(w) ==
    /\ ~ended /\ phase[w] \in {"idle","dead"} /\ (owner = 0 \/ expired \/ (owner \in W /\ phase[owner] = "dead"))
    /\ owner' = w /\ expired' = FALSE
    /\ phase' = [phase EXCEPT ![w] = IF journal THEN "finish" ELSE "calling"]
    /\ UNCHANGED <<effects, journal, failures, ended, writer, wasted>>
Return(w) ==
    /\ phase[w] = "calling"
    /\ phase' = [phase EXCEPT ![w] = "ready"]
    /\ UNCHANGED <<owner, expired, effects, journal, failures, ended, writer, wasted>>
Write(w) ==
    /\ phase[w] \in {"ready","finish"} /\ owner = w /\ ~expired
    /\ writer' = w /\ expired' = FALSE
    /\ IF phase[w] = "ready"
       THEN /\ effects' = effects + 1 /\ journal' = TRUE
            /\ phase' = [phase EXCEPT ![w] = "finish"]
            /\ UNCHANGED ended
       ELSE /\ ended' = TRUE
            /\ phase' = [phase EXCEPT ![w] = "idle"]
            /\ UNCHANGED <<effects, journal>>
    /\ UNCHANGED <<owner, failures, wasted>>
Reject(w) ==
    /\ phase[w] \in {"ready","finish"} /\ (owner # w \/ expired)
    /\ phase' = [phase EXCEPT ![w] = "idle"]
    /\ wasted' = TRUE
    /\ UNCHANGED <<owner, expired, effects, journal, failures, ended, writer>>
Interrupt(crash) ==
    /\ owner # 0 /\ ~expired /\ failures < 2 /\ ~ended /\ (crash \/ ~Heartbeat)
    /\ expired' = ~crash /\ failures' = failures + 1
    /\ phase' = IF crash THEN [phase EXCEPT ![owner] = "dead"] ELSE phase
    /\ UNCHANGED <<owner, effects, journal, ended, writer, wasted>>
Work == \E w \in W : Claim(w) \/ Return(w) \/ Write(w) \/ Reject(w)
Next == Work \/ Interrupt(TRUE) \/ Interrupt(FALSE)
Spec == Init /\ [][Next]_vars /\ WF_vars(Work)
Atomic == journal = (effects > 0)
Once == effects <= 1
Owned == [][writer' = owner]_<<effects, ended>>
Progress == <>ended
NoWaste == ~wasted
====
