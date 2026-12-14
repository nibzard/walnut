pub fn may_sql_write(
    replay: bool,
    reads_only: bool,
    destructive_op: bool,
    destructive_grant: bool,
) -> bool {
    !replay && !reads_only && (!destructive_op || destructive_grant)
}

pub fn may_fs_write(replay: bool, reads_only: bool) -> bool {
    !replay && !reads_only
}

pub fn may_outbox(replay: bool, delivery_grant: bool) -> bool {
    !replay && delivery_grant
}

pub fn may_host_call(replay: bool, local_grant: bool, ask: bool, declined: bool) -> bool {
    !replay && (local_grant || ask) && !declined
}

pub fn may_merge_branch(verified: bool, table_conflict: bool, file_conflict: bool) -> bool {
    verified && !table_conflict && !file_conflict
}

pub fn use_accel(schema_match: bool, source_match: bool, parity_passed: bool, trap: bool) -> bool {
    schema_match && source_match && parity_passed && !trap
}
