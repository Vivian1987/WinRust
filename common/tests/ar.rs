//! Verify Arabic locale handling with an isolated language file, never the user's settings.
use std::{env, fs, process::Command};
use winrust_common::{Lang, lang, reload_lang, shortcuts::Action, tables};

#[test]
fn arabic_language_switch() {
    let root = env::temp_dir().join(format!("winrust-ar-{}", std::process::id()));
    fs::create_dir_all(root.join("WinRust")).unwrap();
    let status = Command::new(env::current_exe().unwrap())
        .args(["--ignored", "--exact", "isolated_arabic_switch"])
        .env("ProgramData", &root)
        .env("WINRUST_TEST_ROOT", &root)
        .status().unwrap();
    fs::remove_dir_all(&root).unwrap();
    assert!(status.success());
}

#[test]
#[ignore = "run in an isolated language environment from the parent test"]
fn isolated_arabic_switch() {
    let root = std::path::PathBuf::from(env::var_os("WINRUST_TEST_ROOT").unwrap());
    for tag in ["ar", "ar-SA", "ar_EG", "\u{feff}ar\r\n"] {
        fs::write(root.join("WinRust/lang.txt"), tag).unwrap();
        reload_lang();
        assert_eq!(lang(), Lang::Ar);
        assert_eq!(Action::SearchOpen.label(), "فتح البحث");
        assert_eq!(Action::SearchOpen.id(), "search.open");
        assert_eq!(tables::start_name("WinRust Notepad"), "مفكرة WinRust");
        assert_eq!(tables::start_name("My Notepad"), "My Notepad");
        assert_eq!(tables::extra("File search", "File search"), "البحث عن الملفات");
    }
    fs::write(root.join("WinRust/lang.txt"), "en").unwrap();
    reload_lang();
    assert_eq!(lang(), Lang::En);
    assert_eq!(Action::SearchOpen.label(), "Open search");
    assert_eq!(Action::SearchOpen.id(), "search.open");
}
