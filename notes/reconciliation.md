# Nut reconciliation (2027-01-01)

Two people change copies of one Nut. The owner compares the returned copy
with the rows at the time of the share, and then decides.

## Decisions

- **The model matches the records.** The runtime keeps the evidence and the
  review branch. The `reconcile` skill holds the method, and a user can edit
  it. There is no merge engine.
- **The base is in the Nut.** Each share stores the collections in
  `_nut_shares`, with a random ID. The first design used a folder beside the
  file. It lost the base after a rename. It could not work for a Nut that
  the iPhone shares and a computer reconciles.
- **Walnut reads the base from the local Nut.** The returned Nut supplies
  only the ID. A changed base in that file has no effect.
- **The share ID proves the relation.** The identity of the Nut does not.
  **Keep both** on the iPhone gives the copy a different identity, and that
  copy can still return.
- **Only the owner commits.** A model cannot commit a review branch. The
  branch has no secrets except the keys of model providers, and no MCP
  servers.

## Findings

In the [round trip](../smoke/cases/nut-reconcile/case.json), both copies
allocate key 2. One represents a hotel and the other represents a cafe.
Matching by key would lose one addition. The example uses a unique title
for the cafe. Repeating that proposal preserves one copy. Other collections
need their own matching rule.

## Limits

- A base has collections only. It has no chats, memories, photos or files.
  Walnut keeps eight bases of 16 MiB or less.
- A private export keeps the bases so the owner can move to another
  device. A shared copy carries the newest base and only references to the
  older ones. The newest base has the same rows as the copy, so it shows no
  deleted row. It lets the other person merge a later share of the owner.
  Chats and other records can still contain values from deleted rows.
- A base has values without column types. A table from the other person has
  no constraints in the review.
- Virtual tables and tables with generated columns are not staged.
- The iPhone can share and receive, but only the command line reconciles.

Open question: how does a person accept one part of a return now and a
different part later?
