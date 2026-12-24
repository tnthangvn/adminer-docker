use ig_tunnel::{Ssh, SshSignIn};
use serde_json::json;

#[test]
fn reads_every_sign_in_method_and_hides_secrets_from_debug() {
    let read = |sign_in| -> Ssh {
        serde_json::from_value(json!({ "host": "prod", "signIn": sign_in })).unwrap()
    };

    assert_eq!(
        read(json!({ "method": "config" })),
        Ssh {
            host: "prod".to_owned(),
            user: None,
            port: None,
            sign_in: SshSignIn::Config,
        }
    );
    let key = read(json!({ "method": "key", "path": "id_work", "passphrase": "hidden" }));
    let password = read(json!({ "method": "password", "password": "hidden" }));
    let printed = format!("{key:?} {password:?}");
    assert!(printed.contains("id_work"), "{printed}");
    assert!(!printed.contains("hidden"), "{printed}");
}
