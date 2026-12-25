use emuterra_secrets::SecretBuffer;

#[test]
fn secret_buffer_captures_and_transfers_only_into_a_redacted_secret() {
    let mut captured = SecretBuffer::new();
    captured.push_char('s');
    captured.push_str("ecret-demo");
    assert_eq!(format!("{captured:?}"), "«redacted»");

    let secret = captured.into_secret();
    assert_eq!(secret.expose(), "secret-demo");
    assert_eq!(format!("{secret:?}"), "«redacted»");
}

#[test]
fn clearing_a_secret_buffer_discards_its_contents() {
    let mut captured = SecretBuffer::new();
    captured.push_str("secret-demo");
    captured.clear();
    assert!(captured.is_empty());
}

#[test]
fn input_past_the_capacity_is_cut_and_never_reallocates() {
    let mut b = emuterra_secrets::SecretBuffer::new();
    b.push_str(&"x".repeat(emuterra_secrets::SecretBuffer::CAPACITY + 10));
    let s = b.into_secret();
    assert_eq!(s.expose().len(), emuterra_secrets::SecretBuffer::CAPACITY);
}
