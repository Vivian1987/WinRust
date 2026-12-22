//! Bar settings rows: windows/notifications, Dynamic Island, language, bar menu, and reset.

use super::*;

pub(super) unsafe fn windows_rows() -> Vec<Row> {
    use i18n::style as st;
    let group_clicks = [
        (0u32, t!("Обычно", "Default", ja: "既定", pt: "Padrão", zh: "默认", es: "Por defecto", de: "Standard", fr: "Par défaut", tr: "Varsayılan", tw: "預設", ko: "기본값", uk: "Типово").to_string()),
        (1, t!("Свернуть", "Minimize", ja: "最小化", pt: "Minimizar", zh: "最小化", es: "Minimizar", de: "Minimieren", fr: "Réduire", tr: "Küçült", tw: "最小化", ko: "최소화", uk: "Згорнути").to_string()),
        (2, t!("Цикл", "Cycle", ja: "切替", pt: "Alternar", zh: "切换", es: "Alternar", de: "Wechseln", fr: "Alterner", tr: "Döngü", tw: "切換", ko: "전환", uk: "Цикл").to_string()),
    ];
    // the monitor of the main bar: one chip per monitor; no choice stored = the primary one
    let (mut devs, mut mons, mut primary) = (Vec::new(), Vec::new(), 0u32);
    for (i, (dev, r, is_primary)) in unsafe { crate::barmon::all() }.into_iter().enumerate() {
        if is_primary {
            primary = i as u32;
        }
        devs.push(dev);
        mons.push((i as u32, tf!("Экран {} — {} × {}", "Display {} — {} × {}", ja: "ディスプレイ {} — {} × {}", pt: "Tela {} — {} × {}", zh: "显示器 {} — {} × {}", tw: "顯示器 {} — {} × {}", uk: "Екран {} — {} × {}", i + 1, r[2] - r[0], r[3] - r[1])));
    }
    let cur = crate::barmon::chosen().and_then(|c| devs.iter().position(|d| *d == c)).unwrap_or(primary as usize) as u32;
    let dev_row = devs.clone();
    let bar_mon = choice(t!("Монитор панели", "Bar's monitor", ja: "バーのモニター", pt: "Monitor da barra", zh: "任务栏所在的显示器", es: "Monitor de la barra", de: "Monitor der Leiste", fr: "Écran de la barre", tr: "Çubuğun ekranı", tw: "工作列所在顯示器", ko: "작업 표시줄 모니터", uk: "Монітор панелі"), &mons, cur, move |v| {
        let dev = dev_row.get(v as usize).cloned().unwrap_or_default();
        crate::barmon::set_chosen(&dev);
        crate::refresh_windows();
        crate::island::update();
        relook(true);
    });
    let mut v = vec![
    head(t!("Окна", "Windows", ja: "ウィンドウ", pt: "Janelas", zh: "窗口", es: "Ventanas", de: "Fenster", fr: "Fenêtres", tr: "Pencereler", tw: "視窗", ko: "창", uk: "Вікна")),
    toggle(t!("Разворачивать и делить экран перетаскиванием к краю", "Drag a window to a screen edge to snap it", ja: "画面の端へドラッグしてスナップ", pt: "Arrastar até a borda da tela para encaixar", zh: "拖到屏幕边缘时贴靠窗口", es: "Arrastrar al borde de la pantalla para acoplar", de: "Fenster durch Ziehen an den Rand andocken", fr: "Ancrer en glissant au bord de l’écran", tr: "Ekran kenarına sürükleyince yasla", tw: "拖曳到螢幕邊緣時貼齊視窗", ko: "화면 가장자리로 끌어 창 맞춤", uk: "Розгортати й ділити екран перетягуванням до краю"), crate::opt(Opt::NoDragSnap) == 0, || flip(Opt::NoDragSnap)),
    toggle(t!("Прилипают к краям экрана и друг к другу", "Snap to screen edges and to each other", ja: "画面の端やほかのウィンドウに吸着", pt: "Grudam nas bordas da tela e umas nas outras", zh: "吸附到屏幕边缘和其他窗口", es: "Ajustar a los bordes de la pantalla y entre sí", de: "An Bildschirmränder und aneinander andocken", fr: "Ancrer aux bords de l’écran et entre elles", tr: "Ekran kenarlarına ve birbirine yasla", tw: "貼齊螢幕邊緣與其他視窗", ko: "창을 화면 가장자리 및 서로 맞춰 붙이기", uk: "Прилипають до країв екрана й одне до одного"), crate::stick(), || crate::set_stick(!crate::stick())),
    Row::new(t!("Разложить открытые окна плиткой", "Tile the open windows", ja: "開いているウィンドウを並べて表示", pt: "Organizar as janelas abertas lado a lado", zh: "平铺打开的窗口", es: "Organizar en mosaico las ventanas abiertas", de: "Offene Fenster kacheln", fr: "Disposer les fenêtres ouvertes en mosaïque", tr: "Açık pencereleri döşe", tw: "並排顯示開啟的視窗", ko: "열린 창을 나란히 배치", uk: "Розкласти відкриті вікна плиткою"), Kind::Action, |_| {
        DestroyWindow(WIN.get()); // an action on the windows: this one gets out of the way, as the menu did
        tile_windows();
    })
    .hint(i18n::shortcuts::get(i18n::shortcuts::Action::BarTile).display()),
    Row::new(t!("Горячие клавиши…", "Keyboard shortcuts…", ja: "キーボード ショートカット…", pt: "Atalhos de teclado…", zh: "快捷键设置…", tw: "鍵盤快速鍵…", uk: "Сполучення клавіш…"), Kind::Action, |_| {
        let _ = i18n::shortcuts::open_tool(None);
    })
    .hint("›"),
    head(t!("Несколько мониторов", "Several monitors", ja: "複数のモニター", pt: "Vários monitores", zh: "多显示器", es: "Varios monitores", de: "Mehrere Monitore", fr: "Plusieurs écrans", tr: "Birden çok ekran", tw: "多顯示器", ko: "다중 모니터", uk: "Кілька моніторів")),
    bar_mon,
    toggle(t!("Панель на каждом мониторе", "A bar on every monitor", ja: "すべてのモニターにバー", pt: "Uma barra em cada monitor", zh: "每个显示器都有任务栏", es: "Una barra en cada monitor", de: "Eine Leiste auf jedem Monitor", fr: "Une barre sur chaque écran", tr: "Her ekranda bir çubuk", tw: "每個顯示器都顯示工作列", ko: "모든 모니터에 작업 표시줄 표시", uk: "Панель на кожному моніторі"), second::enabled(), || {
        second::set_enabled(!second::enabled());
        relook(true);
    }),
    toggle(t!("Панель каждого монитора: только его окна", "Each bar shows only its monitor's windows", ja: "各モニターのバーはそのモニターのウィンドウだけ", pt: "Cada barra mostra só as janelas do seu monitor", zh: "每个任务栏只显示本显示器的窗口", es: "Cada barra muestra solo las ventanas de su monitor", de: "Jede Leiste zeigt nur die Fenster ihres Monitors", fr: "Chaque barre affiche uniquement les fenêtres de son écran", tr: "Her çubuk yalnızca kendi ekranının pencerelerini gösterir", tw: "每個工作列僅顯示該顯示器的視窗", ko: "각 모니터의 작업 표시줄에 해당 모니터의 창만 표시", uk: "Панель кожного монітора: лише його вікна"), crate::opt(Opt::OwnMonitor) != 0, || flip(Opt::OwnMonitor)),
    ];
    // what the other monitors' bars leave out: only while there are such bars
    if second::enabled() {
        v.extend([
            toggle(t!("Кнопка «Пуск» на других мониторах", "Start button on other monitors", ja: "他のモニターのスタート ボタン", pt: "Botão Iniciar nos outros monitores", zh: "其他显示器上的“开始”按钮", cs: "Tlačítko Start na ostatních monitorech", es: "Botón Inicio en los demás monitores", de: "Start-Schaltfläche auf den anderen Monitoren", fr: "Bouton Démarrer sur les autres écrans", tr: "Diğer ekranlarda Başlat düğmesi", tw: "其他顯示器上的「開始」按鈕", ko: "다른 모니터의 시작 단추", uk: "Кнопка «Пуск» на інших моніторах"), crate::opt(Opt::SecondNoStart) == 0, || {
                flip(Opt::SecondNoStart);
                second::invalidate();
            }),
            toggle(t!("Незапущенные закреплённые приложения на других мониторах", "Unopened pinned apps on other monitors", ja: "他のモニターの開いていないピン留めアプリ", pt: "Apps fixados não abertos nos outros monitores", zh: "其他显示器上未打开的固定应用", cs: "Neotevřené připnuté aplikace na ostatních monitorech", es: "Aplicaciones ancladas sin abrir en los demás monitores", de: "Nicht geöffnete angeheftete Apps auf den anderen Monitoren", fr: "Applications épinglées non ouvertes sur les autres écrans", tr: "Diğer ekranlarda açık olmayan sabitlenmiş uygulamalar", tw: "其他顯示器上未開啟的釘選應用程式", ko: "다른 모니터의 실행되지 않은 고정 앱", uk: "Незапущені закріплені програми на інших моніторах"), crate::opt(Opt::SecondNoPins) == 0, || {
                flip(Opt::SecondNoPins);
                second::invalidate();
            }),
            toggle(t!("Значки в трее и скрытые значки на других мониторах", "Tray icons and overflow on other monitors", ja: "他のモニターのトレイ アイコンとオーバーフロー", pt: "Ícones da bandeja e excedentes nos outros monitores", zh: "其他显示器上的托盘图标和溢出区", cs: "Ikony v oznamovací oblasti a přetečení na ostatních monitorech", es: "Iconos de la bandeja y desbordamiento en los demás monitores", de: "Infobereich-Symbole und Überlauf auf den anderen Monitoren", fr: "Icônes de la zone de notification et dépassement sur les autres écrans", tr: "Diğer ekranlarda tepsi simgeleri ve taşma alanı", tw: "其他顯示器上的系統匣圖示與溢位區", ko: "다른 모니터의 트레이 아이콘 및 오버플로", uk: "Значки в треї та приховані значки на інших моніторах"), crate::opt(Opt::SecondNoTray) == 0, || {
                flip(Opt::SecondNoTray);
                second::invalidate();
            }),
            toggle(t!("Часы на других мониторах", "Clock on other monitors", ja: "他のモニターの時計", pt: "Relógio nos outros monitores", zh: "其他显示器上的时钟", cs: "Hodiny na ostatních monitorech", es: "Reloj en los demás monitores", de: "Uhr auf den anderen Monitoren", fr: "Horloge sur les autres écrans", tr: "Diğer ekranlarda saat", tw: "其他顯示器上的時鐘", ko: "다른 모니터의 시계", uk: "Годинник на інших моніторах"), crate::opt(Opt::SecondNoClock) == 0, || {
                flip(Opt::SecondNoClock);
                second::invalidate();
            }),
        ]);
    }
    v.extend([
    toggle(t!("Alt+Tab показывает окна только своего монитора", "Alt+Tab shows only the windows of its monitor", ja: "Alt+Tab はそのモニターのウィンドウだけを表示", pt: "Alt+Tab mostra só as janelas do próprio monitor", zh: "Alt+Tab 只显示本显示器上的窗口", es: "Alt+Tab muestra solo las ventanas de su monitor", de: "Alt+Tab zeigt nur die Fenster des eigenen Monitors", fr: "Alt+Tab affiche uniquement les fenêtres de l’écran concerné", tr: "Alt+Tab yalnızca bulunduğu ekranın pencerelerini gösterir", tw: "Alt+Tab 僅顯示目前顯示器的視窗", ko: "Alt+Tab에 현재 모니터의 창만 표시", uk: "Alt+Tab показує вікна лише свого монітора"), st::alttab_per_monitor(), || st::set_alttab_per_monitor(!st::alttab_per_monitor())),
    toggle(t!("Клик по кнопке с несколькими окнами показывает превью", "Clicking a button with several windows shows previews", ja: "複数ウィンドウのボタンをクリックするとプレビュー", pt: "Clicar num botão com várias janelas mostra miniaturas", zh: "点击多窗口按钮时显示预览", es: "Hacer clic en un botón con varias ventanas muestra vistas previas", de: "Ein Klick auf eine Schaltfläche mit mehreren Fenstern zeigt Vorschauen", fr: "Cliquer sur un bouton associé à plusieurs fenêtres affiche leurs aperçus", tr: "Birden çok penceresi olan düğmeye tıklayınca önizlemeleri göster", tw: "按一下包含多個視窗的按鈕時顯示預覽", ko: "여러 창이 있는 단추를 클릭하면 미리 보기 표시", uk: "Клацання по кнопці з кількома вікнами показує мініатюри"), crate::opt(Opt::MenuClick) == 0, || flip(Opt::MenuClick)).hint(if crate::opt(Opt::GroupClick) != 0 { t!("только в обычном режиме", "Default mode only", ja: "既定モードのみ", pt: "apenas no modo Padrão", zh: "仅默认模式生效", es: "solo en modo Por defecto", de: "nur im Standardmodus", fr: "mode Par défaut uniquement", tr: "yalnızca Varsayılan modda", tw: "僅預設模式生效", ko: "기본값 모드에서만", uk: "лише в типовому режимі") } else { "" }),
    choice(t!("Клик по группе окон", "Grouped icon click", ja: "グループアイコンのクリック", pt: "Clique em ícone agrupado", zh: "点击分组图标", es: "Clic en icono agrupado", de: "Klick auf Gruppensymbol", fr: "Clic sur icône groupée", tr: "Gruplanmış simge tıklaması", tw: "點擊群組圖示", ko: "그룹 아이콘 클릭", uk: "Клацання по групі вікон"), &group_clicks, crate::opt(Opt::GroupClick), |v| crate::set_opt(Opt::GroupClick, v)),
    choice(t!("Средний клик по кнопке", "Middle click on a button", ja: "ボタンの中クリック", pt: "Clique do meio num botão", zh: "鼠标中键点击按钮", es: "Clic central en un botón", de: "Mittelklick auf eine Schaltfläche", fr: "Clic du milieu sur un bouton", tr: "Düğmeye orta tıklama", tw: "在按鈕上按中鍵", ko: "단추에서 마우스 가운데 클릭", uk: "Середній клік по кнопці"), &[(0u32, t!("Закрыть окно", "Close window", ja: "ウィンドウを閉じる", pt: "Fechar janela", zh: "关闭窗口", es: "Cerrar ventana", de: "Fenster schließen", fr: "Fermer la fenêtre", tr: "Pencereyi kapat", tw: "關閉視窗", ko: "창 닫기", uk: "Закрити вікно").to_string()), (1, t!("Новое окно приложения", "Open new instance", ja: "アプリの新しいウィンドウを開く", pt: "Abrir nova instância", zh: "打开新实例", es: "Abrir nueva instancia", de: "Neue Instanz öffnen", fr: "Ouvrir une nouvelle instance", tr: "Yeni örnek aç", tw: "開啟新應用程式視窗", ko: "새 인스턴스 열기", uk: "Нове вікно програми").to_string())], crate::opt(Opt::MidNew), |v| crate::set_opt(Opt::MidNew, v)),
    choice(t!("Отмена перетаскивания", "Cancel a drag", ja: "ドラッグの取り消し", pt: "Cancelar um arrasto", zh: "取消拖拽", es: "Cancelar un arrastre", fr: "Annuler un glissement", tr: "Sürüklemeyi iptal et", tw: "取消拖曳", ko: "드래그 취소", de: "Ziehen abbrechen", uk: "Скасування перетягування"), &[
        (0, t!("Правой кнопкой", "Right button", ja: "右ボタン", pt: "Botão direito", zh: "右键", es: "Botón derecho", fr: "Bouton droit", tr: "Sağ tuş", tw: "滑鼠右鍵", ko: "오른쪽 버튼", de: "Rechte Maustaste", uk: "Правою кнопкою").to_string()),
        (1, t!("Средней кнопкой", "Middle button", ja: "中ボタン", pt: "Botão do meio", zh: "中键", es: "Botón central", fr: "Bouton du milieu", tr: "Orta tuş", tw: "滑鼠中鍵", ko: "가운데 버튼", de: "Mittlere Maustaste", uk: "Середньою кнопкою").to_string()),
        (2, t!("Выключено", "Off", ja: "オフ", pt: "Desligado", zh: "关", es: "Apagado", fr: "Désactivé", tr: "Kapalı", tw: "關閉", ko: "끄기", de: "Aus", uk: "Вимкнено").to_string()),
    ], crate::opt(Opt::DragCancel), |v| crate::set_opt(Opt::DragCancel, v)).hint(t!("когда перетаскивание висит над панелью", "while something is dragged over the bar", ja: "バーの上に何かをドラッグしている間", pt: "enquanto algo é arrastado sobre a barra", zh: "当有东西拖到任务栏上时", de: "wenn etwas über die Leiste gezogen wird", tr: "bir şey çubuğun üzerine sürüklenirken", tw: "有東西拖放到工具列上方時", ko: "항목이 작업 표시줄 위로 드래그되는 동안", uk: "коли щось перетягується над панеллю")),
    toggle(t!("«Завершить процесс» в меню значка", "End process in the app menu", ja: "アプリのメニューに「プロセスを終了」", pt: "Finalizar processo no menu do app", zh: "应用菜单中显示“结束进程”", es: "Finalizar proceso en el menú de la app", fr: "Terminer le processus dans le menu de l’application", ko: "앱 메뉴에 '프로세스 종료' 표시", tw: "在應用程式功能表中顯示「結束處理程序」", uk: "«Завершити процес» у меню значка"), crate::opt(Opt::NoKill) == 0, || flip(Opt::NoKill)),
    toggle(t!("Крупные карточки Alt+Tab", "Large Alt+Tab cards", ja: "Alt+Tab のカードを大きく", pt: "Cartões grandes no Alt+Tab", zh: "Alt+Tab 大卡片", es: "Tarjetas de Alt+Tab grandes", de: "Große Alt+Tab-Karten", fr: "Grandes vignettes Alt+Tab", tr: "Büyük Alt+Tab kartları", tw: "大型 Alt+Tab 卡片", ko: "Alt+Tab 미리 보기 크게 표시", uk: "Великі картки Alt+Tab"), crate::opt(Opt::BigAltTab) != 0, || flip(Opt::BigAltTab)),
    toggle(t!("Alt+Tab: выбор окна мышью при наведении", "Alt+Tab: hovering picks a window", ja: "Alt+Tab: ポインターを重ねて選択", pt: "Alt+Tab: passar o mouse seleciona", zh: "Alt+Tab：鼠标悬停即选中", es: "Alt+Tab: pasar el ratón elige una ventana", de: "Alt+Tab: Zeigen wählt ein Fenster aus", fr: "Alt+Tab : survolez pour sélectionner une fenêtre", tr: "Alt+Tab: üzerine gelince pencereyi seç", tw: "Alt+Tab：滑鼠懸停即選取視窗", ko: "Alt+Tab에서 마우스를 올려 창 선택", uk: "Alt+Tab: вибір вікна наведенням миші"), crate::opt(Opt::NoAltHover) == 0, || flip(Opt::NoAltHover)),
    head(t!("Уведомления", "Notifications", ja: "通知", pt: "Notificações", zh: "通知", es: "Notificaciones", de: "Benachrichtigungen", tr: "Bildirimler", tw: "通知", ko: "알림", uk: "Сповіщення")),
    toggle(t!("Всплывают у часов (без Проводника)", "Pop up by the clock (without Explorer)", ja: "時計のそばに表示 (エクスプローラーなし)", pt: "Aparecem perto do relógio (sem o Explorer)", zh: "在时钟旁弹出（无资源管理器时）", es: "Aparecen junto al reloj (sin el Explorador)", de: "Erscheinen an der Uhr (ohne Explorer)", fr: "Afficher près de l’horloge (sans l’Explorateur)", tr: "Saatin yanında bildirim aç (Explorer olmadan)", tw: "在時鐘旁彈出（無檔案總管時）", ko: "Explorer 없이 시계 옆에 알림 표시", uk: "Спливають біля годинника (без Провідника)"), crate::opt(Opt::NoToasts) == 0, || flip(Opt::NoToasts)),
    ]);
    v
}

