---- MODULE WasmBranchMerge ----
EXTENDS Naturals, FiniteSets
KEYS == {"r1", "r2"}
W == 1..2
VARIABLES main, base, localVal, target, raced, verified, status, committedVal, conflictSeen
vars == <<main, base, localVal, target, raced, verified, status, committedVal, conflictSeen>>

Init ==
    /\ main = [k \in KEYS |-> 0]
    /\ base = [w \in W |-> [k \in KEYS |-> 0]]
    /\ localVal = [w \in W |-> 0]
    /\ target = [w \in W |-> "none"]
    /\ raced = [w \in W |-> FALSE]
    /\ verified = [w \in W |-> FALSE]
    /\ status = [w \in W |-> "init"]
    /\ committedVal = [w \in W |-> 0]
    /\ conflictSeen = FALSE

Fork(w) ==
    /\ status[w] = "init"
    /\ base' = [base EXCEPT ![w] = main]
    /\ status' = [status EXCEPT ![w] = "forked"]
    /\ UNCHANGED <<main, localVal, target, raced, verified, committedVal, conflictSeen>>

RunWorker(w, k, isRace, passVerify) ==
    /\ status[w] = "forked"
    /\ k \in KEYS /\ isRace \in BOOLEAN /\ passVerify \in BOOLEAN
    /\ raced' = [raced EXCEPT ![w] = isRace]
    /\ target' = [target EXCEPT ![w] = k]
    /\ localVal' = [localVal EXCEPT ![w] = w]
    /\ verified' = [verified EXCEPT ![w] = passVerify]
    /\ status' = [status EXCEPT ![w] = "ran"]
    /\ UNCHANGED <<main, base, committedVal, conflictSeen>>

Rejected(w) == raced[w] /\ ~verified[w]
Conflict(w) == main[target[w]] # base[w][target[w]]

MergeOrDiscard(w) ==
    /\ status[w] = "ran"
    /\ IF Rejected(w) \/ Conflict(w) THEN
          /\ status' = [status EXCEPT ![w] = "discarded"]
          /\ conflictSeen' = (conflictSeen \/ (~Rejected(w) /\ Conflict(w)))
          /\ UNCHANGED <<main, committedVal>>
       ELSE
          /\ main' = [main EXCEPT ![target[w]] = localVal[w]]
          /\ committedVal' = [committedVal EXCEPT ![w] = localVal[w]]
          /\ status' = [status EXCEPT ![w] = "committed"]
          /\ UNCHANGED <<conflictSeen>>
    /\ UNCHANGED <<base, localVal, target, raced, verified>>

AllSettled == \A w \in W : status[w] \in {"committed", "discarded"}
Work == \E w \in W : Fork(w) \/ \E k \in KEYS, r, p \in BOOLEAN : RunWorker(w, k, r, p) \/ MergeOrDiscard(w)
Next == Work \/ (AllSettled /\ UNCHANGED vars)
Spec == Init /\ [][Next]_vars /\ WF_vars(Work)

TypeOK ==
    /\ status \in [W -> {"init", "forked", "ran", "committed", "discarded"}]
    /\ target \in [W -> (KEYS \cup {"none"})]

RacedCommitsVerified ==
    \A w \in W : (status[w] = "committed" /\ raced[w]) => verified[w]

NoLostUpdate ==
    /\ (\A w1, w2 \in W :
          (w1 # w2 /\ status[w1] = "committed" /\ status[w2] = "committed" /\ target[w1] = target[w2])
          => (base[w1][target[w1]] # base[w2][target[w2]]))
    /\ (\A w \in W :
          (status[w] = "committed" /\ (\A other \in W : (other # w /\ status[other] = "committed") => target[other] # target[w]))
          => main[target[w]] = committedVal[w])

ConflictDiscards ==
    conflictSeen => \E w \in W : status[w] = "discarded"

Progress == <>AllSettled
====
