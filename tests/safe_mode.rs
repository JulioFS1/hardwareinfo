//! O modo seguro vale para o processo inteiro, por isso tem um arquivo só dele.

use std::fs;

use hardware_monitor::core::trial::{
    Refusal, consent, enter, finish, is_busy, retry, start, summary,
};

#[test]
fn readings_wait_for_consent_and_a_freeze_blocks_one() {
    let path = std::env::temp_dir().join(format!("hm-leituras-{}.json", std::process::id()));
    start(Some(path.clone()));
    assert!(enter("Memória").is_ok());
    assert_eq!(enter("Teste A").err(), Some(Refusal::Waiting));
    consent();
    let outer = enter("Teste A").unwrap();
    let inner = enter("Teste B").unwrap();
    assert!(is_busy());
    // O computador para aqui, e o programa abre de novo.
    std::mem::forget((inner, outer));
    start(Some(path.clone()));
    assert_eq!(enter("Teste B").err(), Some(Refusal::Blocked));
    assert!(enter("Teste A").is_ok());
    assert_eq!(summary().unwrap().blocked, ["Teste B"]);
    retry();
    assert!(enter("Teste B").is_ok());
    finish();
    // Uma saída normal não culpa ninguém.
    start(Some(path.clone()));
    let summary = summary().unwrap();
    assert!(summary.consent && summary.blocked.is_empty());
    assert_eq!(summary.approved, 3);
    fs::remove_file(path).unwrap();
}
