pub fn pending(sent: bool, success: bool, exhausted: bool) -> bool {
    !sent && !success && !exhausted
}
