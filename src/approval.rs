pub fn automatic(owned: bool, logged: bool, enabled: bool) -> bool {
    owned && logged && enabled
}
