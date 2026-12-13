pub fn may_start(owned: bool, approved: bool, recorded: bool) -> bool {
    owned && !approved && !recorded
}