pub(super) unsafe fn island_rows() -> Vec<Row> {
    let shapes = [(0u32, t!("Остров (парит)", "Island (floating)", ja: "アイランド (浮遊)", pt: "Ilha (flutuante)", zh: "岛（悬浮）", tw: "動態島（懸浮）", uk: "Острів (ширяє)").to_string()), (1, t!("Вырез (у края)", "Notch (on the edge)", ja: "ノッチ (端に接する)", pt: "Entalhe (na borda)", zh: "刘海（贴边）", tw: "瀏海（貼齊邊緣）", uk: "Виріз (біля краю)").to_string())];
    let rests = [(0u32, t!("Тонкая черта", "A tiny line", tw: "細線", zh: "细线", uk: "Тонка риска").to_string()), (1, t!("Ничего", "Nothing", tw: "無", zh: "不显示", uk: "Нічого").to_string()), (2, t!("Часы", "The clock", tw: "時鐘", zh: "时钟", uk: "Годинник").to_string())];
    let speeds = [(0u32, t!("Обычная", "Normal", ja: "標準", pt: "Normal", zh: "正常", cs: "Normální", es: "Normal", de: "Normal", fr: "Normale", tr: "Normal", tw: "正常", ko: "보통", uk: "Звичайна").to_string()), (1, t!("Быстрая", "Fast", ja: "速い", pt: "Rápida", zh: "快", cs: "Rychlá", es: "Rápida", de: "Schnell", fr: "Rapide", tr: "Hızlı", tw: "快", ko: "빠르게", uk: "Швидка").to_string()), (2, t!("Медленная", "Slow", ja: "遅い", pt: "Lenta", zh: "慢", cs: "Pomalá", es: "Lenta", de: "Langsam", fr: "Lente", tr: "Yavaş", tw: "慢", ko: "느리게", uk: "Повільна").to_string())];
    let delays = [(0u32, t!("Обычная", "Normal", ja: "標準", pt: "Normal", zh: "正常", cs: "Normální", es: "Normal", de: "Normal", fr: "Normal", tr: "Normal", tw: "正常", ko: "보통", uk: "Звичайна").to_string()), (1, t!("Короткая", "Short", ja: "短い", pt: "Curto", zh: "短", cs: "Krátká", es: "Corto", de: "Kurz", fr: "Court", tr: "Kısa", tw: "短", ko: "짧게", uk: "Коротка").to_string()), (2, t!("Длинная", "Long", ja: "長い", pt: "Longo", zh: "长", cs: "Dlouhá", es: "Largo", de: "Lang", fr: "Long", tr: "Uzun", tw: "長", ko: "길게", uk: "Довга").to_string())];
    vec![
        head(t!("Остров", "Island", ja: "アイランド", pt: "Ilha", zh: "岛", tw: "動態島", uk: "Острів")),
        toggle(t!("Показывать вверху экрана", "Show at the top of the screen", ja: "画面上部に表示", pt: "Mostrar no topo da tela", zh: "在屏幕顶部显示", tw: "顯示於螢幕頂端", uk: "Показувати вгорі екрана"), crate::opt(Opt::Island) != 0, || {
            flip(Opt::Island);
            island::update();
        }),
        choice(t!("Форма", "Shape", ja: "形", pt: "Forma", zh: "形状", tw: "形狀", uk: "Форма"), &shapes, crate::opt(Opt::IslandNotch), |v| {
            crate::set_opt(Opt::IslandNotch, v);
            island::update();
        }),
        choice(t!("В покое", "At rest", tw: "閒置時", zh: "空闲时", uk: "У спокої"), &rests, crate::opt(Opt::IslandRest), |v| {
            crate::set_opt(Opt::IslandRest, v);
            island::update();
        }),
        toggle(t!("Показывать на миг: громкость, яркость, Caps Lock, Num Lock, устройство звука, зарядку, новую песню", "Show for a moment: volume, brightness, Caps Lock, Num Lock, sound output, charger, new track", zh: "短暂显示音量、亮度、大写锁定、数字锁定、音频输出、充电和新曲目", tw: "短暫顯示：音量、亮度、Caps Lock、Num Lock、音效輸出、充電狀態、新曲目", uk: "Показувати на мить: гучність, яскравість, Caps Lock, Num Lock, пристрій звуку, зарядку, новий трек"), crate::opt(Opt::IslandQuiet) == 0, || {
            flip(Opt::IslandQuiet);
            island::update();
        }),
        toggle(t!("Показывать процессор, память и сеть", "Show the processor, memory and network", ja: "プロセッサ、メモリ、ネットワークを表示", pt: "Mostrar o processador, a memória e a rede", zh: "显示处理器、内存和网络", cs: "Zobrazit procesor, paměť a síť", es: "Mostrar el procesador, la memoria y la red", de: "Prozessor, Arbeitsspeicher und Netzwerk anzeigen", fr: "Afficher le processeur, la mémoire et le réseau", tr: "İşlemciyi, belleği ve ağı göster", tw: "顯示處理器、記憶體和網路", ko: "프로세서, 메모리, 네트워크 표시", uk: "Показувати процесор, пам'ять і мережу"), crate::opt(Opt::IslandStats) != 0, || {
            flip(Opt::IslandStats);
            island::update();
        }),
        choice(t!("Скорость анимации", "Animation speed", ja: "アニメーションの速度", pt: "Velocidade da animação", zh: "动画速度", cs: "Rychlost animace", es: "Velocidad de la animación", de: "Animationsgeschwindigkeit", fr: "Vitesse d’animation", tr: "Animasyon hızı", tw: "動畫速度", ko: "애니메이션 속도", uk: "Швидкість анімації"), &speeds, crate::opt(Opt::IslandSpeed), |v| crate::set_opt(Opt::IslandSpeed, v)),
        choice(t!("Задержка перед раскрытием", "Delay before it opens", ja: "開くまでの待ち時間", pt: "Atraso antes de abrir", zh: "展开前的延迟", cs: "Prodleva před otevřením", es: "Retraso antes de abrirse", de: "Verzögerung vor dem Öffnen", fr: "Délai avant l’ouverture", tr: "Açılmadan önceki gecikme", tw: "展開前的延遲", ko: "열리기 전 지연 시간", uk: "Затримка перед розкриттям"), &delays, crate::opt(Opt::IslandDelay), |v| crate::set_opt(Opt::IslandDelay, v)),
        toggle(t!("Показывать и над полноэкранными приложениями", "Show over full-screen apps too", ja: "全画面アプリの上にも表示", pt: "Mostrar também sobre aplicativos em tela cheia", zh: "在全屏应用上也显示", cs: "Zobrazit i nad aplikacemi na celé obrazovce", es: "Mostrar también sobre aplicaciones a pantalla completa", de: "Auch über Vollbild-Apps anzeigen", fr: "Afficher aussi par-dessus les applications en plein écran", tr: "Tam ekran uygulamaların üzerinde de göster", tw: "在全螢幕應用程式上也顯示", ko: "전체 화면 앱 위에도 표시", uk: "Показувати й над повноекранними програмами"), crate::opt(Opt::IslandFullscreen) != 0, || {
            flip(Opt::IslandFullscreen);
            island::update();
        }),
        Row::new(t!("Задержите указатель у верхнего края экрана, чтобы раскрыть; клик удерживает его на десять секунд, правый клик закрывает", "Rest the pointer on the top edge of the screen to open it; a click keeps it open for ten seconds, a right click closes it", tw: "將游標停在螢幕頂端邊緣即可展開；按一下可維持展開十秒，按右鍵可關閉", zh: "将指针移到屏幕顶部边缘即可展开，单击可保持展开 10 秒，右键单击即可关闭。", uk: "Затримайте вказівник біля верхнього краю екрана, щоб розкрити; клацання утримує панель на десять секунд, праве клацання закриває її"), Kind::Note, |_| {}),
    ]
}

