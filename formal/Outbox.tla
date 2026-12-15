---- MODULE Outbox ----
EXTENDS Naturals, FiniteSets
CONSTANT Max
VARIABLES status, attempts, workers, acknowledged, keys, custom, claim, sends
vars == <<status, attempts, workers, acknowledged, keys, custom, claim, sends>>
W == 1..2
Idle == [phase |-> "idle"]
Init == /\ status = "pending" /\ attempts = 0
        /\ workers = [w \in W |-> Idle]
        /\ acknowledged = FALSE /\ keys = {} /\ custom \in BOOLEAN
        /\ claim = 0 /\ sends = 0
Read(w) ==
    /\ status = "pending" /\ attempts < Max /\ workers[w] = Idle /\ claim = 0
    /\ workers' = [workers EXCEPT ![w] = [phase |-> "read"]]
    /\ claim' = w
    /\ attempts' = attempts + 1
    /\ UNCHANGED <<status, acknowledged, keys, sends>>
Send(w) ==
    /\ workers[w].phase = "read"
    /\ workers' = [workers EXCEPT ![w].phase = "sent"]
    /\ keys' = keys \cup {IF custom THEN "custom" ELSE "walnut-outbox-1"}
    /\ sends' = sends + 1
    /\ UNCHANGED <<status, attempts, acknowledged, claim>>
Crash(w) ==
    /\ workers[w] # Idle
    /\ workers' = [workers EXCEPT ![w] = Idle]
    /\ UNCHANGED <<status, attempts, acknowledged, keys, claim, sends>>
Expire ==
    /\ claim # 0 /\ workers[claim] = Idle
    /\ claim' = 0
    /\ UNCHANGED <<status, attempts, workers, acknowledged, keys, sends>>
Unknown ==
    /\ status = "pending" /\ attempts >= Max /\ claim = 0
    /\ status' = "unknown"
    /\ UNCHANGED <<attempts, workers, acknowledged, keys, claim, sends>>
Record(w, ok) ==
    /\ workers[w].phase = "sent" /\ claim = w
    /\ workers' = [workers EXCEPT ![w] = Idle]
    /\ claim' = 0
    /\ acknowledged' = (acknowledged \/ ok)
    /\ status' = IF ok \/ status = "sent" THEN "sent"
                 ELSE IF attempts >= Max THEN "failed" ELSE "pending"
    /\ UNCHANGED <<attempts, keys, sends>>
Next == /\ UNCHANGED custom
        /\ (Expire \/ Unknown \/ \E w \in W : Read(w) \/ Send(w) \/ Crash(w) \/ (\E ok \in BOOLEAN : Record(w,ok)))
Spec == Init /\ [][Next]_vars
SentFinal == acknowledged => status = "sent"
StableKey == Cardinality(keys) <= 1
SendLimit == sends <= Max /\ attempts <= Max
ClaimedOnce == sends <= attempts
UnknownOnlyUnrecorded == status = "unknown" => ~acknowledged
OneSender == Cardinality({w \in W : workers[w].phase \in {"read","sent"}}) <= 1
====
