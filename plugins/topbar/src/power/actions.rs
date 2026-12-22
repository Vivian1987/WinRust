use super::*;
fn power_off_marker() -> PathBuf {
    appdata_file("topbar-no-power.txt")
}

/// The buttons of the pill; none when switched off in the bar's settings (#208), and the pill takes no room then.
/// The Windows 7 style shows only the touch keyboard here: Restart and Shut down live in Start's shut-down button.
pub(crate) fn power_keys() -> Vec<i32> {
    if win7() {
        return if opt(Opt::Keyboard) != 0 { vec![KEYB] } else { Vec::new() };
    }
    static HIB: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    pill_keys(opt(Opt::Keyboard) != 0, power_shown(), *HIB.get_or_init(winrust_common::power::can_hibernate), opt(Opt::PowerOrder))
}

/// The pill's keys: `keyboard` adds the touch keyboard, `shown` the power buttons, `hibernate` the Hibernate button,
/// `order` the chosen power button order (see `OPTS`: 0 Restart, Hibernate, Shut down; 1 Restart, Shut down,
/// Hibernate; 2 Hibernate, Restart, Shut down; 3 Hibernate, Shut down, Restart; 4 Shut down, Hibernate, Restart;
/// 5 Shut down, Restart, Hibernate; unknown falls back to 0).
pub(super) fn pill_keys(keyboard: bool, shown: bool, hibernate: bool, order: u32) -> Vec<i32> {
    let mut keys = Vec::new();
    if keyboard {
        keys.push(KEYB);
    }
    if shown {
        let preset: [i32; 3] = match order {
            1 => [POW_R, POW_S, POW_H],
            2 => [POW_H, POW_R, POW_S],
            3 => [POW_H, POW_S, POW_R],
            4 => [POW_S, POW_H, POW_R],
            5 => [POW_S, POW_R, POW_H],
            _ => [POW_R, POW_H, POW_S],
        };
        keys.extend(preset.into_iter().filter(|&k| hibernate || k != POW_H));
    }
    keys
}

/// The localized word on a power button, shared by the tooltip and the settings' "Power button order" choice.
pub(crate) fn power_name(key: i32) -> &'static str {
    match key {
        POW_R => t!("Перезагрузка", "Restart", ja: "再起動", pt: "Reiniciar", zh: "重启", es: "Reiniciar", de: "Neu starten", fr: "Redémarrer", tr: "Yeniden başlat", tw: "重新啟動", uk: "Перезавантаження"),
        POW_S => t!("Завершение работы", "Shut down", ja: "シャットダウン", pt: "Desligar", zh: "关机", es: "Apagar", de: "Herunterfahren", fr: "Arrêter", tr: "Bilgisayarı kapat", tw: "關機", uk: "Завершити роботу"),
        POW_H => t!("Гибернация", "Hibernate", ja: "休止状態", pt: "Hibernar", zh: "休眠", es: "Hibernar", de: "Ruhezustand", fr: "Veille prolongée", tr: "Hazırda beklet", tw: "休眠", uk: "Гібернація"),
        _ => "",
    }
}

/// Hibernate's glyph, shared by the pill and Start's power row: the clock (Segoe Fluent's power ring is half drawn).
pub(crate) fn hibernate_glyph() -> &'static str {
    "\u{E823}"
}

pub(crate) fn power_shown() -> bool {
    !power_off_marker().exists()
}

pub(crate) fn set_power_shown(on: bool) {
    let _ = if on { std::fs::remove_file(power_off_marker()) } else { std::fs::write(power_off_marker(), "1") };
}

