---- MODULE Outbox ----
EXTENDS Naturals, FiniteSets
CONSTANT Legacy
VARIABLES status, attempts, workers, acknowledged, keys, custom
vars == <<status, attempts, workers, acknowledged, keys, custom>>
W == 1..2
Idle == [phase |-> "idle", count |-> 0]
Init == /\ status = "pending" /\ attempts = 0
        /\ workers = [w \in W |-> Idle]
        /\ acknowledged = FALSE /\ keys = {} /\ custom \in BOOLEAN
Read(w) ==
    /\ status = "pending" /\ workers[w] = Idle
    /\ workers' = [workers EXCEPT ![w] = [phase |-> "read", count |-> attempts]]
    /\ UNCHANGED <<status, attempts, acknowledged, keys>>
Send(w) ==
    /\ workers[w].phase = "read"
    /\ workers' = [workers EXCEPT ![w].phase = "sent"]
    /\ keys' = keys \cup {IF custom THEN "custom" ELSE "walnut-outbox-1"}
    /\ UNCHANGED <<status, attempts, acknowledged>>
Crash(w) ==
    /\ workers[w] # Idle
    /\ workers' = [workers EXCEPT ![w] = Idle]
    /\ UNCHANGED <<status, attempts, acknowledged, keys>>
Record(w, ok) ==
    /\ workers[w].phase = "sent"
    /\ workers' = [workers EXCEPT ![w] = Idle]
    /\ attempts' = attempts + 1
    /\ acknowledged' = (acknowledged \/ ok)
    /\ status' = IF ok \/ (~Legacy /\ status = "sent") THEN "sent"
                 ELSE IF (IF Legacy THEN workers[w].count ELSE attempts) >= 1
                      THEN "failed" ELSE "pending"
    /\ UNCHANGED keys
Next == /\ UNCHANGED custom
        /\ \E w \in W : Read(w) \/ Send(w) \/ Crash(w) \/ (\E ok \in BOOLEAN : Record(w,ok))
Spec == Init /\ [][Next]_vars
SentFinal == acknowledged => status = "sent"
StableKey == Cardinality(keys) <= 1
RetryLimit == attempts >= 2 => status # "pending"
====
