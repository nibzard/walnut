---- MODULE McpCall ----
EXTENDS Naturals
CONSTANT Marker
VARIABLES readOnly, policy, yolo, interactive, branch, delegated, attached, grant, asked, phase, marked, recorded, approved, effects, crashes, wrongMark, unapproved
vars == <<readOnly, policy, yolo, interactive, branch, delegated, attached, grant, asked, phase, marked, recorded, approved, effects, crashes, wrongMark, unapproved>>
Fixed == <<readOnly, policy, yolo, interactive, branch, delegated>>

Granted == grant \in {"agent", "all"}
Auto == yolo \/ policy = "allow" \/ (policy = "reads" /\ readOnly) \/ asked
CanAsk == interactive /\ ~branch
Rerun == ~Marker \/ readOnly \/ ~marked
Blocked == ~attached \/ (branch /\ ~readOnly) \/ ~Rerun
Waiting == delegated /\ grant = "none"

Init == /\ readOnly \in BOOLEAN /\ policy \in {"ask", "reads", "allow"}
        /\ yolo \in BOOLEAN /\ interactive \in BOOLEAN /\ branch \in BOOLEAN
        /\ delegated \in BOOLEAN /\ attached \in BOOLEAN
        /\ grant \in IF delegated /\ attached THEN {"none", "all"} ELSE {"none"}
        /\ asked = FALSE /\ phase = "idle" /\ marked = FALSE /\ recorded = FALSE
        /\ approved = FALSE /\ effects = 0 /\ crashes = 0 /\ wrongMark = FALSE /\ unapproved = FALSE

Toggle ==
    /\ attached' = ~attached
    /\ grant' = IF attached THEN "none" ELSE grant
    /\ UNCHANGED <<readOnly, policy, yolo, interactive, branch, delegated, asked, phase, marked, recorded, approved, effects, crashes, wrongMark, unapproved>>

Refuse ==
    /\ phase = "idle"
    /\ \/ Blocked
       \/ delegated /\ grant = "denied"
       \/ Waiting /\ ~CanAsk
       \/ ~Waiting /\ ~Auto /\ ~CanAsk
    /\ phase' = "refused" /\ recorded' = TRUE
    /\ UNCHANGED <<readOnly, policy, yolo, interactive, branch, delegated, attached, grant, asked, marked, approved, effects, crashes, wrongMark, unapproved>>

Ask ==
    /\ phase = "idle" /\ ~Blocked /\ Waiting /\ CanAsk
    /\ grant' \in {"agent", "all", "denied"}
    /\ asked' = (grant' # "denied")
    /\ phase' = IF grant' = "denied" THEN "refused" ELSE "marked"
    /\ recorded' = (grant' = "denied")
    /\ marked' = (marked \/ grant' # "denied")
    /\ UNCHANGED <<readOnly, policy, yolo, interactive, branch, delegated, attached, approved, effects, crashes, wrongMark, unapproved>>

Decline ==
    /\ phase = "idle" /\ ~Blocked /\ ~Waiting /\ (~delegated \/ Granted) /\ ~Auto /\ CanAsk
    /\ phase' = "refused" /\ recorded' = TRUE
    /\ UNCHANGED <<readOnly, policy, yolo, interactive, branch, delegated, attached, grant, asked, marked, approved, effects, crashes, wrongMark, unapproved>>

Mark ==
    /\ phase = "idle" /\ ~Blocked /\ ~Waiting /\ (~delegated \/ Granted) /\ (Auto \/ CanAsk)
    /\ approved' = (approved \/ ~Auto)
    /\ wrongMark' = (wrongMark \/ (delegated /\ ~Granted))
    /\ marked' = TRUE /\ phase' = "marked"
    /\ UNCHANGED <<readOnly, policy, yolo, interactive, branch, delegated, attached, grant, asked, recorded, effects, crashes, unapproved>>

Call ==
    /\ phase = "marked"
    /\ effects' = effects + 1 /\ phase' = "called"
    /\ unapproved' = (unapproved \/ ~(Auto \/ approved))
    /\ UNCHANGED <<readOnly, policy, yolo, interactive, branch, delegated, attached, grant, asked, marked, recorded, approved, crashes, wrongMark>>

Save ==
    /\ phase = "called"
    /\ recorded' = TRUE /\ phase' = "done"
    /\ UNCHANGED <<readOnly, policy, yolo, interactive, branch, delegated, attached, grant, asked, marked, approved, effects, crashes, wrongMark, unapproved>>

Crash ==
    /\ phase \in {"marked", "called"} /\ crashes < 2
    /\ phase' = "idle" /\ crashes' = crashes + 1
    /\ UNCHANGED <<readOnly, policy, yolo, interactive, branch, delegated, attached, grant, asked, marked, recorded, approved, effects, wrongMark, unapproved>>

Work == Refuse \/ Ask \/ Decline \/ Mark \/ Call \/ Save
Next == Work \/ Toggle \/ Crash
Spec == Init /\ [][Next]_vars /\ WF_vars(Work)

AtMostOnce == ~readOnly => effects <= 1
MarkedBeforeEffect == effects > 0 => marked
ApprovedEffect == ~unapproved
BranchReadsOnly == branch /\ effects > 0 => readOnly
NoPromptWithoutChat == (approved \/ asked) => CanAsk
DelegateGranted == ~wrongMark
SavedOnce == recorded => phase \in {"done", "refused"}
Progress == <>(phase \in {"done", "refused"})
====
