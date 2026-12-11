#[test]
fn get_attrs_or_skip() {
    // stty attrs require a tty; just ensure the API doesn't panic
    let _ = sigmaos_stty::get_attrs();
}