/// The question that comes before a power action; `p` is the Start flyout's power index: 0 lock, 1 sleep, 2 restart,
/// 3 shut down, 4 hibernate.
pub(crate) fn power_question(p: u8) -> &'static str {
    match p {
        0 => t!("Заблокировать компьютер?", "Lock the computer?", ja: "コンピューターをロックしますか?", pt: "Bloquear o computador?", zh: "要锁定计算机吗？", es: "¿Bloquear el equipo?", de: "Computer sperren?", fr: "Verrouiller l’ordinateur ?", tr: "Bilgisayar kilitlensin mi?", tw: "要鎖定電腦嗎？", cs: "Zamknout počítač?", ko: "컴퓨터를 잠그시겠습니까?", uk: "Заблокувати комп'ютер?"),
        1 => t!("Перевести компьютер в спящий режим?", "Put the computer to sleep?", ja: "コンピューターをスリープにしますか?", pt: "Suspender o computador?", zh: "要让计算机睡眠吗？", es: "¿Suspender el equipo?", de: "Computer in den Energiesparmodus versetzen?", fr: "Mettre l’ordinateur en veille ?", tr: "Bilgisayar uyku moduna alınsın mı?", tw: "要讓電腦進入睡眠嗎？", cs: "Přepnout počítač do režimu spánku?", ko: "컴퓨터를 절전 모드로 전환하시겠습니까?", uk: "Перевести комп'ютер у режим сну?"),
        2 => t!("Перезагрузить компьютер?", "Restart the computer?", ja: "コンピューターを再起動しますか?", pt: "Reiniciar o computador?", zh: "要重启计算机吗？", es: "¿Reiniciar el equipo?", de: "Computer neu starten?", fr: "Redémarrer l’ordinateur ?", tr: "Bilgisayar yeniden başlatılsın mı?", tw: "要重新啟動電腦嗎？", cs: "Restartovat počítač?", ko: "컴퓨터를 다시 시작하시겠습니까?", uk: "Перезавантажити комп'ютер?"),
        3 => t!("Выключить компьютер?", "Shut down the computer?", ja: "コンピューターをシャットダウンしますか?", pt: "Desligar o computador?", zh: "要关闭计算机吗？", es: "¿Apagar el equipo?", de: "Computer herunterfahren?", fr: "Arrêter l’ordinateur ?", tr: "Bilgisayar kapatılsın mı?", tw: "要關閉電腦嗎？", cs: "Vypnout počítač?", ko: "컴퓨터를 종료하시겠습니까?", uk: "Вимкнути комп'ютер?"),
        _ => t!("Перевести компьютер в режим гибернации?", "Hibernate the computer?", ja: "コンピューターを休止状態にしますか?", pt: "Hibernar o computador?", zh: "要让计算机休眠吗？", es: "¿Hibernar el equipo?", de: "Computer in den Ruhezustand versetzen?", fr: "Mettre l’ordinateur en veille prolongée ?", tr: "Bilgisayar hazırda bekletilsin mi?", tw: "要讓電腦休眠嗎？", cs: "Přepnout počítač do režimu hibernace?", ko: "컴퓨터를 최대 절전 모드로 전환하시겠습니까?", uk: "Перевести комп'ютер у режим гібернації?"),
    }
}

/// Action labels shared with the Start menu confirmation.
pub(crate) fn power_verb(p: u8) -> &'static str {
    match p {
        0 => t!("Заблокировать", "Lock", ja: "ロック", pt: "Bloquear", zh: "锁屏", es: "Bloquear", de: "Sperren", fr: "Verrouiller", tr: "Kilitle", tw: "鎖定", cs: "Zamknout", ko: "잠금", uk: "Заблокувати"),
        1 => t!("Сон", "Sleep", ja: "スリープ", pt: "Suspender", zh: "睡眠", es: "Suspender", de: "Energie sparen", fr: "Veille", tr: "Uyku", tw: "睡眠", cs: "Uspat", ko: "절전", uk: "Сон"),
        2 => t!("Перезагрузить", "Restart", ja: "再起動", pt: "Reiniciar", zh: "重启", es: "Reiniciar", de: "Neu starten", fr: "Redémarrer", tr: "Yeniden başlat", tw: "重新啟動", cs: "Restartovat", ko: "다시 시작", uk: "Перезавантажити"),
        3 => t!("Выключить", "Shut down", ja: "シャットダウン", pt: "Desligar", zh: "关机", es: "Apagar", de: "Herunterfahren", fr: "Arrêter", tr: "Kapat", tw: "關機", cs: "Vypnout", ko: "종료", uk: "Завершити роботу"),
        _ => t!("Гибернация", "Hibernate", ja: "休止状態", pt: "Hibernar", zh: "休眠", es: "Hibernar", de: "Ruhezustand", fr: "Veille prolongée", tr: "Hazırda beklet", tw: "休眠", cs: "Hibernovat", ko: "최대 절전 모드", uk: "Гібернація"),
    }
}

pub(crate) fn power_cancel() -> &'static str {
    t!("Отмена", "Cancel", ja: "キャンセル", pt: "Cancelar", zh: "取消", es: "Cancelar", de: "Abbrechen", fr: "Annuler", tr: "İptal", tw: "取消", cs: "Zrušit", ko: "취소", uk: "Скасувати")
}


/// Topbar, Win+X and the secondary power menus share the same modal prompt.
pub(crate) unsafe fn ask_power(p: u8) -> bool {
    dialog::confirm(p)
}

/// Restart, shut down or hibernate only when the selected key is still available.
pub(crate) unsafe fn power_click(key: i32) {
    if !power_keys().contains(&key) {
        return;
    }
    if key == POW_H {
        if winrust_common::power::can_hibernate() && ask_power(4) {
            let _ = Command::new("shutdown.exe").arg("/h").creation_flags(NO_WINDOW).spawn();
        }
        return;
    }
    let (p, action) = match key {
        POW_R => (2, winrust_common::power::Action::Restart),
        POW_S => (3, winrust_common::power::Action::ShutDown),
        _ => return,
    };
    if ask_power(p) {
        let _ = action.run();
    }
}

