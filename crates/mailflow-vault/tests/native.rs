//! Teste contra o cofre real do SO (Gerenciador de Credenciais no Windows).
//!
//! Usa uma conta fictícia gerada na hora e apaga tudo no fim; nunca toca
//! credenciais existentes. Ignorado por padrão porque depende do cofre da
//! sessão: rodar com `cargo test -p mailflow-vault -- --ignored`.

use mailflow_vault::{SecretKind, SecretRef, Vault};

#[test]
#[ignore = "usa o cofre real do SO"]
fn native_vault_roundtrip() {
    let vault = Vault::native().expect("cofre nativo");
    let status = vault.probe();
    assert!(status.available, "{status:?}");

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let account = format!("00000000-0000-4000-8000-{:012x}", nanos % (1u128 << 48));
    let r = SecretRef::new(&account, SecretKind::OAuthRefresh).unwrap();
    assert_eq!(vault.get(&r), Ok(None));
    vault.set(&r, "token-de-teste-áé").unwrap();
    // Uma nova instância lê o que foi gravado (persistência real no SO).
    let other = Vault::native().unwrap();
    assert_eq!(other.get(&r).unwrap().as_deref(), Some("token-de-teste-áé"));
    assert_eq!(other.delete(&r), Ok(true));
    assert_eq!(vault.get(&r), Ok(None));
}