pub(super) unsafe fn language_rows() -> Vec<Row> {
    use i18n::Lang::*;
    let mut v = vec![head(t!("Язык всех программ WinRust", "The language of every WinRust program", ja: "すべての WinRust プログラムの言語", pt: "O idioma de todos os programas da WinRust", zh: "所有 WinRust 程序的语言", es: "El idioma de todos los programas de WinRust", de: "Die Sprache aller WinRust-Programme", fr: "Langue de tous les programmes WinRust", tr: "Tüm WinRust programlarının dili", tw: "所有 WinRust 程式的語言", ko: "모든 WinRust 프로그램의 언어", uk: "Мова всіх програм WinRust"))];
    v.extend([En, Ru, Ja, Pt, Zh, Cs, Es, De, Fr, Tr, ZhTw, Ko, Uk].into_iter().map(|l| {
        radio(l.name(), l == lang!(), move || {
            i18n::set_lang(l);
            InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
        })
    }));
    v
}

pub(super) unsafe fn barmenu_rows() -> Vec<Row> {
    let op = i18n::style::bar_opacity();
    let entries = crate::barmenu::order();
    // the menu's own picture, edited where it stands: the chips sit on the rows of the menu itself
    let mut v = vec![head(t!("Меню при правом клике", "The menu as a right click shows it", ja: "右クリックで表示されるメニュー", pt: "O menu como um clique direito o mostra", zh: "右键看到的菜单", es: "El menú tal como lo muestra un clic derecho", de: "Das Menü, wie ein Rechtsklick es zeigt", fr: "Le menu tel qu'un clic droit l'affiche", tr: "Sağ tıklamanın gösterdiği menü", tw: "右鍵顯示的選單", ko: "오른쪽 클릭으로 보이는 메뉴", uk: "Меню під час правого клацання")).hint(t!("✕ — убрать · ↑↓ — передвинуть · ─ — разделитель над строкой", "✕ — remove · ↑↓ — move · ─ — a divider over the row", ja: "✕ — 削除 · ↑↓ — 移動 · ─ — 行の上に区切り線", pt: "✕ — tira · ↑↓ — move · ─ — um separador sobre a linha", zh: "✕ — 移除 · ↑↓ — 移动 · ─ — 在该行上方加分隔线", es: "✕ — quita · ↑↓ — mueve · ─ — un separador sobre la fila", de: "✕ — entfernen · ↑↓ — verschieben · ─ — Trennlinie über der Zeile", fr: "✕ — retire · ↑↓ — déplace · ─ — un séparateur au-dessus de la ligne", tr: "✕ — kaldır · ↑↓ — taşı · ─ — satırın üstüne ayraç", tw: "✕ — 移除 · ↑↓ — 移動 · ─ — 在該列上方加分隔線", ko: "✕ — 제거 · ↑↓ — 이동 · ─ — 행 위에 구분선", uk: "✕ — прибрати · ↑↓ — пересунути · ─ — роздільник над рядком"))];
    v.push(Row::new(String::new(), Kind::MenuList, move |code| {
        // a chip of the picture: its row and its action packed together (the row × 4 + the action)
        let (e, a) = (code / 4, code % 4);
        let preview = crate::barmenu::shown(&crate::barmenu::order(), |_| true);
        let Some(&(item, _)) = preview.get(e) else { return };
        let mut entries = crate::barmenu::order();
        match a {
            0 => entries.retain(|en| !matches!(en, crate::barmenu::Entry::Item(x) if *x == item)),
            1 => _ = crate::barmenu::shifted(&mut entries, item, true),
            2 => _ = crate::barmenu::shifted(&mut entries, item, false),
            _ => _ = crate::barmenu::divided(&mut entries, item),
        }
        crate::barmenu::save(&entries);
    }));
    let hidden: Vec<crate::barmenu::Item> = crate::barmenu::CATALOG.iter().copied().filter(|i| !entries.iter().any(|e| matches!(e, crate::barmenu::Entry::Item(x) if x == i))).collect();
    if !hidden.is_empty() {
        v.push(head(t!("Вне меню", "Not in the menu", ja: "メニューにない項目", pt: "Fora do menu", zh: "不在菜单中", es: "Fuera del menú", de: "Nicht im Menü", fr: "Hors du menu", tr: "Menüde yok", tw: "不在選單中", ko: "메뉴에 없음", uk: "Поза меню")));
        for i in hidden {
            v.push(Row::new(crate::fly::menus::bar_menu_label(i, op), Kind::Action, move |_| {
                let mut entries = crate::barmenu::order();
                entries.push(crate::barmenu::Entry::Item(i));
                crate::barmenu::save(&entries);
            }).hint(t!("Нажмите, чтобы вернуть", "Click to put it back", ja: "クリックで戻す", pt: "Clique para devolver", zh: "点击以放回", es: "Haz clic para devolverlo", de: "Klicken, um es zurückzuholen", fr: "Cliquez pour le remettre", tr: "Geri almak için tıkla", tw: "點擊以放回", ko: "클릭하여 되돌리기", uk: "Натисніть, щоб повернути")));
        }
    }
    v.push(Row::new(t!("Порядок как в Windows 10", "The order as in Windows 10", ja: "Windows 10 と同じ順序", pt: "A ordem como no Windows 10", zh: "与 Windows 10 相同的顺序", es: "El orden como en Windows 10", de: "Die Reihenfolge wie in Windows 10", fr: "L'ordre comme dans Windows 10", tr: "Windows 10'daki gibi sıra", tw: "與 Windows 10 相同的順序", ko: "Windows 10과 같은 순서", uk: "Порядок як у Windows 10"), Kind::Action, |_| {
        crate::barmenu::save(&crate::barmenu::default_order());
    }));
    v.push(toggle(t!("Сочетания клавиш в меню", "Keyboard shortcuts in the menu", ja: "メニューのショートカット キー", pt: "Atalhos de teclado no menu", zh: "菜单中的快捷键", es: "Atajos de teclado en el menú", de: "Tastenkürzel im Menü", fr: "Raccourcis clavier dans le menu", tr: "Menüde kısayol tuşları", tw: "選單中的鍵盤快速鍵", ko: "메뉴의 키보드 단축키", uk: "Сполучення клавіш у меню"), crate::opt(Opt::NoMenuHints) == 0, || flip(Opt::NoMenuHints)).hint(t!("Win+D у «Показать рабочий стол» и другие", "Win+D by 'Show the desktop' and the others", ja: "「デスクトップの表示」の Win+D など", pt: "Win+D em 'Mostrar a área de trabalho' e outros", zh: "“显示桌面”旁的 Win+D 等", es: "Win+D en 'Mostrar el escritorio' y otros", de: "Win+D bei „Desktop anzeigen“ und andere", fr: "Win+D à côté de « Afficher le Bureau », entre autres", tr: "'Masaüstünü göster' yanındaki Win+D ve diğerleri", tw: "「顯示桌面」旁的 Win+D 等", ko: "'바탕 화면 보이기'의 Win+D 등", uk: "Win+D біля «Показати робочий стіл» та інші")));
    v
}

