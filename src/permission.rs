pub fn may_access(local: bool, ask: bool, declined: bool) -> bool {
    (local || ask) && !declined
}
