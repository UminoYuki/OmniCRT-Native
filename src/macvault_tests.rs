use super::*;

const MAC: &str = "00:11:22:AA:BB:CC";
const MAC2: &str = "00:11:22:AA:BB:DD";

fn cipher() -> CipherFns<
    impl Fn(&[u8]) -> Option<Vec<u8>>,
    impl Fn(&[u8]) -> Option<Vec<u8>>,
> {
    // Reversible test double only. Production uses DPAPI.
    CipherFns::new(
        |b: &[u8]| Some(b.iter().map(|x| x ^ 0xA5).collect()),
        |b: &[u8]| Some(b.iter().map(|x| x ^ 0xA5).collect()),
    )
}

fn rec() -> Record {
    let mut r = Record::new(MAC, 23, "gpon", "level-one").unwrap();
    r.enable_password = Some("level-two".into());
    r.note = Some("Lab ONU".into());
    r
}

fn fresh() -> LoginSession {
    LoginSession::new(Some(MAC), 23, None)
}
fn known() -> LoginSession {
    LoginSession::new(Some(MAC), 23, Some(rec()))
}
fn send(s: &str) -> Action {
    Action::Send(format!("{s}\r"))
}
fn writes(actions: &[Action]) -> Vec<Action> {
    actions
        .iter()
        .filter(|a| matches!(a, Action::Save(_) | Action::AskUpdate { .. }))
        .cloned()
        .collect()
}
fn saved(actions: &[Action]) -> Record {
    match writes(actions).as_slice() {
        [Action::Save(r)] => r.clone(),
        other => panic!("expected one save, got {other:?}"),
    }
}
fn auto_login(s: &mut LoginSession) {
    assert_eq!(s.feed_output("Login: "), vec![send("gpon")]);
    assert_eq!(s.feed_output("\r
Password: "), vec![send("level-one")]);
    assert!(s.feed_output("\r
User> ").is_empty());
}

#[test]
fn normalizes_mac_formats() {
    for m in [
        "00:11:22:aa:bb:cc",
        " 00-11-22-AA-BB-CC ",
        "0011.22aa.bbcc",
        "001122aabbcc",
    ] {
        assert_eq!(normalize_mac(m).unwrap(), MAC);
    }
    for m in [
        "",
        "00:11:22:aa:bb",
        "00:11-22:aa:bb:cc",
        "00:11:22:aa:bb:gg",
        "00:00:00:00:00:00",
        "ff:ff:ff:ff:ff:ff",
        "01:00:5e:00:00:01",
        "001122aabbccdd",
        "００:11:22:aa:bb:cc",
        "0:011:22:aa:bb:cc",
    ] {
        assert!(normalize_mac(m).is_err(), "{m}");
    }
}

#[test]
fn checks_direct_subnets() {
    let ip = |s: &str| s.parse::<Ipv4Addr>().unwrap();
    assert!(same_subnet(ip("192.168.1.2"), ip("192.168.1.1"), 24));
    assert!(!same_subnet(ip("192.168.2.2"), ip("192.168.1.1"), 24));
    assert!(!same_subnet(ip("192.168.1.2"), ip("192.168.1.1"), 0));
    assert!(!same_subnet(ip("192.168.1.2"), ip("192.168.1.1"), 33));
    assert!(!same_subnet(ip("127.0.0.2"), ip("127.0.0.1"), 8));
    assert!(same_subnet(ip("169.254.1.2"), ip("169.254.1.1"), 32 - 16));
}

#[test]
fn store_separates_devices_and_ports() {
    let mut v = Vault::new();
    v.upsert(rec()).unwrap();
    v.upsert(Record::new(MAC, 26, "root", "root-pass").unwrap()).unwrap();
    v.upsert(Record::new(MAC2, 23, "other", "other-pass").unwrap()).unwrap();
    assert_eq!(v.len(), 3);
    assert_eq!(v.get("001122aabbcc", 26).unwrap().username, "root");
    assert_eq!(v.search("aa-bb-cc").len(), 2);
    assert_eq!(v.search("LAB").len(), 1);
    assert_eq!(v.search("root").len(), 1);
    assert_eq!(v.search("26").len(), 1);
    assert!(v.search("level-one").is_empty());
    assert_eq!(v.search("").len(), 3);

    let mut edited = rec();
    edited.mac = "001122aabbcc".into();
    edited.password = "edited".into();
    assert!(v.upsert(edited).unwrap().is_some());
    assert_eq!(v.len(), 3);
    assert_eq!(v.get(MAC, 23).unwrap().password.expose(), "edited");
    assert!(v.remove(MAC, 23).is_some());
    assert!(v.remove(MAC, 23).is_none());
    assert!(v.get(MAC, 26).is_some());
}

#[test]
fn rejects_control_characters_in_credentials() {
    assert!(Record::new(MAC, 23, "gpon", "bad\rreboot").is_err());
    assert!(Record::new(MAC, 23, "", "pass").is_err());
    assert!(Record::new(MAC, 0, "gpon", "pass").is_err());
    assert!(Record::new(MAC, 23, "gpon", "").is_err());
}

#[test]
fn encrypted_round_trip_and_no_plaintext() {
    let mut v = Vault::new();
    v.upsert(rec()).unwrap();
    let c = cipher();
    let json = v.to_json(&c).unwrap();
    assert!(!json.contains("level-one"));
    assert!(!json.contains("level-two"));
    assert!(json.contains("enablePassword"));
    let back = Vault::from_json(&json, &c).unwrap();
    assert_eq!(back.get(MAC, 23), Some(v.get(MAC, 23).unwrap()));
}

#[test]
fn encryption_failure_never_falls_back_to_plaintext() {
    let mut v = Vault::new();
    v.upsert(rec()).unwrap();
    let fail = CipherFns::new(|_: &[u8]| None, |_: &[u8]| None);
    assert_eq!(v.to_json(&fail).unwrap_err(), Error::Encryption);
    let empty = CipherFns::new(|_: &[u8]| Some(Vec::new()), |_: &[u8]| None);
    assert_eq!(v.to_json(&empty).unwrap_err(), Error::Encryption);
    let json = v.to_json(&cipher()).unwrap();
    assert_eq!(Vault::from_json(&json, &fail).unwrap_err(), Error::Decryption);
}

#[test]
fn detects_swapped_ciphertexts_and_bad_files() {
    let mut v = Vault::new();
    v.upsert(rec()).unwrap();
    let c = cipher();
    let json = v.to_json(&c).unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    value["records"][0]["port"] = 26.into();
    assert_eq!(
        Vault::from_json(&value.to_string(), &c).unwrap_err(),
        Error::Decryption
    );

    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    let p = value["records"][0]["password"].clone();
    value["records"][0]["enablePassword"] = p;
    assert_eq!(
        Vault::from_json(&value.to_string(), &c).unwrap_err(),
        Error::Decryption
    );

    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    let first = value["records"][0].clone();
    value["records"].as_array_mut().unwrap().push(first);
    assert_eq!(Vault::from_json(&value.to_string(), &c).unwrap_err(), Error::Format);
    assert_eq!(
        Vault::from_json(r#"{"version":2,"records":[]}"#, &c).unwrap_err(),
        Error::UnsupportedVersion
    );
    assert_eq!(Vault::from_json("{", &c).unwrap_err(), Error::Format);
}

#[test]
fn file_persistence_preserves_previous_file_on_encryption_error() {
    let dir = std::env::temp_dir().join(format!(
        "macvault-test-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
    ));
    let path = dir.join("onu-credentials.json");
    let c = cipher();
    assert!(Vault::load(&path, &c).unwrap().is_empty());
    let mut v = Vault::new();
    v.upsert(rec()).unwrap();
    v.save(&path, &c).unwrap();
    let before = fs::read_to_string(&path).unwrap();
    let fail = CipherFns::new(|_: &[u8]| None, |_: &[u8]| None);
    assert!(v.save(&path, &fail).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    assert_eq!(Vault::load(&path, &c).unwrap().len(), 1);
    fs::write(&path, "corrupt").unwrap();
    assert!(Vault::load(&path, &c).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn debug_output_redacts_secrets() {
    let mut s = known();
    let a = s.feed_input("partial-secret");
    let mut actions = a;
    s.reset();
    actions.extend(s.feed_output("Login: "));
    actions.extend(s.feed_output("\r
Password: "));
    actions.push(Action::Save(rec()));
    actions.push(Action::AskUpdate { old: rec(), new: rec() });
    s.feed_input("another-secret");
    let mut v = Vault::new();
    v.upsert(rec()).unwrap();
    let mut b = StartupBuffer::new();
    b.feed_input("buffer-secret");
    let debug = format!("{s:?} {actions:?} {v:?} {b:?} {:#?}", rec());
    for secret in ["level-one", "level-two", "gpon", "partial-secret", "another-secret", "buffer-secret", "Lab ONU"] {
        assert!(!debug.contains(secret), "{secret} leaked: {debug}");
    }
}

#[test]
fn captures_typed_login_and_enable_only_after_success() {
    let mut s = fresh();
    let mut all = Vec::new();
    all.extend(s.feed_output("------acl IP:192.168.1.2 --------\r
Login: "));
    for c in "gpon\r".chars() {
        all.extend(s.feed_input(&c.to_string()));
    }
    all.extend(s.feed_output("gpon\r
Password: "));
    for c in "wrong\r".chars() {
        all.extend(s.feed_input(&c.to_string()));
    }
    all.extend(s.feed_output("\r
Bad UserName or Bad Password , Login Failed.\r
Please retry\r
Login: "));
    assert!(all.is_empty(), "{all:?}");
    s.feed_input("gpon\r");
    s.feed_output("gpon\r
Password: ");
    assert!(s.feed_input("level-one\r").is_empty());
    let first = saved(&s.feed_output("\r
User> "));
    assert_eq!(first.username, "gpon");
    assert_eq!(first.password.expose(), "level-one");
    assert_eq!(first.enable_password, None);

    s.feed_input("en\r");
    assert!(s.feed_output("en\r
Password: ").is_empty());
    s.feed_input("bad\r");
    assert!(s.feed_output("\r
Bad Password...\r
User> ").is_empty());

    s.feed_input("enable\r");
    s.feed_output("enable\r
Password: ");
    s.feed_input("level-two\r");
    let second = saved(&s.feed_output("\r
Config# "));
    assert_eq!(second.enable_password.as_ref().unwrap().expose(), "level-two");

    let mut v = Vault::new();
    v.save_captured(first).unwrap();
    v.save_captured(second).unwrap();
    assert_eq!(v.get(MAC, 23).unwrap().enable_password.as_ref().unwrap().expose(), "level-two");
}

#[test]
fn handles_backspace_and_unicode() {
    let mut s = fresh();
    s.feed_output("Username: ");
    s.feed_input("gpox\x7fn\r");
    s.feed_output("\r
Password: ");
    s.feed_input("密码xx\x08\x08 1\r");
    let r = saved(&s.feed_output("
User>"));
    assert_eq!(r.username, "gpon");
    assert_eq!(r.password.expose(), "密码 1");
}

#[test]
fn ctrl_u_replaces_current_line() {
    let mut s = fresh();
    s.feed_output("Login: ");
    s.feed_input("wrong\x15gpon\r");
    s.feed_output("\r
Password: ");
    s.feed_input("pass\r");
    assert_eq!(saved(&s.feed_output("\r
User> ")).username, "gpon");
}

#[test]
fn captures_pasted_credentials_before_prompts() {
    let mut s = known_none_pasted();
    assert!(s.feed_output("Login: ").is_empty());
    assert!(s.feed_output("gpon\r
Password: ").is_empty());
    assert_eq!(saved(&s.feed_output("\r
User> ")).password.expose(), "level-one");
}

fn known_none_pasted() -> LoginSession {
    let mut s = fresh();
    assert!(s.feed_input("gpon\r
level-one\r
").is_empty());
    s
}

#[test]
fn captures_password_pasted_before_password_prompt() {
    let mut s = fresh();
    s.feed_output("Login: ");
    assert!(s.feed_input("gpon\rlevel-one\r").is_empty());
    let a = s.feed_output("gpon\r
Password: \r
User> ");
    assert_eq!(saved(&a).password.expose(), "level-one");
}

#[test]
fn four_line_paste_saves_both_levels_and_ignores_following_command() {
    let mut s = fresh();
    s.feed_output("Login: ");
    s.feed_input("\x1b[200~gpon\rlevel-one\ren\rlevel-two\rcd f\r\x1b[201~");
    let a = s.feed_output(
        "gpon\r
Password: \r
User> en\r
Password: \r
Config# cd f\r
Config# ",
    );
    let w = writes(&a);
    assert_eq!(w.len(), 2, "{a:?}");
    match &w[1] {
        Action::Save(r) => assert_eq!(r.enable_password.as_ref().unwrap().expose(), "level-two"),
        _ => panic!("{w:?}"),
    }
    assert!(s.feed_output("Password: ").is_empty());
}

#[test]
fn character_chunks_and_crlf_split_across_inputs() {
    let mut s = fresh();
    let mut actions = Vec::new();
    let events = [
        (false, "\x1b[32mLogin:\x1b[0m "),
        (true, "gpon\r"),
        (true, "
level-one\r"),
        (true, "
"),
        (false, "\r
Password: \r
User> "),
        (true, "en\rlevel-two\r"),
        (false, "en\r
Password: \r
Config# "),
    ];
    for (input, text) in events {
        for c in text.chars() {
            let t = c.to_string();
            if input {
                actions.extend(s.feed_input(&t));
            } else {
                actions.extend(s.feed_output(&t));
            }
        }
    }
    let w = writes(&actions);
    assert_eq!(w.len(), 2, "{actions:?}");
    if let Action::Save(r) = &w[1] {
        assert_eq!(r.password.expose(), "level-one");
        assert_eq!(r.enable_password.as_ref().unwrap().expose(), "level-two");
    } else {
        panic!();
    }
}

#[test]
fn every_output_split_produces_same_autofill() {
    let output = "\x1b]0;ONU\x07\x1b[1;32m------acl--------\x1b[0m\r
Login: \r
Password: \r
User> \r
";
    // Separate phases are needed for autofill because credentials are sent per prompt.
    let boundaries: Vec<usize> = output.char_indices().map(|(i, _)| i).chain([output.len()]).collect();
    for split in boundaries {
        let mut s = known();
        let mut a = s.feed_output(&output[..split]);
        a.extend(s.feed_output(&output[split..]));
        assert_eq!(a, vec![send("gpon"), send("level-one")], "split {split}");
    }
}

#[test]
fn ansi_split_inside_prompt() {
    let mut s = known();
    assert!(s.feed_output("\x1b").is_empty());
    assert!(s.feed_output("[3").is_empty());
    assert!(s.feed_output("3mLog").is_empty());
    assert!(s.feed_output("\x1b]title\x1b").is_empty());
    assert_eq!(s.feed_output(r"\in: "), vec![send("gpon")]);
}

#[test]
fn automatic_login_and_enable() {
    let mut s = known();
    auto_login(&mut s);
    assert!(s.feed_input("en\r").is_empty());
    assert_eq!(s.feed_output("en\r
Password: "), vec![send("level-two")]);
    assert!(s.feed_output("\r
Config# ").is_empty());
}

#[test]
fn failed_stored_login_stops_and_asks_before_updating() {
    let mut s = known();
    s.feed_output("Login: ");
    s.feed_output("gpon\r
Password: ");
    let a = s.feed_output("\r
Bad UserName or Bad Password , Login Failed.\r
Please retry\r
Login: ");
    assert_eq!(a.len(), 1);
    assert!(matches!(a[0], Action::Notify(_)));

    s.feed_input("gpon\rwrong-again\r");
    assert!(s.feed_output("gpon\r
Password: \r
Bad Password...\r
Login: ").is_empty());

    s.feed_input("gpon\rnew-one\r");
    let a = s.feed_output("gpon\r
Password: \r
User> ");
    match a.as_slice() {
        [Action::AskUpdate { old, new }] => {
            assert_eq!(old.password.expose(), "level-one");
            assert_eq!(new.password.expose(), "new-one");
            assert_eq!(new.note, old.note);
            assert_eq!(new.enable_password, old.enable_password);
            let mut v = Vault::new();
            v.upsert(old.clone()).unwrap();
            assert_eq!(v.get(MAC, 23).unwrap(), old);
            v.apply_update(old, new).unwrap();
            assert_eq!(v.get(MAC, 23).unwrap().password.expose(), "new-one");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn repeated_login_prompt_without_error_message_is_failure() {
    let mut s = known();
    s.feed_output("Login: ");
    s.feed_output("\r
Password: ");
    let a = s.feed_output("\r
Login: ");
    assert!(!a.iter().any(|x| matches!(x, Action::Send(_))));
    assert!(a.iter().any(|x| matches!(x, Action::Notify(_))));
}

#[test]
fn repeated_password_prompt_does_not_retry() {
    let mut s = known();
    s.feed_output("Login: ");
    s.feed_output("\r
Password: ");
    let a = s.feed_output("\r
Password: ");
    assert!(!a.iter().any(|x| matches!(x, Action::Send(_))));
}

#[test]
fn failed_enable_never_retries_automatically() {
    let mut s = known();
    auto_login(&mut s);
    s.feed_input("en\r");
    assert_eq!(s.feed_output("en\r
Password: "), vec![send("level-two")]);
    let a = s.feed_output("\r
Bad Password...\r
User> ");
    assert!(matches!(a.as_slice(), [Action::Notify(_)]), "{a:?}");

    s.feed_input("en\r");
    assert!(s.feed_output("en\r
Password: ").is_empty());
    s.feed_input("new-two\r");
    let a = s.feed_output("\r
Config# ");
    match a.as_slice() {
        [Action::AskUpdate { old, new }] => {
            assert_eq!(old.password, new.password);
            assert_eq!(new.enable_password.as_ref().unwrap().expose(), "new-two");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn repeated_enable_password_prompt_accepts_manual_retry() {
    let mut s = known();
    auto_login(&mut s);
    s.feed_input("en\r");
    s.feed_output("en\r
Password: ");
    let a = s.feed_output("\r
Password: ");
    assert!(!a.iter().any(|x| matches!(x, Action::Send(_))));
    s.feed_input("replacement\r");
    let a = s.feed_output("\r
Config# ");
    assert!(matches!(a.as_slice(), [Action::AskUpdate { .. }]));
}

#[test]
fn same_credentials_after_transient_failure_do_not_ask() {
    let mut s = known();
    s.feed_output("Login: ");
    s.feed_output("\r
Password: ");
    s.feed_output("\r
Login Failed\r
Login: ");
    s.feed_input("gpon\rlevel-one\r");
    assert!(s.feed_output("\r
Password: \r
User> ").is_empty());
}

#[test]
fn ignores_password_prompts_after_login() {
    let mut s = known();
    auto_login(&mut s);
    s.feed_input("passwd\r");
    let mut a = Vec::new();
    a.extend(s.feed_output("passwd\r
Old Password: "));
    a.extend(s.feed_input("level-one\r"));
    a.extend(s.feed_output("\r
New Password: "));
    a.extend(s.feed_input("changed\r"));
    a.extend(s.feed_output("\r
Confirm Password: "));
    a.extend(s.feed_input("changed\r"));
    a.extend(s.feed_output("\r
User> "));
    a.extend(s.feed_input("other\r"));
    a.extend(s.feed_output("other\r
Password: "));
    a.extend(s.feed_input("en\r"));
    a.extend(s.feed_output("\r
User> "));
    assert!(a.is_empty(), "{a:?}");

    // The ignored password input was consumed, so a real enable still works.
    s.feed_input("en\r");
    assert_eq!(s.feed_output("en\r
Password: "), vec![send("level-two")]);
}

#[test]
fn enable_requires_exact_command_and_immediate_prompt() {
    let mut s = known();
    auto_login(&mut s);
    for cmd in ["show en", "enable 15", "end", "en;show"] {
        s.feed_input(&format!("{cmd}\r"));
        assert!(s.feed_output(&format!("{cmd}\r
Password: ")).is_empty());
        s.feed_input("x\r");
        s.feed_output("\r
User> ");
    }
    s.feed_input("en\r");
    assert!(s.feed_output("en\r
Changing mode\r
Password: ").is_empty());
}

#[test]
fn enable_without_password_does_not_save() {
    let mut r = rec();
    r.enable_password = None;
    let mut s = LoginSession::new(Some(MAC), 23, Some(r));
    auto_login(&mut s);
    s.feed_input("en\r");
    assert!(s.feed_output("en\r
Config# ").is_empty());
    assert!(s.feed_output("\r
Password: ").is_empty());
}

#[test]
fn first_level_two_password_is_added_to_existing_record() {
    let mut r = rec();
    r.enable_password = None;
    let mut s = LoginSession::new(Some(MAC), 23, Some(r.clone()));
    auto_login(&mut s);
    s.feed_input("en\r");
    assert!(s.feed_output("en\r
Password: ").is_empty());
    s.feed_input("new-two\r");
    let got = saved(&s.feed_output("\r
Config# "));
    let mut v = Vault::new();
    v.upsert(r).unwrap();
    s.commit_save(&mut v, got).unwrap();
    assert_eq!(v.get(MAC, 23).unwrap().note.as_deref(), Some("Lab ONU"));
    assert_eq!(v.get(MAC, 23).unwrap().enable_password.as_ref().unwrap().expose(), "new-two");
}

#[test]
fn port_26_root_login_is_independent() {
    let mut r = Record::new(MAC, 26, "root", "root-pass").unwrap();
    r.updated = 1;
    let mut s = LoginSession::new(Some(MAC), 26, None);
    s.feed_output("Login: ");
    s.feed_input("root\r");
    s.feed_output("root\r
Password: ");
    s.feed_input("root-pass\r");
    let got = saved(&s.feed_output("\r
root@ONU:~# "));
    assert_eq!(got.port, 26);
    assert_eq!(got.username, "root");

    let mismatched = LoginSession::new(Some(MAC), 26, Some(rec()));
    assert!(!mismatched.is_active());
    let mut s = LoginSession::new(Some(MAC), 26, Some(r));
    assert_eq!(s.feed_output("Login: "), vec![send("root")]);
}

#[test]
fn manual_input_takes_precedence_over_autofill() {
    let mut s = known();
    s.feed_input("gpon\rlevel-one\r");
    assert!(s.feed_output("Login: \r
Password: \r
User> ").is_empty());

    let mut s = known();
    s.feed_input("g");
    assert!(s.feed_output("Login: ").is_empty());
    s.feed_input("pon\r");
    // Don't combine a manually entered username with an automatic password.
    assert!(s.feed_output("\r
Password: ").is_empty());
}

#[test]
fn no_mac_means_inactive() {
    for mac in [None, Some("invalid")] {
        let mut s = LoginSession::new(mac, 23, Some(rec()));
        assert!(!s.is_active());
        assert!(s.feed_input("gpon\rlevel-one\r").is_empty());
        assert!(s.feed_output("Login: \r
Password: \r
User> ").is_empty());
    }
}

#[test]
fn reconnect_clears_state_and_uses_new_device() {
    let mut s = fresh();
    s.feed_output("Login: ");
    s.feed_input("gpon\r");
    s.reset();
    assert!(s.feed_output("Login: ").is_empty());
    s.feed_input("root\r");
    s.feed_output("\r
Password: ");
    s.feed_input("p\r");
    assert_eq!(saved(&s.feed_output("\r
User> ")).username, "root");

    let mut s = known();
    s.feed_output("Login: ");
    s.feed_output("\r
Password: ");
    s.feed_output("\r
Login Failed\r
");
    s.reset();
    auto_login(&mut s);

    s.reconnect(Some(MAC2), 23, None);
    assert!(s.feed_output("Login: ").is_empty());
    s.reconnect(None, 23, None);
    assert!(!s.is_active());

    let mut s = known();
    s.disable();
    assert!(s.feed_output("Login: ").is_empty());
}

#[test]
fn disconnect_before_success_saves_nothing() {
    let mut s = fresh();
    s.feed_output("Login: ");
    s.feed_input("gpon\rlevel-one\r");
    assert!(s.feed_output("gpon\r
Password: ").is_empty());
    s.disable();
    assert!(s.feed_output("\r
User> ").is_empty());
}

#[test]
fn logout_does_not_trigger_another_automatic_login() {
    let mut s = known();
    auto_login(&mut s);
    s.feed_input("exit\r");
    assert!(s.feed_output("exit\r
Login: ").is_empty());
    assert!(!s.is_active());
}

#[test]
fn unsupported_editing_does_not_save_uncertain_input() {
    let mut s = known();
    s.feed_output("Login: ");
    s.feed_output("gpon\r
Password: ");
    s.feed_output("\r
User> ");
    s.feed_input("\x1b[A\r");
    assert!(s.feed_output("\r
Password: ").is_empty());

    let mut s = fresh();
    s.feed_output("Login: ");
    s.feed_input("gpon\r");
    s.feed_output("\r
Password: ");
    s.feed_input("abc\x1b[DZ\r");
    let a = s.feed_output("\r
User> ");
    assert!(writes(&a).is_empty());
    assert!(!s.is_active());
}

#[test]
fn forced_password_change_prevents_saving() {
    let mut s = fresh();
    s.feed_output("Login: ");
    s.feed_input("gpon\rlevel-one\r");
    let a = s.feed_output("\r
Password: \r
New Password: ");
    assert!(writes(&a).is_empty());
    assert!(!s.is_active());
}

#[test]
fn interrupt_and_limits_disable_capture() {
    let mut s = known();
    s.feed_output("Login: ");
    let a = s.feed_input("\x03");
    assert!(matches!(a.as_slice(), [Action::Notify(_)]));
    assert!(!s.is_active());

    let mut s = fresh();
    s.feed_input(&"x".repeat(MAX_LINE + 1));
    assert!(!s.is_active());

    let mut s = fresh();
    s.feed_input(&"x\r".repeat(MAX_QUEUE + 1));
    assert!(!s.is_active());
}

#[test]
fn ignores_prompts_embedded_in_banner_text() {
    let mut s = known();
    let a = s.feed_output("Last login: yesterday\r
Welcome to Password: area\r
");
    assert!(a.is_empty());
    assert_eq!(s.feed_output("onu login: "), vec![send("gpon")]);
}

#[test]
fn initial_empty_enter_is_ignored() {
    let mut s = fresh();
    s.feed_input("\r");
    s.feed_output("Login: ");
    s.feed_input("gpon
level-one
");
    let a = s.feed_output("\r
Password: \r
User> ");
    assert_eq!(saved(&a).username, "gpon");
}

#[test]
fn shell_without_login_disables_feature() {
    let mut s = known();
    assert!(s.feed_output("User> ").is_empty());
    assert!(!s.is_active());
    assert!(s.feed_input("en\r").is_empty());
}

#[test]
fn store_prevents_silent_overwrite_and_stale_updates() {
    let mut v = Vault::new();
    let old = rec();
    v.upsert(old.clone()).unwrap();
    let mut new = old.clone();
    new.password = "new".into();
    assert_eq!(v.save_captured(new.clone()), Err(Error::Conflict));

    let mut edited = old.clone();
    edited.username = "different".into();
    v.upsert(edited.clone()).unwrap();
    assert_eq!(v.apply_update(&old, &new).unwrap_err(), Error::Conflict);
    assert_eq!(v.get(MAC, 23), Some(&edited));

    v.remove(MAC, 23);
    assert_eq!(v.apply_update(&old, &new).unwrap_err(), Error::NotFound);
}

#[test]
fn independent_pending_updates_can_be_approved_separately() {
    let mut v = Vault::new();
    v.upsert(rec()).unwrap();
    let mut s = known();
    s.feed_output("Login: ");
    s.feed_output("\r
Password: ");
    s.feed_output("\r
Login Failed\r
Login: ");
    s.feed_input("gpon\rnew-one\r");
    let a = s.feed_output("\r
Password: \r
User> ");
    let (old1, new1) = match &a[0] {
        Action::AskUpdate { old, new } => (old.clone(), new.clone()),
        _ => panic!("{a:?}"),
    };
    s.feed_input("en\r");
    assert_eq!(s.feed_output("\r
Password: "), vec![send("level-two")]);
    s.feed_output("\r
Bad Password...\r
User> ");
    s.feed_input("en\rnew-two\r");
    let b = s.feed_output("\r
Password: \r
Config# ");
    let (old2, new2) = match &b[0] {
        Action::AskUpdate { old, new } => (old.clone(), new.clone()),
        _ => panic!("{b:?}"),
    };
    v.apply_update(&old2, &new2).unwrap();
    assert_eq!(v.get(MAC, 23).unwrap().password.expose(), "level-one");
    v.apply_update(&old1, &new1).unwrap();
    let r = v.get(MAC, 23).unwrap();
    assert_eq!(r.password.expose(), "new-one");
    assert_eq!(r.enable_password.as_ref().unwrap().expose(), "new-two");
}

#[test]
fn first_enable_capture_after_approved_login_update() {
    let mut r = rec();
    r.enable_password = None;
    let mut v = Vault::new();
    v.upsert(r.clone()).unwrap();
    let mut s = LoginSession::new(Some(MAC), 23, Some(r));
    s.feed_output("Login: ");
    s.feed_output("\r
Password: ");
    s.feed_output("\r
Login Failed\r
Login: ");
    s.feed_input("gpon\rnew-one\r");
    let a = s.feed_output("\r
Password: \r
User> ");
    if let [Action::AskUpdate { old, new }] = a.as_slice() {
        v.apply_update(old, new).unwrap();
    } else {
        panic!("{a:?}");
    }
    s.feed_input("en\rnew-two\r");
    let got = saved(&s.feed_output("\r
Password: \r
Config# "));
    s.commit_save(&mut v, got).unwrap();
    let r = v.get(MAC, 23).unwrap();
    assert_eq!(r.password.expose(), "new-one");
    assert_eq!(r.enable_password.as_ref().unwrap().expose(), "new-two");
}

#[test]
fn startup_buffer_replays_when_arp_finishes() {
    let mut b = StartupBuffer::new();
    b.feed_output("welcome\r
Login: ");
    let mut s = known();
    assert_eq!(b.finish(&mut s), vec![send("gpon")]);

    let mut b = StartupBuffer::new();
    b.feed_output("Login: ");
    b.feed_input("gpon\rlevel-one\r");
    b.feed_output("gpon\r
Password: \r
User> ");
    let mut s = fresh();
    assert_eq!(saved(&b.finish(&mut s)).username, "gpon");

    let mut b = StartupBuffer::new();
    b.feed_output("Login: ");
    b.feed_input("gp");
    let mut s = known();
    assert!(b.finish(&mut s).is_empty());
    s.feed_input("on\r");
    assert!(s.feed_output("\r
Password: ").is_empty());

    let mut b = StartupBuffer::new();
    b.feed_output(&"x".repeat(MAX_STARTUP + 1));
    let mut s = known();
    assert!(b.finish(&mut s).is_empty());
    assert!(!s.is_active());
}

#[test]
fn enable_failure_with_error_lines_reprompts_and_asks_update() {
    let mut rec = Record::new("00:11:22:AA:BB:CC", 23, "admin", "p1").unwrap();
    rec.enable_password = Some(Secret::new("old-en"));
    let mut s = LoginSession::new(Some("00:11:22:AA:BB:CC"), 23, Some(rec.clone()));

    // Auto-login level 1
    let a = s.feed_output("Login: ");
    assert_eq!(a, vec![Action::Send("admin\r".into())]);
    let a = s.feed_output("admin\r\nPassword: ");
    assert_eq!(a, vec![Action::Send("p1\r".into())]);
    assert!(s.feed_output("\r\nUser> ").is_empty());

    // User types "en", device prompts Password, auto-fill sends old-en
    assert!(s.feed_input("en\r").is_empty());
    let a = s.feed_output("en\r\nPassword: ");
    assert_eq!(a, vec![Action::Send("old-en\r".into())]);

    // Real ONU failure sequence: error lines then direct Password re-prompt without another en
    let a = s.feed_output("\r\nBad Password...\r\nPlease retry\r\nPassword: ");
    assert_eq!(a.len(), 1);
    assert!(matches!(&a[0], Action::Notify(_)));
    // Must not auto-fill the retry
    assert!(!a.iter().any(|x| matches!(x, Action::Send(_))));

    // Manual retry succeeds into Config# (followed by another command on the same line)
    assert!(s.feed_input("new-en\r").is_empty());
    let a = s.feed_output("\r\nConfig# cd om");
    assert_eq!(a.len(), 1);
    match &a[0] {
        Action::AskUpdate { old, new } => {
            assert_eq!(old.enable_password, Some(Secret::new("old-en")));
            assert_eq!(new.enable_password, Some(Secret::new("new-en")));
            assert_eq!(new.username, "admin");
            assert_eq!(new.password, Secret::new("p1"));
        }
        other => panic!("expected AskUpdate, got {other:?}"),
    }
}

#[test]
fn enable_failure_with_error_lines_first_capture_saves() {
    let rec = Record::new("00:11:22:AA:BB:CC", 23, "admin", "p1").unwrap();
    let mut s = LoginSession::new(Some("00:11:22:AA:BB:CC"), 23, Some(rec));

    let _ = s.feed_output("Login: ");
    let _ = s.feed_output("admin\r\nPassword: ");
    let _ = s.feed_output("\r\nUser> ");

    assert!(s.feed_input("en\r").is_empty());
    assert!(s.feed_output("en\r\nPassword: ").is_empty());
    assert!(s.feed_input("wrong-en\r").is_empty());
    assert!(s.feed_output("\r\nBad Password...\r\nPlease retry\r\nPassword: ").is_empty());

    assert!(s.feed_input("right-en\r").is_empty());
    let a = s.feed_output("\r\nConfig# ");
    assert_eq!(a.len(), 1);
    match &a[0] {
        Action::Save(saved) => {
            assert_eq!(saved.enable_password, Some(Secret::new("right-en")));
        }
        other => panic!("expected Save, got {other:?}"),
    }
}

#[test]
fn port_26_linux_login_and_dollar_or_hash_prompts() {
    // Non-root Linux shell ending in $
    let mut s = LoginSession::new(Some("00:11:22:AA:BB:CC"), 26, None);
    assert!(s.feed_output("buildroot login: ").is_empty());
    assert!(s.feed_input("operator\r").is_empty());
    assert!(s.feed_output("operator\r\nPassword: ").is_empty());
    assert!(s.feed_input("linuxpw\r").is_empty());
    // Banner line with $ must not falsely trigger login success before the real prompt
    assert!(s.feed_output("\r\nWelcome! Price: $100\r\n").is_empty());
    let a = s.feed_output("operator@onu:~$ ");
    assert_eq!(a.len(), 1);
    match &a[0] {
        Action::Save(r) => {
            assert_eq!(r.port, 26);
            assert_eq!(r.username, "operator");
            assert_eq!(r.password, Secret::new("linuxpw"));
        }
        other => panic!("expected Save, got {other:?}"),
    }

    // Bracketed BusyBox/Linux root prompt "[root@onu /]# "
    let mut s2 = LoginSession::new(Some("00:11:22:AA:BB:CC"), 26, None);
    let _ = s2.feed_output("onu-26 login: ");
    let _ = s2.feed_input("root\r");
    let _ = s2.feed_output("root\r\nPassword: ");
    let _ = s2.feed_input("rootpw\r");
    let a2 = s2.feed_output("\r\n[root@onu /]# ");
    assert!(matches!(a2.as_slice(), [Action::Save(r)] if r.username == "root" && r.password == Secret::new("rootpw")));

    // Path-style BusyBox prompt "/ # "
    let mut s3 = LoginSession::new(Some("00:11:22:AA:BB:CC"), 26, None);
    let _ = s3.feed_output("openwrt login: ");
    let _ = s3.feed_input("root\r");
    let _ = s3.feed_output("root\r\nPassword: ");
    let _ = s3.feed_input("pw3\r");
    let a3 = s3.feed_output("\r\n/ # ");
    assert!(matches!(a3.as_slice(), [Action::Save(r)] if r.password == Secret::new("pw3")));
}
