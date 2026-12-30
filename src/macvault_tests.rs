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
    start_auto_login(s);
    let has_enable = s
        .base
        .as_ref()
        .is_some_and(|r| r.enable_password.is_some());
    let a = s.feed_output("\r\nUser> ");
    if has_enable {
        assert_eq!(a, vec![send("enable")]);
        assert_eq!(
            s.feed_output("enable\r\nPassword: "),
            vec![send("level-two")]
        );
        assert!(s.feed_output("\r\nConfig# ").is_empty());
        assert!(s.feed_output("\r\nUser> ").is_empty());
    } else {
        assert!(a.is_empty());
    }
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
        assert_eq!(
            a,
            vec![send("gpon"), send("level-one"), send("enable")],
            "split {split}"
        );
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
fn manual_enable_after_automatic_login_still_works() {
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
    assert_eq!(s.feed_output("\r\nUser> "), vec![send("enable")]);

    // Automatic enable, device prompts Password, auto-fill sends old-en
    let a = s.feed_output("enable\r\nPassword: ");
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

// ---- Real ONU flow reported on 2026-12-30 (banner, '*' password echo, pasted login) ----

const ONU_MAC: &str = "A2:00:00:00:00:01";
const ONU_BANNER: &str = "\r\n------acl IP:192.168.1.2 --------\r\n\r\nLogin: ";
const ONU_RESP: &str = "gpon\r\nPassword: ********\r\n\r\nUser> enable\r\nPassword: ";
const ONU_TAIL: &str = "********\r\n\r\nConfig# \r\nConfig# \r\nConfig# ";

fn onu() -> LoginSession {
    LoginSession::new(Some(ONU_MAC), 23, None)
}

fn saves(actions: &[Action]) -> Vec<&Record> {
    actions.iter().filter_map(|a| if let Action::Save(r) = a { Some(r) } else { None }).collect()
}

fn assert_both_levels(actions: &[Action], s: &LoginSession) {
    let w = saves(actions);
    assert_eq!(w.len(), 2, "{actions:?} / {}", s.status_text());
    assert_eq!(w[0].mac, ONU_MAC);
    assert_eq!(w[0].username, "gpon");
    assert_eq!(w[0].password.expose(), "pw1");
    assert_eq!(w[1].enable_password.as_ref().unwrap().expose(), "pw2");
    assert!(s.is_active(), "{}", s.status_text());
}

#[test]
fn onu_real_log_typed_saves_both_passwords() {
    let mut s = onu();
    let mut a = s.feed_output(ONU_BANNER);
    a.extend(s.feed_input("gpon\r"));
    a.extend(s.feed_output("gpon\r\nPassword: "));
    a.extend(s.feed_input("pw1\r"));
    a.extend(s.feed_output("********\r\n\r\nUser> "));
    a.extend(s.feed_input("enable\r"));
    a.extend(s.feed_output("enable\r\nPassword: "));
    a.extend(s.feed_input("pw2\r"));
    a.extend(s.feed_output(ONU_TAIL));
    assert_both_levels(&a, &s);
}

#[test]
fn onu_real_log_pasted_three_lines_then_enable_password() {
    let mut s = onu();
    let mut a = s.feed_output(ONU_BANNER);
    a.extend(s.feed_input("gpon\rpw1\renable\r"));
    a.extend(s.feed_output(ONU_RESP));
    a.extend(s.feed_input("pw2\r"));
    a.extend(s.feed_output(ONU_TAIL));
    assert_both_levels(&a, &s);
}

#[test]
fn onu_real_log_all_four_lines_pasted_at_once() {
    for paste in ["gpon\rpw1\renable\rpw2\r", "gpon\r\npw1\r\nenable\r\npw2\r\n", "gpon\npw1\nenable\npw2\n"] {
        let mut s = onu();
        let mut a = s.feed_output(ONU_BANNER);
        a.extend(s.feed_input(paste));
        a.extend(s.feed_output(&format!("{ONU_RESP}{ONU_TAIL}")));
        assert_both_levels(&a, &s);
    }
}

#[test]
fn onu_real_log_whole_output_in_one_chunk_after_paste() {
    let mut s = onu();
    let mut a = s.feed_input("gpon\rpw1\renable\rpw2\r");
    a.extend(s.feed_output(&format!("{ONU_BANNER}{ONU_RESP}{ONU_TAIL}")));
    assert_both_levels(&a, &s);
}

#[test]
fn onu_real_log_every_output_split_with_paste_before_prompts() {
    // Input pasted right after the banner: every split of the remaining output must save.
    let rest = format!("{ONU_RESP}{ONU_TAIL}");
    for split in 0..=rest.len() {
        if !rest.is_char_boundary(split) {
            continue;
        }
        let mut s = onu();
        let mut a = s.feed_output(ONU_BANNER);
        a.extend(s.feed_input("gpon\rpw1\renable\rpw2\r"));
        a.extend(s.feed_output(&rest[..split]));
        a.extend(s.feed_output(&rest[split..]));
        assert_eq!(saves(&a).len(), 2, "split {split}: {a:?} / {}", s.status_text());
    }
}

#[test]
fn onu_real_log_character_by_character_output() {
    let mut s = onu();
    let mut a = Vec::new();
    for c in ONU_BANNER.chars() {
        a.extend(s.feed_output(&c.to_string()));
    }
    for c in "gpon\rpw1\renable\r".chars() {
        a.extend(s.feed_input(&c.to_string()));
    }
    for c in ONU_RESP.chars() {
        a.extend(s.feed_output(&c.to_string()));
    }
    a.extend(s.feed_input("pw2\r"));
    for c in ONU_TAIL.chars() {
        a.extend(s.feed_output(&c.to_string()));
    }
    assert_both_levels(&a, &s);
}

#[test]
fn onu_real_log_line_endings_nul_ansi_and_spaces() {
    let variants = [
        ("crlf", ONU_BANNER.to_string(), ONU_RESP.to_string(), ONU_TAIL.to_string()),
        ("crnul", ONU_BANNER.replace("\r\n", "\r\0"), ONU_RESP.replace("\r\n", "\r\0"), ONU_TAIL.replace("\r\n", "\r\0")),
        ("lf", ONU_BANNER.replace("\r\n", "\n"), ONU_RESP.replace("\r\n", "\n"), ONU_TAIL.replace("\r\n", "\n")),
        ("cr", ONU_BANNER.replace("\r\n", "\r"), ONU_RESP.replace("\r\n", "\r"), ONU_TAIL.replace("\r\n", "\r")),
        (
            "ansi",
            format!("\x1b[2J\x1b[H\x1b[1;32m{ONU_BANNER}\x1b[0m"),
            format!("\x1b[0m{ONU_RESP}"),
            ONU_TAIL.to_string(),
        ),
        (
            "trailing spaces",
            ONU_BANNER.to_string(),
            "gpon   \r\nPassword: ********   \r\n\r\nUser> enable  \r\nPassword: ".to_string(),
            ONU_TAIL.to_string(),
        ),
        (
            "no echo of enable",
            ONU_BANNER.to_string(),
            "gpon\r\nPassword: ********\r\n\r\nUser> \r\nPassword: ".to_string(),
            ONU_TAIL.to_string(),
        ),
    ];
    for (name, banner, resp, tail) in variants {
        let mut s = onu();
        let mut a = s.feed_output(&banner);
        a.extend(s.feed_input("gpon\rpw1\renable\r"));
        a.extend(s.feed_output(&resp));
        a.extend(s.feed_input("pw2\r"));
        a.extend(s.feed_output(&tail));
        assert_eq!(saves(&a).len(), 2, "{name}: {a:?} / {}", s.status_text());
        assert_both_levels(&a, &s);
    }
}

#[test]
fn onu_real_log_late_arp_replay_through_startup_buffer() {
    // ARP result arrives after the banner, before the user pastes.
    let mut buf = StartupBuffer::new();
    buf.feed_output(ONU_BANNER);
    let mut s = onu();
    let mut a = buf.finish(&mut s);
    a.extend(s.feed_input("gpon\rpw1\renable\r"));
    a.extend(s.feed_output(ONU_RESP));
    a.extend(s.feed_input("pw2\r"));
    a.extend(s.feed_output(ONU_TAIL));
    assert_both_levels(&a, &s);

    // ARP result arrives after the whole login finished.
    let mut buf = StartupBuffer::new();
    buf.feed_output(ONU_BANNER);
    buf.feed_input("gpon\rpw1\renable\r");
    buf.feed_output(ONU_RESP);
    buf.feed_input("pw2\r");
    buf.feed_output(ONU_TAIL);
    let mut s = onu();
    let a = buf.finish(&mut s);
    assert_both_levels(&a, &s);
}

#[test]
fn onu_status_text_explains_why_nothing_was_captured() {
    let s = LoginSession::new(None, 23, None);
    assert!(s.status_text().contains("MAC"), "{}", s.status_text());

    let mut s = onu();
    s.feed_output(ONU_BANNER);
    s.feed_input("gpon\r");
    s.feed_output("gpon\r\nPassword: ");
    assert!(s.status_text().starts_with("记录中"), "{}", s.status_text());
    s.feed_input("\x03");
    assert!(!s.is_active());
    assert!(s.status_text().contains("Ctrl+C"), "{}", s.status_text());

    let mut s = onu();
    s.feed_output("\r\nWelcome\r\nUser> ");
    assert!(!s.is_active());
    assert!(s.status_text().contains("命令行"), "{}", s.status_text());

    let mut s = onu();
    let mut a = s.feed_output(ONU_BANNER);
    a.extend(s.feed_input("gpon\rpw1\r"));
    a.extend(s.feed_output("gpon\r\nPassword: ********\r\n\r\nUser> "));
    assert_eq!(saves(&a).len(), 1);
    assert!(s.status_text().contains("已保存登录密码"), "{}", s.status_text());
}

#[test]
fn on_link_interface_uses_the_adapter_of_the_local_address() {
    // WLAN 2 = 192.168.1.124 (index 12), Ethernet = 192.168.1.2 (index 7), same /24.
    let addrs = [
        LocalAddress { addr: "192.168.1.124".parse().unwrap(), prefix_len: 24, if_index: 12 },
        LocalAddress { addr: "192.168.1.2".parse().unwrap(), prefix_len: 24, if_index: 7 },
    ];
    let onu: Ipv4Addr = "192.168.1.1".parse().unwrap();
    assert_eq!(on_link_interface("192.168.1.2".parse().unwrap(), onu, &addrs), Ok(7));
    assert_eq!(on_link_interface("192.168.1.124".parse().unwrap(), onu, &addrs), Ok(12));
    // Peer 192.168.1.2 as seen from local 192.168.1.124 is still on WLAN's subnet.
    assert_eq!(
        on_link_interface("192.168.1.124".parse().unwrap(), "192.168.1.2".parse().unwrap(), &addrs),
        Ok(12)
    );
    assert_eq!(
        on_link_interface("192.168.1.2".parse().unwrap(), "10.0.0.1".parse().unwrap(), &addrs),
        Err(MacLookupFailure::NotOnLink)
    );
    assert_eq!(
        on_link_interface("192.168.1.3".parse().unwrap(), onu, &addrs),
        Err(MacLookupFailure::LocalAddressNotFound)
    );
}

// ---- Import / export ----

fn vault_with(records: &[(&str, u16, &str, &str, Option<&str>, Option<&str>)]) -> Vault {
    let mut v = Vault::new();
    for (mac, port, user, pw, en, note) in records {
        let mut r = Record::new(mac, *port, *user, *pw).unwrap();
        r.enable_password = en.map(Secret::new);
        r.note = note.map(str::to_string);
        v.upsert(r).unwrap();
    }
    v
}

#[test]
fn csv_export_has_bom_crlf_and_quotes_special_fields() {
    let v = vault_with(&[
        (ONU_MAC, 23, "gpon", "p,w\"1", Some("en2"), Some("站点, 示例")),
        (MAC2, 26, "root", " lead", None, None),
    ]);
    let csv = v.export_csv();
    assert!(csv.starts_with("\u{feff}mac,port,username,password,enablePassword,note,autoLogin,autoEnable\r\n"));
    assert!(csv.contains("A2:00:00:00:00:01,23,gpon,\"p,w\"\"1\",en2,\"站点, 示例\",true,true\r\n"), "{csv}");
    assert!(csv.contains("\" lead\""), "{csv}");
    let mut back = Vault::new();
    let rep = back.import_csv(&csv).unwrap();
    assert_eq!((rep.added, rep.updated, rep.skipped), (2, 0, 0), "{rep:?}");
    let r = back.get(ONU_MAC, 23).unwrap();
    assert_eq!(r.password.expose(), "p,w\"1");
    assert_eq!(r.note.as_deref(), Some("站点, 示例"));
    assert_eq!(back.get(MAC2, 26).unwrap().password.expose(), " lead");
}

#[test]
fn csv_import_tolerates_lf_missing_bom_aliases_and_reports_rows() {
    let mut v = vault_with(&[(ONU_MAC, 23, "gpon", "old", None, None)]);
    let csv = "MAC Address,端口,用户名,Password,二级密码,备注\n\
               a2-00-00-00-00-01,23,gpon,new,,ONU-1\n\
               00:11:22:AA:BB:DD,26,root,r1,r2,\n\
               bad-mac,23,x,y,,\n\
               00:11:22:AA:BB:EE,23,,y,,\n\
               00:11:22:AA:BB:EF,abc,x,y,,\n\
               00:11:22:AA:BB:CC,23,gpon,\"multi\nline\",,\n";
    let rep = v.import_auto(csv).unwrap();
    assert_eq!((rep.added, rep.updated, rep.unchanged, rep.skipped), (1, 1, 0, 4), "{rep:?}");
    assert_eq!(rep.issues.len(), 4);
    assert!(rep.issues[0].reason.contains("MAC"), "{rep:?}");
    let r = v.get(ONU_MAC, 23).unwrap();
    assert_eq!(r.password.expose(), "new");
    assert_eq!(r.note.as_deref(), Some("ONU-1"));
    let r = v.get(MAC2, 26).unwrap();
    assert_eq!(r.enable_password.as_ref().unwrap().expose(), "r2");

    // Importing the same file again changes nothing.
    let rep = v.import_csv(csv).unwrap();
    assert_eq!((rep.added, rep.updated, rep.unchanged), (0, 0, 2), "{rep:?}");
}

#[test]
fn csv_import_rejects_missing_columns_and_unclosed_quotes() {
    let mut v = Vault::new();
    assert!(v.import_csv("mac,port,username\n").unwrap_err().contains("password"));
    assert!(v.import_csv("mac,port,username,password\nAA,23,a,\"b\n").is_err());
    assert!(v.is_empty());
}

#[test]
fn json_export_round_trip_and_merge() {
    let v = vault_with(&[
        (ONU_MAC, 23, "gpon", "pw1", Some("pw2"), Some("note")),
        (MAC2, 26, "root", "r", None, None),
    ]);
    let json = v.export_json();
    assert!(json.contains("\"format\": \"omnicrt-onu-passwords\""));
    assert!(json.contains("\"password\": \"pw1\""));
    let mut back = vault_with(&[(ONU_MAC, 23, "gpon", "different", None, None)]);
    let rep = back.import_auto(&format!("\u{feff}{json}")).unwrap();
    assert_eq!((rep.added, rep.updated), (1, 1), "{rep:?}");
    let r = back.get(ONU_MAC, 23).unwrap();
    assert_eq!(r.password.expose(), "pw1");
    assert_eq!(r.enable_password.as_ref().unwrap().expose(), "pw2");

    // Bare array with aliases.
    let mut bare = Vault::new();
    let rep = bare
        .import_json(&format!("[{{\"mac\":\"{MAC2}\",\"username\":\"root\",\"password\":\"x\",\"enable_password\":\"y\"}}]"))
        .unwrap();
    assert_eq!(rep.added, 1, "{rep:?}");
    assert_eq!(bare.get(MAC2, 23).unwrap().enable_password.as_ref().unwrap().expose(), "y");
}

#[test]
fn json_import_refuses_the_encrypted_store_and_skips_bad_records() {
    let v = vault_with(&[(ONU_MAC, 23, "gpon", "pw1", None, None)]);
    let encrypted = v.to_json(&cipher()).unwrap();
    let mut target = Vault::new();
    assert!(target.import_json(&encrypted).unwrap_err().contains("加密"));
    let rep = target
        .import_json(&format!(
            "{{\"format\":\"omnicrt-onu-passwords\",\"version\":1,\"records\":[{{\"mac\":\"{MAC}\",\"port\":23,\"username\":\"a\",\"password\":\"b\"}},{{\"mac\":\"zz\",\"port\":23,\"username\":\"a\",\"password\":\"b\"}},42]}}"
        ))
        .unwrap();
    assert_eq!((rep.added, rep.skipped), (1, 2), "{rep:?}");
}

#[test]
fn import_bytes_utf8_gbk_and_utf16()
{
    use crate::macvault::decode_import_bytes;
    let csv = "mac,port,username,password,note\r\n00:11:22:33:44:55,23,admin,pw,示例站点\r\n";
    assert_eq!(decode_import_bytes(csv.as_bytes()).unwrap(), csv);
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend(csv.as_bytes());
    assert_eq!(decode_import_bytes(&bom).unwrap(), csv);
    let (gbk, _, err) = encoding_rs::GBK.encode(csv);
    assert!(!err);
    assert_eq!(decode_import_bytes(&gbk).unwrap(), csv);
    let mut u16le = vec![0xFF, 0xFE];
    for u in csv.encode_utf16() {
        u16le.extend(u.to_le_bytes());
    }
    assert_eq!(decode_import_bytes(&u16le).unwrap(), csv);
    assert!(decode_import_bytes(&[0x81]).is_err());
}


fn start_auto_login(s: &mut LoginSession) {
    assert_eq!(s.feed_output("Login: "), vec![send("gpon")]);
    assert_eq!(s.feed_output("\r\nPassword: "), vec![send("level-one")]);
}

#[test]
fn automatic_login_sends_enable_and_fills_enable_password() {
    let mut s = known();
    start_auto_login(&mut s);
    assert_eq!(s.feed_output("****\r\n\r\nUser> "), vec![send("enable")]);
    assert_eq!(s.state, State::EnableWait);
    assert!(s.feed_output("enable\r\n").is_empty());
    assert_eq!(s.state, State::EnableWait);
    assert_eq!(s.feed_output("Password: "), vec![send("level-two")]);
    assert!(s.feed_output("****\r\n\r\nConfig# ").is_empty());
    assert_eq!(s.state, State::Shell);
}

#[test]
fn automatic_enable_handles_every_byte_including_duplicate_prompts() {
    let output = b"------acl IP:192.168.1.2 --------\r\nLogin: ";
    let rest = b"****\r\n\r\nUser> \r\nUser> enable\r\nUser> \r\nPassword: ****\r\n\r\nConfig# ";
    let mut s = known();
    let mut actions = Vec::new();
    for b in output {
        actions.extend(s.feed_output(std::str::from_utf8(std::slice::from_ref(b)).unwrap()));
    }
    assert_eq!(actions, vec![send("gpon")]);
    actions = Vec::new();
    for b in b"gpon\r\nPassword: " {
        actions.extend(s.feed_output(std::str::from_utf8(std::slice::from_ref(b)).unwrap()));
    }
    assert_eq!(actions, vec![send("level-one")]);
    actions.clear();
    for b in rest {
        actions.extend(s.feed_output(std::str::from_utf8(std::slice::from_ref(b)).unwrap()));
    }
    assert_eq!(actions, vec![send("enable"), send("level-two")]);
    assert_eq!(s.state, State::Shell);
}

#[test]
fn duplicate_shell_prompt_never_repeats_automatic_enable() {
    let mut s = known();
    start_auto_login(&mut s);
    assert_eq!(s.feed_output("\r\nUser>"), vec![send("enable")]);
    for chunk in ["\r", "\nUser", ">", " ", "\rUser> ", "\r\n"] {
        assert!(s.feed_output(chunk).is_empty());
    }
    assert_eq!(s.feed_output("Password: "), vec![send("level-two")]);
    assert!(s.feed_output("\r\nConfig# ").is_empty());
    assert!(s.feed_output("\r\nUser> ").is_empty());

    s.reconnect(Some(MAC), 23, Some(rec()));
    start_auto_login(&mut s);
    assert_eq!(s.feed_output("\r\nUser> "), vec![send("enable")]);
}

#[test]
fn automatic_enable_is_skipped_without_saved_password_or_on_privileged_prompt() {
    let mut r = rec();
    r.enable_password = None;
    let mut s = LoginSession::new(Some(MAC), 23, Some(r));
    start_auto_login(&mut s);
    assert!(s.feed_output("\r\nUser> ").is_empty());
    assert_eq!(s.state, State::Shell);

    for prompt in ["Config# ", "operator@onu:~$ "] {
        let mut s = known();
        start_auto_login(&mut s);
        assert!(s.feed_output(&format!("\r\n{prompt}")).is_empty(), "{prompt}");
        assert_eq!(s.state, State::Shell);
        assert!(s.feed_output("\r\nUser> ").is_empty());
    }
}

#[test]
fn automatic_enable_does_not_interfere_with_manual_or_pending_input() {
    let mut s = known();
    s.feed_input("gpon\rlevel-one\r");
    assert!(s.feed_output("Login: \r\nPassword: \r\nUser> ").is_empty());
    assert_eq!(s.state, State::Shell);

    let mut s = known();
    start_auto_login(&mut s);
    assert!(s.feed_input("sh").is_empty());
    assert!(s.feed_output("\r\nUser> ").is_empty());
    assert_eq!(s.state, State::Shell);

    let mut s = known();
    start_auto_login(&mut s);
    assert!(s.feed_input("\x1b").is_empty());
    assert!(s.feed_output("\r\nUser> ").is_empty());

    let mut s = known();
    start_auto_login(&mut s);
    assert!(s.feed_input("enable\rlevel-two\r").is_empty());
    assert!(s
        .feed_output("\r\nUser> enable\r\nPassword: ****\r\nConfig# ")
        .is_empty());
    assert_eq!(s.state, State::Shell);

    let mut s = known();
    start_auto_login(&mut s);
    assert!(s.feed_input("show run\r").is_empty());
    assert!(s.feed_output("\r\nUser> ").is_empty());
    assert_eq!(s.state, State::CommandResult);

    let mut s = known();
    start_auto_login(&mut s);
    s.suppress_auto = true;
    assert!(s.feed_output("\r\nUser> ").is_empty());
    assert_eq!(s.state, State::Shell);

    let mut s = known();
    start_auto_login(&mut s);
    s.sync_record({
        let mut r = rec();
        r.enable_password = None;
        Some(r)
    });
    assert!(s.feed_output("\r\nUser> ").is_empty());
}

#[test]
fn failed_automatic_login_does_not_enable_after_manual_retry() {
    let mut s = known();
    start_auto_login(&mut s);
    let a = s.feed_output("\r\nLogin incorrect\r\nLogin: ");
    assert!(!a.iter().any(|x| matches!(x, Action::Send(_))));
    s.feed_input("gpon\r");
    s.feed_output("gpon\r\nPassword: ");
    s.feed_input("level-one\r");
    assert!(s.feed_output("\r\nUser> ").is_empty());
    assert!(s.feed_input("en\r").is_empty());
    assert_eq!(s.feed_output("en\r\nPassword: "), vec![send("level-two")]);
}

#[test]
fn failed_automatic_enable_does_not_retry_and_captures_manual_update() {
    for failure in [
        "\r\nBad Password...\r\nUser> ",
        "\r\nUser> ",
        "\r\nPassword: ",
    ] {
        let mut s = known();
        start_auto_login(&mut s);
        assert_eq!(s.feed_output("\r\nUser> "), vec![send("enable")]);
        assert_eq!(
            s.feed_output("enable\r\nPassword: "),
            vec![send("level-two")]
        );
        let a = s.feed_output(failure);
        assert!(!a.iter().any(|x| matches!(x, Action::Send(_))), "{a:?}");

        if s.state != State::EnablePassword {
            s.feed_input("en\r");
            assert!(s.feed_output("en\r\nPassword: ").is_empty());
        }
        s.feed_input("new-two\r");
        let a = s.feed_output("\r\nConfig# ");
        match a.as_slice() {
            [Action::AskUpdate { new, .. }] => {
                assert_eq!(new.enable_password.as_ref().unwrap().expose(), "new-two");
            }
            other => panic!("expected update request, got {other:?}"),
        }
    }
}

#[test]
fn user_command_after_automatic_enable_returned_to_shell_is_manual() {
    let mut s = known();
    start_auto_login(&mut s);
    assert_eq!(s.feed_output("\r\nUser> "), vec![send("enable")]);
    assert!(s.feed_output("enable\r\nUser> ").is_empty());
    assert!(s.feed_input("passwd\r").is_empty());
    assert!(s.feed_output("passwd\r\nPassword: ").is_empty());
}


fn port26_record() -> Record {
    let mut r = Record::new(MAC, 26, "root", "root-test-pw").unwrap();
    r.enable_password = Some("unused-enable".into());
    r
}

fn feed_ascii_bytes(s: &mut LoginSession, text: &str, split: bool) -> Vec<Action> {
    if !split {
        return s.feed_output(text);
    }
    let mut out = Vec::new();
    for b in text.as_bytes() {
        out.extend(s.feed_output(std::str::from_utf8(std::slice::from_ref(b)).unwrap()));
    }
    out
}

#[test]
fn port_26_bare_root_prompt_saves_manual_login() {
    for split in [false, true] {
        let mut s = LoginSession::new(Some(MAC), 26, None);
        assert!(feed_ascii_bytes(&mut s, "Login:", split).is_empty());
        assert!(s.feed_input("root\r").is_empty());
        assert!(feed_ascii_bytes(&mut s, "root\r\nPassword: ", split).is_empty());
        assert!(s.feed_input("root-test-pw\r").is_empty());
        assert!(feed_ascii_bytes(&mut s, "\r\nnot ssh\r\n", split).is_empty());
        assert_eq!(s.state, State::VerifyLogin);

        let a = feed_ascii_bytes(&mut s, "#", split);
        let r = saved(&a);
        assert_eq!(r.port, 26);
        assert_eq!(r.username, "root");
        assert_eq!(r.password, Secret::new("root-test-pw"));
        assert_eq!(s.state, State::Shell);

        assert!(feed_ascii_bytes(&mut s, "\r\n#\r\n#", split).is_empty());
        assert!(s.feed_input("cd /var/\r").is_empty());
        assert!(feed_ascii_bytes(&mut s, "cd /var/\r\n#", split).is_empty());
        assert_eq!(s.state, State::Shell);
        assert!(feed_ascii_bytes(
            &mut s,
            "\r#cd /fhc\x1b[Jo\r#cd /fhconf/\x1b[J\r\n#",
            split
        )
        .is_empty());
        assert_eq!(s.state, State::Shell);
    }
}

#[test]
fn port_26_real_sequence_accepts_every_output_split() {
    let full = "Login:root\r\nPassword: \r\nnot ssh\r\n#\r\n#\r\n#";
    for split in 0..=full.len() {
        let mut s = LoginSession::new(Some(MAC), 26, None);
        s.feed_input("root\rroot-test-pw\r");
        let mut a = s.feed_output(&full[..split]);
        a.extend(s.feed_output(&full[split..]));
        assert_eq!(saved(&a).password.expose(), "root-test-pw", "split {split}");
        assert_eq!(s.state, State::Shell, "split {split}");
    }

    // The whole response can contain a terminated prompt and an echoed command.
    let mut s = LoginSession::new(Some(MAC), 26, Some(port26_record()));
    assert_eq!(s.feed_output("Login:"), vec![send("root")]);
    assert_eq!(
        s.feed_output("root\r\nPassword: "),
        vec![send("root-test-pw")]
    );
    assert!(s.feed_output("\r\nnot ssh\r\n#\r\n#\r\n#").is_empty());
    assert_eq!(s.state, State::Shell);
}

#[test]
fn port_26_bare_prompts_support_automatic_login_without_enable() {
    for split in [false, true] {
        for login in ["Login:", "(none) login: "] {
            for prompt in ["#\r\n#\r\n#", "#", "$", "# ", "$ ", "#\r\0"] {
                let mut s = LoginSession::new(Some(MAC), 26, Some(port26_record()));
                assert_eq!(feed_ascii_bytes(&mut s, login, split), vec![send("root")]);
                assert_eq!(
                    feed_ascii_bytes(&mut s, "root\r\nPassword: ", split),
                    vec![send("root-test-pw")]
                );
                let a = feed_ascii_bytes(
                    &mut s,
                    &format!("\r\nnot ssh\r\n{prompt}"),
                    split,
                );
                assert!(a.is_empty(), "{a:?}");
                assert_eq!(s.state, State::Shell, "{prompt:?}");
            }
        }
    }
}

#[test]
fn port_26_pasted_credentials_with_extra_enters_are_saved() {
    for split in [false, true] {
        for login in ["Login:", "(none) login: "] {
            for paste in [
                "root\rroot-test-pw\r",
                "root\rroot-test-pw\r\r",
                "root\r\nroot-test-pw\r\n\r\n",
                "root\rroot-test-pw\rcd /var/\r",
            ] {
                for before_prompt in [false, true] {
                    let mut s = LoginSession::new(Some(MAC), 26, None);
                    let mut a = Vec::new();
                    if before_prompt {
                        a.extend(s.feed_input(paste));
                        a.extend(feed_ascii_bytes(&mut s, login, split));
                    } else {
                        a.extend(feed_ascii_bytes(&mut s, login, split));
                        a.extend(s.feed_input(paste));
                    }
                    let rest = if paste.ends_with("cd /var/\r") {
                        "root\r\nPassword: \r\nnot ssh\r\n#cd /var/\r\n#"
                    } else if paste.ends_with("\r\r") || paste.ends_with("\r\n\r\n") {
                        "root\r\nPassword: \r\nnot ssh\r\n#\r\n#\r\n#"
                    } else {
                        "root\r\nPassword: \r\nnot ssh\r\n#"
                    };
                    a.extend(feed_ascii_bytes(&mut s, rest, split));
                    let r = saved(&a);
                    assert_eq!(r.username, "root");
                    assert_eq!(r.password.expose(), "root-test-pw");
                    assert_eq!(r.port, 26);
                    assert_eq!(s.state, State::Shell, "{paste:?}");
                }
            }
        }
    }
}

#[test]
fn port_26_echoed_command_confirms_bare_prompt_before_newline() {
    let mut s = LoginSession::new(Some(MAC), 26, None);
    s.feed_output("Login:");
    s.feed_input("root\rroot-test-pw\rcd /var/");
    let a = s.feed_output("root\r\nPassword: \r\nnot ssh\r\n#cd /var/");
    assert_eq!(saved(&a).password.expose(), "root-test-pw");
    assert_eq!(s.state, State::Shell);
}

#[test]
fn port_26_startup_buffer_replays_manual_and_automatic_login() {
    for split in [false, true] {
        for login in ["Login:", "(none) login: "] {
            let output = |buf: &mut StartupBuffer, text: &str| {
                if split {
                    for c in text.chars() {
                        buf.feed_output(&c.to_string());
                    }
                } else {
                    buf.feed_output(text);
                }
            };

            // Typed login and pasted login, interleaved with device output.
            for pasted in [false, true] {
                let mut buf = StartupBuffer::new();
                output(&mut buf, login);
                if pasted {
                    buf.feed_input("root\rroot-test-pw\r\r");
                    output(&mut buf, "root\r\nPassword: ");
                } else {
                    buf.feed_input("root\r");
                    output(&mut buf, "root\r\nPassword: ");
                    buf.feed_input("root-test-pw\r");
                }
                output(&mut buf, "\r\nnot ssh\r\n#");
                if pasted {
                    output(&mut buf, "\r\n#");
                }
                let mut codec = crate::telnet::TelnetCodec::new("vt100", 80, 24);
                let decoded = codec.feed(&[crate::telnet::IAC, crate::telnet::NOP]);
                assert!(decoded.payload.is_empty());

                let mut s = LoginSession::new(Some(MAC), 26, None);
                let a = buf.finish(&mut s);
                assert_eq!(saved(&a).password.expose(), "root-test-pw");
                assert_eq!(a.len(), 1, "{a:?}");
                assert_eq!(s.state, State::Shell);
            }

            // Pasted input arriving before any device output.
            let mut early = StartupBuffer::new();
            early.feed_input("root\rroot-test-pw\r\r");
            output(&mut early, login);
            output(&mut early, "root\r\nPassword: \r\nnot ssh\r\n#\r\n#\r\n#");
            let mut s = LoginSession::new(Some(MAC), 26, None);
            let a = early.finish(&mut s);
            assert_eq!(saved(&a).password.expose(), "root-test-pw");

            // Only device output was buffered: automatic login starts on replay.
            let mut auto = StartupBuffer::new();
            output(&mut auto, login);
            let mut s = LoginSession::new(Some(MAC), 26, Some(port26_record()));
            assert_eq!(auto.finish(&mut s), vec![send("root")]);
            assert_eq!(
                feed_ascii_bytes(&mut s, "root\r\nPassword: ", split),
                vec![send("root-test-pw")]
            );
            assert!(feed_ascii_bytes(&mut s, "\r\nnot ssh\r\n#", split).is_empty());
            assert_eq!(s.state, State::Shell);
        }
    }
}

#[test]
fn port_26_failed_login_and_banner_separators_do_not_save() {
    for split in [false, true] {
        let mut s = LoginSession::new(Some(MAC), 26, None);
        feed_ascii_bytes(&mut s, "Login:", split);
        s.feed_input("root\r");
        feed_ascii_bytes(&mut s, "root\r\nPassword: ", split);
        s.feed_input("wrong\r");
        let banners = ["\r\n#####\r\n", "$$$$\r\n", "# comment\r\n"];
        // Separators and comments are ignored when their whole line is in one chunk.
        for banner in banners {
            assert!(s.feed_output(banner).is_empty());
            assert_eq!(s.state, State::VerifyLogin);
        }
        assert!(feed_ascii_bytes(&mut s, "Login incorrect\r\nLogin:", split).is_empty());
        assert_eq!(s.state, State::Username);

        let mut s = LoginSession::new(Some(MAC), 26, Some(port26_record()));
        feed_ascii_bytes(&mut s, "Login:\r\nPassword: ", split);
        let a = feed_ascii_bytes(&mut s, "\r\nLogin incorrect\r\nLogin:", split);
        assert!(matches!(a.as_slice(), [Action::Notify(_)]), "{a:?}");
        assert_eq!(s.state, State::Username);
    }
}

#[test]
fn record_auto_input_toggles_are_independent() {
    for auto_login in [false, true] {
        for auto_enable in [false, true] {
            let mut r = rec();
            r.auto_login = auto_login;
            r.auto_enable = auto_enable;
            let mut s = LoginSession::new(Some(MAC), 23, Some(r));
            if auto_login {
                start_auto_login(&mut s);
            } else {
                assert!(s.feed_output("Login: ").is_empty());
                s.feed_input("gpon\r");
                assert!(s.feed_output("gpon\r\nPassword: ").is_empty());
                s.feed_input("level-one\r");
            }
            let a = s.feed_output("\r\nUser> ");
            if auto_login && auto_enable {
                assert_eq!(a, vec![send("enable")]);
                assert_eq!(
                    s.feed_output("enable\r\nPassword: "),
                    vec![send("level-two")]
                );
            } else {
                assert!(a.is_empty());
                s.feed_input("en\r");
                let a = s.feed_output("en\r\nPassword: ");
                if auto_enable {
                    assert_eq!(a, vec![send("level-two")]);
                } else {
                    assert!(a.is_empty());
                    s.feed_input("level-two\r");
                }
            }
        }
    }
}

#[test]
fn disabled_auto_input_still_requests_updates_and_preserves_flags() {
    let mut r = rec();
    r.auto_login = false;
    r.auto_enable = false;
    let mut v = Vault::new();
    v.upsert(r.clone()).unwrap();
    let mut s = LoginSession::new(Some(MAC), 23, Some(r.clone()));
    s.feed_output("Login: ");
    s.feed_input("gpon\r");
    s.feed_output("gpon\r\nPassword: ");
    s.feed_input("changed-one\r");
    let a = s.feed_output("\r\nUser> ");
    let [Action::AskUpdate { old, new }] = a.as_slice() else {
        panic!("expected login update, got {a:?}");
    };
    assert!(!new.auto_login && !new.auto_enable);
    v.apply_update(old, new).unwrap();

    // Stale captured/proposed records must not overwrite current preferences.
    let mut stale_old = rec();
    stale_old.password = Secret::new("changed-one");
    let mut stale_new = stale_old.clone();
    stale_new.password = Secret::new("another-one");
    let updated = v.apply_update(&stale_old, &stale_new).unwrap();
    assert!(!updated.auto_login && !updated.auto_enable);

    let mut r = rec();
    r.enable_password = None;
    r.auto_login = false;
    r.auto_enable = false;
    let mut v = Vault::new();
    v.upsert(r.clone()).unwrap();
    let mut s = LoginSession::new(Some(MAC), 23, Some(r));
    s.feed_output("Login: ");
    s.feed_input("gpon\r");
    s.feed_output("gpon\r\nPassword: ");
    s.feed_input("level-one\r");
    s.feed_output("\r\nUser> ");
    s.feed_input("en\r");
    assert!(s.feed_output("en\r\nPassword: ").is_empty());
    s.feed_input("captured-two\r");
    let captured = saved(&s.feed_output("\r\nConfig# "));
    s.commit_save(&mut v, captured).unwrap();
    let stored = v.get(MAC, 23).unwrap();
    assert!(!stored.auto_login && !stored.auto_enable);
    assert_eq!(stored.enable_password, Some(Secret::new("captured-two")));

    let mut s = LoginSession::new(Some(MAC), 23, Some(stored.clone()));
    s.feed_output("Login: ");
    s.feed_input("gpon\r");
    s.feed_output("gpon\r\nPassword: ");
    s.feed_input("level-one\r");
    s.feed_output("\r\nUser> ");
    s.feed_input("en\r");
    assert!(s.feed_output("en\r\nPassword: ").is_empty());
    s.feed_input("changed-two\r");
    let a = s.feed_output("\r\nConfig# ");
    assert!(matches!(a.as_slice(), [Action::AskUpdate { new, .. }]
        if !new.auto_login && !new.auto_enable));
}

#[test]
fn live_record_toggle_changes_affect_subsequent_steps() {
    let mut s = known();
    assert_eq!(s.feed_output("Login: "), vec![send("gpon")]);
    let mut r = rec();
    r.auto_login = false;
    r.auto_enable = false;
    s.sync_record(Some(r.clone()));
    assert!(s.feed_output("\r\nPassword: ").is_empty());
    s.feed_input("level-one\r");
    assert!(s.feed_output("\r\nUser> ").is_empty());

    let mut s = known();
    start_auto_login(&mut s);
    assert_eq!(s.feed_output("\r\nUser> "), vec![send("enable")]);
    r.auto_login = true;
    s.sync_record(Some(r.clone()));
    assert!(s.feed_output("enable\r\nPassword: ").is_empty());

    let mut s = LoginSession::new(Some(MAC), 23, Some(r.clone()));
    start_auto_login(&mut s);
    assert!(s.feed_output("\r\nUser> ").is_empty());
    r.auto_enable = true;
    s.sync_record(Some(r));
    s.feed_input("en\r");
    assert_eq!(s.feed_output("en\r\nPassword: "), vec![send("level-two")]);
}

#[test]
fn auto_input_flags_persist_and_legacy_records_default_on() {
    let mut v = Vault::new();
    let mut r = rec();
    r.auto_login = false;
    r.auto_enable = false;
    v.upsert(r).unwrap();
    let json = v.to_json(&cipher()).unwrap();
    let mut doc: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(doc["records"][0]["autoLogin"], false);
    assert_eq!(doc["records"][0]["autoEnable"], false);
    assert_eq!(Vault::from_json(&json, &cipher()).unwrap().get(MAC, 23), v.get(MAC, 23));

    doc["records"][0].as_object_mut().unwrap().remove("autoLogin");
    doc["records"][0].as_object_mut().unwrap().remove("autoEnable");
    let legacy = Vault::from_json(&doc.to_string(), &cipher()).unwrap();
    let r = legacy.get(MAC, 23).unwrap();
    assert!(r.auto_login && r.auto_enable);
}

#[test]
fn auto_input_flags_round_trip_through_exports_and_legacy_imports() {
    let mut v = Vault::new();
    let mut r = rec();
    r.auto_login = false;
    r.auto_enable = true;
    v.upsert(r.clone()).unwrap();
    r.mac = MAC2.to_string();
    r.auto_login = true;
    r.auto_enable = false;
    v.upsert(r).unwrap();

    for text in [v.export_csv(), v.export_json()] {
        let mut imported = Vault::new();
        assert_eq!(imported.import_auto(&text).unwrap().added, 2);
        for mac in [MAC, MAC2] {
            assert_eq!(
                imported.get(mac, 23).map(|r| (r.auto_login, r.auto_enable)),
                v.get(mac, 23).map(|r| (r.auto_login, r.auto_enable))
            );
        }
        assert_eq!(imported.import_auto(&text).unwrap().unchanged, 2);
    }

    let mut changed = Vault::new();
    changed.upsert(rec()).unwrap();
    let report = changed.import_csv(&v.export_csv()).unwrap();
    assert_eq!(report.updated, 1);
    assert!(!changed.get(MAC, 23).unwrap().auto_login);

    let csv = format!(
        "mac,port,username,password\n{MAC},23,gpon,level-one\n{MAC2},26,root,root-test-pw\n"
    );
    let json = serde_json::json!([
        {"mac": MAC, "port": 23, "username": "gpon", "password": "level-one"},
        {"mac": MAC2, "port": 26, "username": "root", "password": "root-test-pw"}
    ])
    .to_string();
    for text in [csv, json] {
        let mut imported = v.clone();
        imported.import_auto(&text).unwrap();
        let existing = imported.get(MAC, 23).unwrap();
        assert!(!existing.auto_login && existing.auto_enable);
        let new = imported.get(MAC2, 26).unwrap();
        assert!(new.auto_login && new.auto_enable);
    }

    let mut imported = Vault::new();
    let report = imported
        .import_csv(&format!(
            "mac,port,username,password,autoLogin\n{MAC},23,gpon,level-one,maybe\n"
        ))
        .unwrap();
    assert_eq!(report.skipped, 1);
    let json = serde_json::json!([
        {"mac": MAC, "port": 23, "username": "gpon", "password": "level-one", "autoEnable": []}
    ]);
    assert_eq!(imported.import_json(&json.to_string()).unwrap().skipped, 1);
}

#[test]
fn glued_password_prompt_after_username_is_accepted() {
    let mut s = known();
    assert_eq!(s.feed_output("HG6143F3 login: "), vec![send("gpon")]);
    assert_eq!(
        s.feed_output("root
factorymode, root login!Password: "),
        vec![send("level-one")]
    );
    assert_eq!(s.diag_state(), "verify-login");
    // Split across chunks, full-width colon, and no trailing space.
    let mut s = known();
    assert_eq!(s.feed_output("Login: "), vec![send("gpon")]);
    assert!(s.feed_output("\r\nfactorymode, root login!Pass").is_empty());
    assert_eq!(s.feed_output("word："), vec![send("level-one")]);
}

#[test]
fn glued_change_password_prompts_are_not_treated_as_login_password() {
    for prompt in [
        "Please enter new Password: ",
        "Confirm Password: ",
        "Retype password: ",
        "Old password: ",
        "请再次输入新密码：",
    ] {
        let mut s = known();
        assert_eq!(s.feed_output("Login: "), vec![send("gpon")]);
        let actions = s.feed_output(prompt);
        assert!(
            !actions.iter().any(|a| matches!(a, Action::Send(_))),
            "{prompt}: {actions:?}"
        );
    }
    // Outside the password-wait states the glued form is ignored.
    let mut s = known();
    assert!(s.feed_output("factorymode, root login!Password: ").is_empty());
}

#[test]
fn glued_password_prompt_after_enable_fills_enable_password() {
    let mut s = known();
    start_auto_login(&mut s);
    assert_eq!(s.feed_output("
User> "), vec![send("enable")]);
    assert_eq!(
        s.feed_output("enable
factorymode, root login!Password: "),
        vec![send("level-two")]
    );
}

#[test]
fn diagnostics_record_kinds_without_secrets() {
    let mut s = known();
    let _ = s.feed_output("Login: ");
    let _ = s.feed_output("
Password: ");
    let events = s.take_diag();
    let text = format!("{events:?}");
    assert!(text.contains("AutoSent(\"username\")"), "{text}");
    assert!(text.contains("AutoSent(\"password\")"), "{text}");
    assert!(text.contains("kind: \"username\""), "{text}");
    assert!(text.contains("kind: \"password\""), "{text}");
    assert!(!text.contains("level-one"), "{text}");
    assert!(!text.contains("gpon"), "{text}");
}