/// Right click on Restart (#270): Windows' own startup options hold Safe Mode (three kinds) and "disable driver signature
/// enforcement" for one boot, so nothing in the boot configuration has to be changed and put back.
pub(crate) unsafe fn restart_menu(x: i32) {
    let items = vec![
        fly::MItem::new(t!("Особые варианты загрузки", "Advanced startup", ja: "起動オプション", pt: "Inicialização avançada", zh: "高级启动", es: "Inicio avanzado", de: "Erweiterter Start", fr: "Démarrage avancé", tr: "Gelişmiş başlangıç", tw: "進階啟動", uk: "Особливі варіанти завантаження")),
        fly::MItem::new(t!("Настройки UEFI (BIOS)", "UEFI (BIOS) settings", ja: "UEFI (BIOS) 設定", pt: "Configurações UEFI (BIOS)", zh: "UEFI (BIOS) 设置", es: "Configuración de UEFI (BIOS)", de: "UEFI-/BIOS-Einstellungen", fr: "Paramètres UEFI (BIOS)", tr: "UEFI (BIOS) ayarları", tw: "UEFI (BIOS) 設定", uk: "Налаштування UEFI (BIOS)")),
    ];
    let sub = t!("Безопасный режим, отключение проверки драйверов", "Safe Mode, driver signature off", ja: "セーフ モード、ドライバー署名の無効化", pt: "Modo de segurança, assinatura de drivers", zh: "安全模式、禁用驱动签名", es: "Modo seguro, sin firma de controladores", de: "Abgesicherter Modus, Treibersignatur aus", fr: "Mode sans échec, signature des pilotes désactivée", tr: "Güvenli Mod, sürücü imzası kapalı", tw: "安全模式，停用驅動程式簽章", uk: "Безпечний режим, вимкнення перевірки підпису драйверів");
    fly::menu(x, Some((null_mut(), "\u{E777}", t!("Перезагрузить в…", "Restart to…", ja: "再起動先…", pt: "Reiniciar em…", zh: "重启到…", es: "Reiniciar en…", de: "Neu starten in …", fr: "Redémarrer vers…", tr: "Şununla yeniden başlat…", tw: "重新啟動至…", uk: "Перезавантажити в…").to_string(), sub.to_string())), items, |i| {
        if !ask_power(2) {
            return; // both entries restart the PC
        }
        let args: &[&str] = if i == 0 { &["/r", "/o", "/t", "0"] } else { &["/r", "/fw", "/t", "0"] };
        let ok = Command::new("shutdown.exe").args(args).creation_flags(NO_WINDOW).status().is_ok_and(|s| s.success());
        if !ok {
            let t = t!("Windows отказала в такой перезагрузке (нужны UEFI и права администратора)", "Windows refused this restart (it needs UEFI and administrator rights)", ja: "この再起動は拒否されました (UEFI と管理者権限が必要です)", pt: "O Windows recusou (precisa de UEFI e direitos de administrador)", zh: "Windows 拒绝了此重启（需要 UEFI 和管理员权限）", es: "Windows rechazó este reinicio (necesita UEFI y permisos de administrador)", de: "Windows hat diesen Neustart verweigert (UEFI und Administratorrechte sind nötig)", fr: "Windows a refusé ce redémarrage (UEFI et des droits d’administrateur sont nécessaires)", tr: "Windows yeniden başlatmayı reddetti (UEFI ve yönetici izni gerekiyor)", tw: "Windows 拒絕此重新啟動（需要 UEFI 與系統管理員權限）", uk: "Windows відмовила у такому перезавантаженні (потрібні UEFI та права адміністратора)");
            MessageBoxW(BAR.load(Relaxed) as HWND, wide(t).as_ptr(), wide("WinRust").as_ptr(), MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND);
        }
    });
}

/// Right-click on Start's Sleep button: Hibernate, when Windows has it switched on (#509; also in Win+X).
pub(crate) unsafe fn sleep_menu(x: i32) {
    if !winrust_common::power::can_hibernate() {
        return;
    }
    let items = vec![fly::MItem::new(t!("Гибернация", "Hibernate", ja: "休止状態", pt: "Hibernar", zh: "休眠", es: "Hibernar", de: "Ruhezustand", fr: "Mettre en veille prolongée", tr: "Hazırda beklet", tw: "休眠", uk: "Гібернація"))];
    fly::menu(x, None, items, |_| {
        if ask_power(4) {
            let _ = Command::new("shutdown").arg("/h").creation_flags(NO_WINDOW).spawn();
        }
    });
}