pub(super) unsafe fn reset_rows() -> Vec<Row> {
    vec![
    head(t!("По умолчанию", "Defaults", ja: "既定値", pt: "Padrões", zh: "默认值", es: "Valores predeterminados", de: "Standardwerte", fr: "Valeurs par défaut", tr: "Varsayılanlar", tw: "預設值", ko: "기본값", uk: "За замовчуванням")),
    Row {
        confirm: true,
        ..Row::new(t!("Сбросить всё по умолчанию", "Reset everything to defaults", ja: "すべて初期設定に戻す", pt: "Restaurar tudo ao padrão", zh: "将所有设置恢复默认", es: "Restablecer todo a los valores predeterminados", de: "Alles auf Standard zurücksetzen", fr: "Tout réinitialiser aux valeurs par défaut", tr: "Her şeyi varsayılana sıfırla", tw: "將所有設定重設為預設值", ko: "모든 설정을 기본값으로 초기화", uk: "Скинути все до типових"), Kind::Danger, |_| {
            i18n::style::reset_all();
            crate::OPTS.iter().for_each(|o| crate::set_opt(o.0, 0));
            crate::barmon::set_chosen("");
            crate::set_power_shown(true);
            crate::set_stick(false);
            _ = std::fs::remove_file(crate::barmenu::file()); // the menu's order and the lock go back to their own defaults too
            _ = std::fs::remove_file(crate::arrange::lock_file());
            crate::arrange::LOCK.store(0xFF, Relaxed);
            second::set_enabled(true);
            second::invalidate();
            reset_shown();
            crate::refresh_windows();
            relook(true);
        })
    },
],
}
