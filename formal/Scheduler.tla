---- MODULE Scheduler ----
EXTENDS Naturals
VARIABLES due, cancelled, jobs, stage, snapshots, stopped, attempts, broken
vars == <<due, cancelled, jobs, stage, snapshots, stopped, attempts, broken>>
O == 1..2
Init == /\ due = 1 /\ cancelled = FALSE
        /\ jobs = [i \in O |-> 0] /\ stage = [i \in O |-> "absent"]
        /\ snapshots = {} /\ stopped = {}
        /\ attempts = [i \in O |-> 0] /\ broken = "due"
Tick ==
    /\ ~cancelled /\ due \in O
    /\ jobs' = [jobs EXCEPT ![due] = @ + 1]
    /\ stage' = [stage EXCEPT ![due] = "queued"]
    /\ due' = due + 1
    /\ UNCHANGED <<cancelled, snapshots, stopped, attempts, broken>>
Cancel ==
    /\ ~cancelled /\ cancelled' = TRUE
    /\ stopped' = {i \in O : stage[i] \in {"queued","absent"}}
    /\ stage' = [i \in O |-> IF stage[i] = "queued" THEN "cancelled" ELSE stage[i]]
    /\ UNCHANGED <<due, jobs, snapshots, attempts, broken>>
Poll(i) ==
    /\ stage[i] = "queued" /\ i \notin snapshots
    /\ snapshots' = snapshots \cup {i}
    /\ UNCHANGED <<due, cancelled, jobs, stage, stopped, attempts, broken>>
Advance(i, from, to) ==
    /\ stage[i] = from
    /\ stage' = [stage EXCEPT ![i] = to]
    /\ UNCHANGED <<due, cancelled, jobs, snapshots, stopped, attempts, broken>>
Run(i) ==
    \/ (i \in snapshots /\ Advance(i,"queued","running"))
    \/ Advance(i,"running","paused")
    \/ Advance(i,"paused","resumed")
    \/ (stage[i] \in {"running","resumed"} /\ Advance(i,stage[i],"ended"))
    \/ Advance(i,"ended","done")
Fail(i) ==
    /\ stage[i] \in {"running","resumed"} /\ attempts[i] < 3
    /\ attempts' = [attempts EXCEPT ![i] = @ + 1]
    /\ stage' = [stage EXCEPT ![i] = IF attempts[i] + 1 = 3 THEN "failed" ELSE "running"]
    /\ UNCHANGED <<due, cancelled, jobs, snapshots, stopped, broken>>
Disable ==
    /\ broken = "due" /\ broken' = "disabled"
    /\ UNCHANGED <<due, cancelled, jobs, stage, snapshots, stopped, attempts>>
Work == Tick \/ Disable \/ (\E i \in O : Poll(i) \/ Run(i) \/ Fail(i))
Next == Work \/ Cancel
Spec == Init /\ [][Next]_vars /\ WF_vars(Work)
Unique == \A i \in O : jobs[i] <= 1
Bounded == \A i \in O : attempts[i] <= 3
NoLateStart == \A i \in stopped : stage[i] \in {"absent","cancelled"}
Drained == <>((cancelled \/ due = 3) /\ broken = "disabled" /\ \A i \in O : stage[i] \in {"absent","cancelled","done","failed"})
====
