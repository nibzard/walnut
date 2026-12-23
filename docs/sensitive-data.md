# Sensitive-data readiness review

**Decision: synthetic examples only for health.** This is a code and fixture
review, not a penetration test, compliance assessment or release approval.
See [data flows](privacy.md) and [retention evidence](data-lifecycle.md).

| Boundary | Available control | Unresolved requirement before sensitive use |
| --- | --- | --- |
| Workspace | Separate `--db` paths and narrow attachments | Test cross-project recall, forks, helpers, workers and restored jobs under separate OS identities. Same-user commands can access other files. |
| Stored data | OS file permissions and storage controls | No claim of application-level encryption. Evaluate encrypted volumes versus database encryption including journals, keys, snapshots and recovery. Neither protects an unlocked process. |
| Inference | Offline imports and SQL, no model needed | A local endpoint alone cannot establish local-only processing. Verify routing, review, tools, downloads, retries and fallback under denied egress. Fail closed when a provider is unavailable. |
| Sharing | Local read prompts, tool grants and separate delivery permission | A file grant is not per-field consent for model use. Require previews or redaction, explicit destination policy and a deny test for every network path. |
| Learning | Inspect `/skills`, `/skill NAME`, `/drafts`, `/show TURN`; disable automatic learning via `auto_skills` if needed | Audit literals in examples, learning records, outputs and snapshots. Disabling learning is not retrospective deletion and does not disable logging. |
| Retention | Backups, tracked undo and history | Specify retention by data class and test expiration across originals, derived data, restores and external processors. Prove or disclose exceptions before offering deletion. |

Use a separate OS account and restrictive file permissions for private
work. Do not use cross-domain joins or caregiver sharing without explicit
authority. A different database is not an access-control policy. Review
[health-specific requirements](health-safety.md) before considering any
non-synthetic deployment.
