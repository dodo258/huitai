//! 会话台设置：手动加的账号放在 0.1.3 不读的 `accounts.json`（审计 v0.1.4 第 9 条）。

mod test_dir;

use std::fs;
use std::path::Path;

use huitai::core::{AccountSetting, Config, Vendor};
use test_dir::TestDir;

fn work() -> AccountSetting {
    AccountSetting {
        vendor: Vendor::Codex,
        name: "工作号".to_owned(),
        dir: "~/.codex-work".to_owned(),
    }
}

/// 0.1.3 存设置：读进它认得的字段，原样写回，不认得的（`accounts`）就丢了。
fn save_as_v013(path: &Path) {
    let mut v: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("accounts");
    v["trash_days"] = 9.into();
    fs::write(path, serde_json::to_string_pretty(&v).unwrap()).unwrap();
}

/// 新版存的账号，0.1.3 存一次设置后还在。
#[test]
fn accounts_survive_an_old_version_saving_settings() {
    let dir = TestDir::new("v013-save");
    let path = dir.join("config.json");
    let cfg = Config {
        accounts: vec![work()],
        ..Config::default()
    };
    cfg.save(&path).unwrap();
    save_as_v013(&path);
    let back = Config::load(&path).unwrap();
    assert_eq!(back.trash_days, 9);
    assert_eq!(back.accounts, [work()]);
}

/// 分文件之前的新版把账号写在 `config.json` 里：读的时候搬进 `accounts.json`，之后 0.1.3 存设置也不丢。
#[test]
fn accounts_in_config_json_are_moved_out() {
    let dir = TestDir::new("v013-migrate");
    let path = dir.join("config.json");
    fs::write(
        &path,
        r#"{"trash_days": 3, "accounts": [{"vendor": "codex", "name": "工作号", "dir": "~/.codex-work"}]}"#,
    )
    .unwrap();
    assert_eq!(Config::load(&path).unwrap().accounts, [work()]);
    assert!(dir.join("accounts.json").is_file());
    save_as_v013(&path);
    assert_eq!(Config::load(&path).unwrap().accounts, [work()]);
}

/// `accounts.json` 里以后的版本加的厂商解不了：别的账号照读，那条原样写回。
#[test]
fn unknown_vendor_accounts_are_kept() {
    let dir = TestDir::new("unknown-vendor");
    let path = dir.join("config.json");
    fs::write(
        dir.join("accounts.json"),
        r#"{"version": 1, "accounts": [
            {"vendor": "codex", "name": "工作号", "dir": "~/.codex-work"},
            {"vendor": "futurecli", "name": "新家", "dir": "~/.future"}
        ]}"#,
    )
    .unwrap();
    let cfg = Config::load(&path).unwrap();
    assert_eq!(cfg.accounts, [work()]);
    cfg.save(&path).unwrap();
    let text = fs::read_to_string(dir.join("accounts.json")).unwrap();
    assert!(text.contains("futurecli"), "{text}");
    assert_eq!(Config::load(&path).unwrap().accounts, [work()]);
}

/// 已经有 `accounts.json` 后又在 `config.json` 里手动加账号（设置页的提示就是这么说的）：照样认，并搬进 `accounts.json`。
#[test]
fn accounts_added_by_hand_in_config_json_are_merged() {
    let dir = TestDir::new("hand-added");
    let path = dir.join("config.json");
    Config {
        accounts: vec![work()],
        ..Config::default()
    }
    .save(&path)
    .unwrap();
    let extra = AccountSetting {
        vendor: Vendor::Claude,
        name: "备用".to_owned(),
        dir: "~/.claude-b".to_owned(),
    };
    let mut v: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    v["accounts"] = serde_json::json!([extra.clone()]);
    fs::write(&path, v.to_string()).unwrap();
    assert_eq!(
        Config::load(&path).unwrap().accounts,
        [work(), extra.clone()]
    );
    save_as_v013(&path);
    assert_eq!(Config::load(&path).unwrap().accounts, [work(), extra]);
}

/// 审计 v0.1.4 复核第 9 条：0.1.3 存设置丢了 `accounts` 以后连读两次（一次 `ai list` 就读两次），
/// 手动账号还在、`accounts.json` 里也还有。以前第一次读把设置快照推进到新值，第二次就当成用户删的清空了。
#[test]
fn accounts_survive_two_loads_after_an_old_version_dropped_them() {
    let dir = TestDir::new("v013-two-loads");
    let path = dir.join("config.json");
    fs::write(
        &path,
        r#"{"trash_days": 30, "accounts": [{"vendor": "codex", "name": "工作号", "dir": "~/.codex-work"}]}"#,
    )
    .unwrap();
    assert_eq!(Config::load(&path).unwrap().accounts, [work()]);
    save_as_v013(&path);
    for n in 1..=3 {
        let cfg = Config::load(&path).unwrap();
        assert_eq!((n, cfg.trash_days, cfg.accounts), (n, 9, vec![work()]));
    }
    let text = fs::read_to_string(dir.join("accounts.json")).unwrap();
    assert!(text.contains("codex-work"), "{text}");
}

/// 去掉「自动升级各家 CLI」以前存的设置：`config.json` 里带 `"auto_upgrade_clis": false`，`accounts.json` 的设置快照
/// 里也带它（和现在的设置对不上）。照常读，别的设置和手动账号都在；`accounts` 那一项在不在都一样。
/// 存回去后两个文件都不再有这个字段，再读账号还在。
#[test]
fn settings_saved_before_auto_upgrade_was_removed_still_load() {
    for with_key in [true, false] {
        let dir = TestDir::new("old-auto-upgrade");
        let path = dir.join("config.json");
        let accounts_key = if with_key { r#", "accounts": []"# } else { "" };
        let settings = r#"{"preferred_terminal": "kaku", "hotkey": "alt+space", "trash_days": 7,
            "show_background": false, "idle_reclaim_minutes": 45, "projects_root": "~/projects",
            "blink_waiting": true, "auto_ascii_input": true, "check_updates": true,
            "auto_upgrade_clis": false, "backup_all_claude": true, "back_key": "ctrl_q""#;
        fs::write(&path, format!("{settings}{accounts_key}}}")).unwrap();
        fs::write(
            dir.join("accounts.json"),
            format!(
                r#"{{"version": 1, "accounts": [{{"vendor": "codex", "name": "工作号", "dir": "~/.codex-work"}}],
                "from_config": [], "settings": {settings}}}}}"#
            ),
        )
        .unwrap();

        let cfg = Config::load(&path).unwrap();
        let want = |c: &Config| {
            (
                c.preferred_terminal.as_deref() == Some("kaku"),
                c.trash_days,
                c.idle_reclaim_minutes,
                c.backup_all_claude,
                c.back_key.label(),
                c.accounts.clone(),
            )
        };
        let expected = (true, 7, 45, true, Some("⌃Q"), vec![work()]);
        assert_eq!(want(&cfg), expected, "with_key={with_key}");

        cfg.save(&path).unwrap();
        for file in ["config.json", "accounts.json"] {
            let text = fs::read_to_string(dir.join(file)).unwrap();
            assert!(!text.contains("auto_upgrade_clis"), "{file}: {text}");
        }
        for _ in 0..2 {
            assert_eq!(want(&Config::load(&path).unwrap()), expected);
        }
    }
}
