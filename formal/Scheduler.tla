---- MODULE Scheduler ----
EXTENDS Naturals
VARIABLES due, cancelled, jobs, stage, snapshots, stopped
vars == <<due, cancelled, jobs, stage, snapshots, stopped>>
O == 1..2
Init == /\ due = 1 /\ cancelled = FALSE
        /\ jobs = [i \in O |-> 0] /\ stage = [i \in O |-> "absent"]
        /\ snapshots = {} /\ stopped = {}
Tick ==
    /\ ~cancelled /\ due \in O
    /\ jobs' = [jobs EXCEPT ![due] = @ + 1]
    /\ stage' = [stage EXCEPT ![due] = "queued"]
    /\ due' = due + 1
    /\ UNCHANGED <<cancelled, snapshots, stopped>>
Cancel ==
    /\ ~cancelled /\ cancelled' = TRUE
    /\ stopped' = {i \in O : stage[i] \in {"queued","absent"}}
    /\ stage' = [i \in O |-> IF stage[i] = "queued" THEN "cancelled" ELSE stage[i]]
    /\ UNCHANGED <<due, jobs, snapshots>>
Poll(i) ==
    /\ stage[i] = "queued" /\ i \notin snapshots
    /\ snapshots' = snapshots \cup {i}
    /\ UNCHANGED <<due, cancelled, jobs, stage, stopped>>
Advance(i, from, to) ==
    /\ stage[i] = from
    /\ stage' = [stage EXCEPT ![i] = to]
    /\ UNCHANGED <<due, cancelled, jobs, snapshots, stopped>>
Run(i) ==
    \/ (i \in snapshots /\ Advance(i,"queued","running"))
    \/ Advance(i,"running","paused")
    \/ Advance(i,"paused","resumed")
    \/ (stage[i] \in {"running","resumed"} /\ Advance(i,stage[i],"ended"))
    \/ Advance(i,"ended","done")
Work == Tick \/ (\E i \in O : Poll(i) \/ Run(i))
Next == Work \/ Cancel
Spec == Init /\ [][Next]_vars /\ WF_vars(Work)
Unique == \A i \in O : jobs[i] <= 1
NoLateStart == \A i \in stopped : stage[i] \in {"absent","cancelled"}
Drained == <>((cancelled \/ due = 3) /\ \A i \in O : stage[i] \in {"absent","cancelled","done"})
====
