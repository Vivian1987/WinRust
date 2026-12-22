//! Bar settings rows: position/size (section 2) and bar buttons (section 3).

use super::*;

pub(super) unsafe fn position_rows() -> Vec<Row> {
    use i18n::style::{self as st, Side};
    let sides: Vec<_> = [Side::Bottom, Side::Top, Side::Left, Side::Right].into_iter().map(|s| (s, side_name(s).to_string())).collect();
    let delays: Vec<_> = [500u32, 1000, 2000, 5000].into_iter().map(|ms| (ms, tf!("{} с", "{} s", ja: "{} 秒", pt: "{} s", zh: "{} 秒", tr: "{} sn", tw: "{} 秒", ko: "{}초", uk: "{} с", ms as f32 / 1000.0))).collect();
    let sizes: Vec<_> = st::BAR_SIZES.iter().map(|&n| (n, size_name(n).to_string())).collect();
    let icons: Vec<_> = [50u8, 60, 70, 80, 90, 100].into_iter().map(|v| (v, pct(v))).collect();
    let mut app_icons = vec![(0u32, t!("Авто", "Auto", ja: "自動", pt: "Auto", zh: "自动", tw: "自動", uk: "Авто").to_string())];
    app_icons.extend(crate::APP_ICON_SIZES.iter().map(|&v| (v, format!("{v} px"))));
    let mut nav_icons = app_icons.clone();
    nav_icons[0].1 = t!("Как у значков", "Use Icons", ja: "連動", pt: "Seguir ícones", zh: "跟随原设置", es: "Usar iconos", de: "Wie Symbole", fr: "Selon les icônes", tr: "Simgeler gibi", tw: "跟隨原設定", ko: "아이콘 기준", uk: "Як у значків").to_string();
    let nav = crate::opt(Opt::NavigationIconPx);
    let texts: Vec<_> = [85u32, 100, 110, 125].into_iter().map(|v| (v, pct(v))).collect();
    // room around the app icons (SPACING_AIR), narrowest first
    let spacings: Vec<(u32, String)> = [
        (1, t!("Плотно", "Tight", ja: "狭い", pt: "Apertado", zh: "紧凑", es: "Estrecho", de: "Eng", fr: "Serré", tr: "Sıkı", tw: "緊密", ko: "좁게", uk: "Щільно")),
        (2, t!("Чуть плотнее", "Tighter", ja: "やや狭い", pt: "Um pouco apertado", zh: "稍紧", es: "Algo estrecho", de: "Etwas enger", fr: "Plus serré", tr: "Biraz sıkı", tw: "稍緊", ko: "약간 좁게", uk: "Щільніше")),
        (0, t!("Обычно", "Normal", ja: "標準", pt: "Normal", zh: "正常", es: "Normal", de: "Normal", fr: "Normal", tr: "Normal", tw: "正常", ko: "보통", uk: "Звичайно")),
        (3, t!("Шире", "Wide", ja: "広い", pt: "Largo", zh: "宽", es: "Amplio", de: "Weit", fr: "Large", tr: "Geniş", tw: "寬", ko: "넓게", uk: "Ширше")),
        (4, t!("Очень широко", "Very wide", ja: "とても広い", pt: "Muito largo", zh: "很宽", es: "Muy amplio", de: "Sehr weit", fr: "Très large", tr: "Çok geniş", tw: "很寬", ko: "아주 넓게", uk: "Дуже широко")),
    ]
    .into_iter()
    .map(|(v, n)| (v, n.to_string()))
    .collect();
    let mut rows = vec![
        head(t!("Положение", "Position", ja: "位置", pt: "Posição", zh: "位置", es: "Posición", tr: "Konum", tw: "位置", ko: "위치", uk: "Положення")),
        choice(t!("Где панель", "Where the bar is", ja: "バーの位置", pt: "Onde fica a barra", zh: "任务栏位置", es: "Dónde está la barra", de: "Wo die Leiste ist", fr: "Position de la barre", tr: "Çubuk nerede dursun?", tw: "工作列所在位置", ko: "작업 표시줄 위치", uk: "Де панель"), &sides, st::side(), |s| {
            st::set_side(s);
            relook(true);
        }),
        choice(t!("Прятать панель, пока она не нужна", "Hide the bar until needed", ja: "必要なときだけバーを表示", pt: "Esconder a barra até ser necessária", zh: "不用时隐藏任务栏", es: "Ocultar la barra hasta que haga falta", de: "Leiste ausblenden, bis sie gebraucht wird", fr: "Masquer la barre jusqu’à ce qu’elle soit nécessaire", tr: "Gerekene kadar çubuğu gizle", tw: "不使用時自動隱藏工作列", ko: "필요할 때까지 작업 표시줄 숨기기", uk: "Ховати панель, доки вона не потрібна"), &[
            (st::AutoHide::Off, t!("Нет", "Off", ja: "オフ", pt: "Não", zh: "关闭", es: "No", de: "Aus", fr: "Non", tr: "Kapalı", tw: "關閉", ko: "끔", uk: "Вимк.").to_string()),
            (st::AutoHide::Smart, t!("Под окном", "Under windows", ja: "重なる時", pt: "Sob janelas", zh: "被遮挡时", es: "Bajo ventanas", de: "Bei Fenstern", fr: "Sous fenêtre", tr: "Pencerede", tw: "被遮擋時", ko: "창에 가릴 때", uk: "Під вікном").to_string()),
            (st::AutoHide::Always, t!("Всегда", "Always", ja: "常に", pt: "Sempre", zh: "始终", es: "Siempre", de: "Immer", fr: "Toujours", tr: "Her zaman", tw: "一律", ko: "항상", uk: "Завжди").to_string()),
        ], st::autohide_mode(), |m| {
            st::set_autohide_mode(m); // the reserved strip comes or goes with it
            relook(true);
        }),
        choice(t!("Прятать, если включено, через", "When hiding is on, hide after", ja: "自動的に隠すまでの時間", pt: "Com ocultação ativa, esconder após", zh: "启用隐藏时，延迟", es: "Con la ocultación activa, ocultar tras", de: "Wenn Ausblenden aktiv ist, ausblenden nach", fr: "Délai avant masquage automatique", tr: "Gizleme açıkken şu süre sonra gizle", tw: "啟用自動隱藏時，延遲隱藏", ko: "자동 숨김 대기 시간", uk: "Ховати, якщо ввімкнено, через"), &delays, match crate::opt(Opt::HideDelay) { 0 => 2000, v => v }, |ms| {
            crate::set_opt(Opt::HideDelay, if ms == 2000 { 0 } else { ms })
        }),
        head(t!("Размер", "Size", ja: "サイズ", pt: "Tamanho", zh: "大小", es: "Tamaño", de: "Größe", fr: "Taille", tr: "Boyut", tw: "大小", ko: "크기", uk: "Розмір")),
        choice(t!("Панель", "Bar", ja: "バー", pt: "Barra", zh: "任务栏", es: "Barra", de: "Leiste", fr: "Barre", tr: "Çubuk", tw: "工作列", ko: "작업 표시줄", uk: "Панель"), &sizes, st::bar_size(), |n| {
            st::set_bar_size(n);
            relook(true);
        }),
        toggle(t!("Длина по содержимому", "Length fits the contents", ja: "内容に合わせた幅", pt: "Comprimento conforme o conteúdo", zh: "宽度适应内容", fr: "Longueur selon le contenu", tw: "長度依內容自動調整", uk: "Довжина за вмістом"), crate::opt(Opt::FitContent) != 0, || {
            flip(Opt::FitContent);
            relook(true);
        }),
        choice(t!("Значки", "Icons", ja: "アイコン", pt: "Ícones", zh: "图标", es: "Iconos", de: "Symbole", fr: "Icônes", tr: "Simgeler", tw: "圖示", ko: "아이콘", uk: "Значки"), &icons, st::icon_size(), |v| {
            st::set_icon_size(v);
            reload_icons();
            second::invalidate();
            relook(false);
        }),
        choice(t!("Значки кнопок панели", "Taskbar button icons", ja: "タスク バーのボタン アイコン", pt: "Ícones dos botões", zh: "任务栏按钮图标", es: "Iconos de los botones", de: "Taskleistensymbole", fr: "Icônes des boutons", tr: "Görev çubuğu düğmeleri", tw: "工作列按鈕圖示", ko: "작업 표시줄 단추 아이콘", uk: "Значки кнопок панелі завдань"),
            &nav_icons, if crate::APP_ICON_SIZES.contains(&nav) { nav } else { 0 }, |v| {
                crate::set_opt(Opt::NavigationIconPx, v);
                second::invalidate();
                relook(false);
            }),
        choice(t!("Значки трея", "Tray icons", ja: "トレイ アイコン", pt: "Ícones da bandeja", zh: "托盘图标", es: "Iconos de la bandeja", de: "Infobereichsymbole", fr: "Icônes de notification", tr: "Sistem tepsisi simgeleri", tw: "系統匣圖示", ko: "트레이 아이콘", uk: "Значки трея"), &[(0u32, "16".to_string()), (18, "18".to_string()), (20, "20".to_string()), (22, "22".to_string())], crate::opt(Opt::TrayIconPx), |v| {
            crate::set_opt(Opt::TrayIconPx, v);
            second::invalidate();
            let popup = TRAYFLY.get();
            if !popup.is_null() { InvalidateRect(popup, null(), 0); }
            relook(false);
        }),
        choice(t!("Значки программ", "App icons", ja: "アプリのアイコン", pt: "Ícones dos aplicativos", zh: "应用图标", tw: "應用程式圖示", uk: "Значки програм"), &app_icons, crate::opt(Opt::AppIconPx), |v| {
            crate::set_opt(Opt::AppIconPx, v);
            reload_icons(); // loaded again at exactly the new size: a stretched icon blurs
            refresh_buttons();
            second::invalidate();
            relook(false);
        }),
        toggle(t!("Коррекция контраста значков", "Icon contrast correction", ja: "アイコンのコントラスト補正", pt: "Correção de contraste dos ícones", zh: "图标对比度校正", es: "Corrección de contraste de iconos", de: "Kontrastkorrektur für Symbole", fr: "Correction du contraste des icônes", tr: "Simge kontrast düzeltmesi", tw: "圖示對比度校正", ko: "아이콘 대비 보정", uk: "Корекція контрасту значків"), crate::opt(Opt::NoIconContrast) == 0, || {
            flip(Opt::NoIconContrast);
            second::invalidate();
            relook(false);
        }).hint(t!("Меняются только одноцветные значки", "Only single-colour icons are adjusted", ja: "単色のアイコンのみ調整します", pt: "Somente ícones de uma cor são ajustados", zh: "仅调整单色图标", tw: "僅調整單色圖示", uk: "Змінюються лише одноколірні значки")),
        choice(t!("Расстояние между значками", "Space between icons", ja: "アイコンの間隔", pt: "Espaço entre os ícones", zh: "图标间距", es: "Espacio entre iconos", de: "Abstand zwischen Symbolen", fr: "Espace entre les icônes", tr: "Simgeler arası boşluk", tw: "圖示間距", ko: "아이콘 간격", uk: "Відстань між значками"), &spacings, crate::opt(Opt::Spacing), |v| {
            crate::set_opt(Opt::Spacing, v);
            second::invalidate();
            relook(true); // a fitted bar changes length with it
        }),
        choice(t!("Уведомления приложений", "App attention", ja: "アプリの通知表示", pt: "Alertas de aplicativos", zh: "消息提醒", tw: "訊息提醒", uk: "Сповіщення програм"), &[
            (0, t!("Постоянная подсветка", "Steady", ja: "点灯", pt: "Destaque fixo", zh: "持续亮起", tw: "固定亮起", uk: "Постійне підсвічування").to_string()),
            (1, t!("Мигание", "Blink", ja: "点滅", pt: "Piscar", zh: "闪烁提醒", tw: "閃爍提醒", uk: "Блимання").to_string()),
            (2, t!("Выкл.", "Off", ja: "オフ", pt: "Desativado", zh: "完全关闭", tw: "完全關閉", uk: "Вимк.").to_string()),
        ], crate::opt(Opt::Attention), |v| crate::set_opt(Opt::Attention, v)),
        choice(t!("Метка запущенной программы", "Running app mark", ja: "実行中のアプリの印", pt: "Marca de app em execução", zh: "运行中应用的标记", tw: "執行中應用程式的標記", uk: "Позначка запущеної програми"), &[
            (0, t!("Полоска", "Pill", ja: "ピル", pt: "Pílula", zh: "短条", tw: "短條", uk: "Смужка").to_string()),
            (1, t!("Точка", "Dot", ja: "ドット", pt: "Ponto", zh: "圆点", tw: "圓點", uk: "Крапка").to_string()),
            (2, t!("Широкая", "Wide", ja: "ワイド", pt: "Larga", zh: "长条", tw: "寬條", uk: "Широка").to_string()),
            (3, t!("Нет", "None", ja: "なし", pt: "Nenhuma", zh: "无", tw: "無", uk: "Немає").to_string()),
        ], crate::opt(Opt::IndicatorStyle), |v| {
            crate::set_opt(Opt::IndicatorStyle, v);
            second::invalidate();
            relook(false);
        }),
        choice(t!("Текст", "Text", ja: "文字", pt: "Texto", zh: "文字", es: "Texto", fr: "Texte", tr: "Metin", tw: "文字", ko: "글자 크기", uk: "Текст"), &texts, match crate::opt(Opt::FontPct) { 0 => 100, p => p }, |v| {
            crate::set_opt(Opt::FontPct, if v == 100 { 0 } else { v });
            relook(false);
        }),
    ];
    if st::autohide() && !matches!(st::style(), Style::Dock | Style::Mac) {
        rows.push(toggle(t!("Floating bar", "Floating bar", ja: "フローティングバー", pt: "Barra flutuante", zh: "悬浮任务栏", fr: "Barre flottante", tw: "浮動工作列", uk: "Плавальна панель"), st::floating(), || {
            st::set_floating(!st::floating());
            relook(true);
        }));
    }
    // the floating dock works without auto-hide: windows keep the whole screen and the bar floats over them
    if !matches!(st::style(), Style::Dock | Style::Mac) && st::side() == Side::Bottom {
        rows.push(toggle(t!("Плавающий док: панель парит над окнами во весь экран", "Floating dock: the bar floats over full-screen windows", ja: "フローティングドック: 全画面ウィンドウの上にバーを浮かせる", pt: "Doca flutuante: a barra flutua sobre janelas em tela cheia", zh: "悬浮停靠栏：任务栏悬浮在占满全屏的窗口上方", es: "Dock flotante: la barra flota sobre ventanas a pantalla completa", fr: "Dock flottant : la barre flotte au-dessus des fenêtres plein écran", de: "Floating Dock: Leiste schwebt über bildfüllenden Fenstern", ko: "플로팅 도크: 전체 화면 창 위에 작업 표시줄이 떠 있음", tw: "浮動 Dock：工作列浮動於全螢幕視窗上方", uk: "Плавучий док: панель ширяє над вікнами на весь екран"), crate::opt(Opt::FloatDock) != 0, || {
            flip(Opt::FloatDock);
            relook(true);
        }));
    }
    rows
}

pub(super) unsafe fn buttons_rows() -> Vec<Row> {
    use i18n::style as st;
    let tb = |f: fn()| move || {
        f();
        relook(true);
    };
    let cpu = [
        (0, t!("Выкл.", "Off", ja: "オフ", pt: "Desligado", zh: "关", tw: "關閉", uk: "Вимк.").to_string()),
        (1, "%".to_string()),
        (2, t!("График", "Graph", ja: "グラフ", pt: "Gráfico", zh: "波形", tw: "圖表", uk: "Графік").to_string()),
    ];
    let align = [(false, t!("По центру, как в Windows 11", "Centered, like Windows 11", ja: "中央 (Windows 11 風)", pt: "No centro, como no Windows 11", zh: "居中，如同 Windows 11", es: "Al centro (Windows 11)", de: "Zentriert wie in Windows 11", fr: "Centré, comme dans Windows 11", tr: "Windows 11 gibi ortada", tw: "置中，如同 Windows 11", ko: "가운데 정렬 (Windows 11 방식)", uk: "По центру, як у Windows 11").to_string()), (true, t!("Слева, как в Windows 10", "On the left, like Windows 10", ja: "左 (Windows 10 風)", pt: "À esquerda, como no Windows 10", zh: "靠左，如同 Windows 10", es: "A la izquierda (Windows 10)", de: "Links wie in Windows 10", fr: "À gauche, comme dans Windows 10", tr: "Windows 10 gibi solda", tw: "靠左，如同 Windows 10", ko: "왼쪽 정렬 (Windows 10 방식)", uk: "Ліворуч, як у Windows 10").to_string())];
    let start = [(false, t!("Вместе с кнопками программ", "With the app buttons", ja: "アプリのボタンと一緒", pt: "Junto com os botões dos aplicativos", zh: "与应用按钮在一起", es: "Junto a los botones de las apps", de: "Zusammen mit den App-Schaltflächen", fr: "Avec les boutons des applications", tr: "Uygulama düğmeleriyle birlikte", tw: "與應用程式按鈕在一起", ko: "앱 버튼과 함께 배치", uk: "Разом із кнопками програм").to_string()), (true, t!("Отдельно, в самом углу", "On its own, in the corner", ja: "単独で隅に配置", pt: "Sozinho, no canto", zh: "单独放在角落", es: "Aparte, en la esquina", de: "Für sich, in der Ecke", fr: "À part, dans le coin", tr: "Köşede tek başına", tw: "獨立放在角落", ko: "모서리에 따로 배치", uk: "Окремо, у самому кутку").to_string())];
    vec![
        head(t!("Где стоят", "Where they sit", ja: "配置", pt: "Onde ficam", zh: "位置", es: "Dónde van", de: "Wo sie stehen", fr: "Leur position", tr: "Nerede dursunlar?", tw: "位置", ko: "배치", uk: "Де розташовані")),
        choice(t!("Кнопки программ", "App buttons", ja: "アプリのボタン", pt: "Botões dos aplicativos", zh: "应用按钮", es: "Botones de las apps", de: "App-Schaltflächen", fr: "Boutons des applications", tr: "Uygulama düğmeleri", tw: "應用程式按鈕", ko: "앱 버튼", uk: "Кнопки програм"), &align, st::align_left(), |on| {
            st::set_align_left(on);
            relook(true);
        }),
        choice(t!("Кнопка Пуск", "Start button", ja: "スタート ボタン", pt: "Botão Iniciar", zh: "开始按钮", es: "Botón Inicio", de: "Start-Schaltfläche", fr: "Bouton Démarrer", tr: "Başlat düğmesi", tw: "「開始」按鈕", ko: "시작 버튼", uk: "Кнопка «Пуск»"), &start, st::start_left(), |on| {
            st::set_start_left(on);
            relook(true);
        }),
        toggle(t!("Пуск перед поиском и задачами", "Start before Search and Task View", ja: "スタートを検索とタスク ビューの前に", pt: "Iniciar antes da Pesquisa e da Visão de Tarefas", zh: "开始按钮在搜索和任务视图之前", es: "Inicio antes de Buscar y Vista de tareas", de: "Start vor Suche und Aufgabenansicht", fr: "Démarrer avant Recherche et Affichage des tâches", tr: "Başlat, Arama ve Görev Görünümü'nden önce", tw: "「開始」按鈕位於「搜尋」和「工作檢視」之前", ko: "시작 버튼을 검색 및 작업 보기 앞에 배치", uk: "Пуск перед пошуком і завданнями"), crate::opt(Opt::StartFirst) != 0, tb(|| flip(Opt::StartFirst))),
        toggle(t!("Не группировать окна (показывать заголовки)", "Never combine taskbar buttons (show labels)", ja: "タスクバーのボタンを結合しない（ラベルを表示）", pt: "Nunca combinar botões (mostrar títulos)", zh: "从不合并任务栏按钮（显示标题）", es: "No combinar nunca los botones de la barra (mostrar etiquetas)", fr: "Ne pas combiner les boutons de la barre des tâches (afficher les libellés)", ko: "작업 표시줄 단추를 합치지 않음 (레이블 표시)", tw: "永不合併工作列按鈕（顯示標籤）", uk: "Не групувати вікна (показувати заголовки)"), crate::opt(Opt::NeverCombine) != 0, || {
            flip(Opt::NeverCombine);
            refresh_buttons();
            second::invalidate();
            relook(true);
        }),
        head(t!("Какие видны", "Which are shown", ja: "表示するボタン", pt: "Quais aparecem", zh: "显示哪些", es: "Cuáles se muestran", de: "Welche angezeigt werden", fr: "Éléments affichés", tr: "Hangileri görünsün?", tw: "顯示項目", ko: "표시할 항목", uk: "Які показувати")),
        toggle(t!("Скрывать пустую строку поиска в Пуске", "Hide the empty search box in Start", ja: "スタートの空の検索欄を隠す", pt: "Ocultar a caixa de pesquisa vazia no Iniciar", zh: "隐藏开始菜单搜索框（输入时显示）", cs: "Skrýt prázdné hledání v nabídce Start", es: "Ocultar el cuadro de búsqueda vacío en Inicio", de: "Leeres Suchfeld im Startmenü ausblenden", fr: "Masquer le champ de recherche vide dans Démarrer", tr: "Başlat'ta boş arama kutusunu gizle", tw: "隱藏開始功能表的空白搜尋框", ko: "시작 메뉴의 빈 검색 상자 숨기기", uk: "Приховувати порожній рядок пошуку в Пуску"), crate::opt(Opt::NoStartSearch) != 0, tb(|| {
            flip(Opt::NoStartSearch);
            crate::fly::invalidate();
        })),
        toggle(t!("Закреплённые приложения в меню Пуск", "Pinned apps in Start", ja: "スタートのピン留め済みアプリ", pt: "Aplicativos fixados no Iniciar", zh: "开始菜单中的固定应用", cs: "Připnuté aplikace v nabídce Start", es: "Aplicaciones ancladas en Inicio", de: "Angeheftete Apps in Start", fr: "Applications épinglées dans Démarrer", tr: "Başlat'ta sabitlenen uygulamalar", tw: "開始功能表中的釘選應用程式", ko: "시작 메뉴의 고정된 앱", uk: "Закріплені програми в меню «Пуск»"), crate::opt(Opt::NoStartPins) == 0, tb(|| {
            flip(Opt::NoStartPins);
            unsafe { crate::fly::pinned_page_option_changed() };
        })),
        toggle(t!("Поиск", "Search", ja: "検索", pt: "Pesquisa", zh: "搜索", es: "Buscar", de: "Suche", fr: "Recherche", tr: "Ara", tw: "搜尋", ko: "검색", uk: "Пошук"), crate::opt(Opt::NoSearch) == 0, tb(|| flip(Opt::NoSearch))),
        toggle(t!("Широкое поле поиска", "Wide search field", ja: "幅の広い検索ボックス", pt: "Campo de pesquisa largo", zh: "宽搜索框", es: "Campo de búsqueda ancho", de: "Breites Suchfeld", fr: "Champ de recherche large", tr: "Geniş arama alanı", tw: "寬搜尋方塊", ko: "넓은 검색창", uk: "Широке поле пошуку"), crate::opt(Opt::SearchPill) != 0, tb(|| flip(Opt::SearchPill))),
        toggle(t!("Представление задач", "Task View", ja: "タスク ビュー", pt: "Visão de Tarefas", zh: "任务视图", es: "Vista de tareas", de: "Aufgabenansicht", fr: "Affichage des tâches", tr: "Görev Görünümü", tw: "工作檢視", ko: "작업 보기", uk: "Подання завдань"), crate::opt(Opt::NoTaskView) == 0, tb(|| flip(Opt::NoTaskView))),
        toggle(t!("Кнопки перезагрузки и выключения", "Restart and shut down buttons", ja: "再起動とシャットダウンのボタン", pt: "Botões de reiniciar e desligar", zh: "重启和关机按钮", es: "Botones de reiniciar y apagar", de: "Schaltflächen für Neustart und Herunterfahren", fr: "Boutons Redémarrer et Arrêter", tr: "Yeniden başlat ve kapat düğmeleri", tw: "重新啟動與關機按鈕", ko: "다시 시작 및 종료 버튼", uk: "Кнопки перезавантаження та вимкнення"), crate::power_shown(), tb(|| crate::set_power_shown(!crate::power_shown()))),
        // six chips only fit as the buttons' first letters (full names would be over 1000 px wide at the default window width)
        choice(t!("Порядок кнопок питания", "Power button order", tw: "電源按鈕順序", zh: "电源按钮顺序", uk: "Порядок кнопок живлення"), &[
            [POW_R, POW_H, POW_S],
            [POW_R, POW_S, POW_H],
            [POW_H, POW_R, POW_S],
            [POW_H, POW_S, POW_R],
            [POW_S, POW_H, POW_R],
            [POW_S, POW_R, POW_H],
        ].into_iter().enumerate().map(|(i, ks)| {
            (i as u32, ks.iter().map(|&k| crate::power_name(k).chars().next().unwrap_or('?').to_string()).collect::<Vec<_>>().join(", "))
        }).collect::<Vec<_>>(), crate::opt(Opt::PowerOrder), |v| {
            crate::set_opt(Opt::PowerOrder, v);
            relook(true);
        }),
        toggle(t!("Баннер магазина модов в Пуске", "Mod store banner in Start", ja: "スタートの MOD ストア バナー", pt: "Faixa da loja de mods no Iniciar", zh: "开始菜单里的模组商店横幅", es: "Banner de la tienda de mods en Inicio", de: "Mod-Store-Banner im Start", fr: "Bannière de la boutique de mods dans Démarrer", tr: "Başlat'ta mod mağazası afişi", tw: "「開始」功能表中的模組商店橫幅", ko: "시작 메뉴의 모드 스토어 배너", uk: "Банер крамниці модів у Пуску"), crate::opt(Opt::NoStore) == 0, tb(|| flip(Opt::NoStore))),
        toggle(t!("Пуск плиткой, как в Windows 11", "Start as a grid, like Windows 11", ja: "スタートをグリッド表示 (Windows 11 風)", pt: "Iniciar em grade, como no Windows 11", zh: "开始菜单网格布局，如同 Windows 11", tw: "「開始」功能表以格狀顯示，如同 Windows 11", uk: "Пуск плиткою, як у Windows 11"), crate::opt(Opt::StartGrid) != 0, tb(|| flip(Opt::StartGrid))),
        choice(t!("Недавние приложения в Пуске", "Recent apps in Start", zh: "开始菜单的最近应用", tw: "開始功能表的最近應用程式", uk: "Нещодавні програми в Пуску"), &[
            (crate::StartRecentLayout::Off, t!("Выкл", "Off", zh: "关闭", tw: "關閉", uk: "Вимк").into()),
            (crate::StartRecentLayout::Horizontal, t!("Значки в ряд", "Horizontal icons", zh: "横排图标", tw: "橫排圖示", uk: "Значки в ряд").into()),
            (crate::StartRecentLayout::Vertical, t!("Список", "Vertical list", zh: "竖排列表", tw: "直向清單", uk: "Список").into()),
        ], crate::start_recent_layout(), crate::fly::set_windows_recent_layout)
            .hint(t!("Только приложения из этого меню. История очищается при выключении настройки или выходе панели.", "Only apps opened from this Start menu. Off or exiting the bar clears this session's history.", zh: "仅记录从此开始菜单打开的应用。关闭此设置或退出任务栏会清空本次记录。", tw: "僅記錄從此開始功能表開啟的應用程式。關閉此設定或結束工作列會清除這次的記錄。", uk: "Лише програми з цього меню «Пуск». Історія очищується після вимкнення параметра або виходу з панелі.")),
        // off: every shortcut of the Start menu folders, manuals and uninstallers too, as before
        toggle(t!("Список приложений как в Пуске Windows", "App list like Windows' Start", ja: "Windows のスタートと同じアプリ一覧", pt: "Lista de apps como no Iniciar do Windows", zh: "应用列表与 Windows 开始菜单一致", es: "Lista de aplicaciones como en el Inicio de Windows", de: "App-Liste wie im Windows-Start", fr: "Liste d’applications comme dans Démarrer de Windows", tr: "Windows Başlat'taki gibi uygulama listesi", tw: "應用程式清單與 Windows 開始功能表一致", ko: "Windows 시작 메뉴와 같은 앱 목록", uk: "Список програм як у меню «Пуск» Windows"), crate::opt(Opt::StartAll) == 0, tb(|| {
            flip(Opt::StartAll);
            std::thread::spawn(crate::fly::load_apps); // the list follows at once
        })),
        toggle(t!("Число непрочитанных у Discord", "Discord's unread count", ja: "Discord の未読数", pt: "Contagem de não lidas do Discord", zh: "Discord 未读数", tw: "Discord 未讀數", uk: "Кількість непрочитаних у Discord"), crate::opt(Opt::NoDiscordCount) == 0, tb(|| flip(Opt::NoDiscordCount))),
        toggle(t!("Сенсорная клавиатура", "Touch keyboard", ja: "タッチ キーボード", pt: "Teclado virtual", zh: "触摸键盘", es: "Teclado táctil", de: "Touchtastatur", fr: "Clavier tactile", tr: "Dokunmatik klavye", tw: "觸控式鍵盤", ko: "터치 키보드", uk: "Сенсорна клавіатура"), crate::opt(Opt::Keyboard) != 0, tb(|| flip(Opt::Keyboard))),
        // Windows 10's "Always show all icons" is its default, Windows 11's per-icon choices seed the list instead
        toggle(t!("Все значки трея на панели", "Every tray icon on the bar", ja: "すべてのトレイ アイコンをバーに表示", pt: "Todos os ícones da bandeja na barra", zh: "所有托盘图标都显示在任务栏上", tw: "在工作列上顯示所有系統匣圖示", uk: "Усі значки трею на панелі"), st::tray_all(), tb(|| st::set_tray_all(!st::tray_all()))),
        // this window stays one right click on the bar away
        toggle(t!("Шестерёнка", "Settings gear", ja: "設定の歯車", pt: "Engrenagem", zh: "设置齿轮", es: "Engranaje de configuración", de: "Zahnrad für Einstellungen", fr: "Engrenage des paramètres", tr: "Ayar dişlisi", tw: "設定齒輪圖示", ko: "설정 톱니바퀴", uk: "Шестірня"), crate::opt(Opt::NoGear) == 0, tb(|| flip(Opt::NoGear))).hint(t!("эти настройки есть и по ПКМ на панели", "also on right-click on the bar", ja: "バーの右クリックでも開けます", pt: "também no botão direito da barra", zh: "右键任务栏也可打开", es: "también con clic derecho en la barra", de: "auch per Rechtsklick auf die Leiste", fr: "également par clic droit sur la barre", tr: "çubuğun sağ tık menüsünde de var", tw: "在工作列上按右鍵也可開啟", ko: "작업 표시줄을 우클릭해도 열 수 있습니다", uk: "ці налаштування також є по ПКМ на панелі")),
        toggle(t!("Корзина на панели", "Recycle Bin button", ja: "ごみ箱ボタン", pt: "Botão da Lixeira", zh: "回收站按钮", es: "Botón de la Papelera", de: "Papierkorb-Schaltfläche", fr: "Bouton Corbeille", tr: "Geri Dönüşüm Kutusu düğmesi", tw: "資源回收筒按鈕", ko: "휴지통 버튼", uk: "Кошик на панелі"), crate::opt(Opt::RecycleBin) != 0, tb(|| flip(Opt::RecycleBin))),
        // the hide list is a text file: one exe name or icon GUID per line (#1214)
        Row::new(t!("Скрытые значки трея (текстовый файл)", "Hidden tray icons (text file)", ja: "非表示にするトレイ アイコン (テキスト ファイル)", pt: "Ícones da bandeja ocultos (arquivo de texto)", zh: "隐藏的托盘图标（文本文件）", es: "Iconos de bandeja ocultos (archivo de texto)", de: "Ausgeblendete Taskleistensymbole (Textdatei)", fr: "Icônes de la barre masquées (fichier texte)", tr: "Gizlenen tray simgeleri (metin dosyası)", tw: "隱藏的通知列圖示 (文字檔)", ko: "숨길 트레이 아이콘 (텍스트 파일)", uk: "Приховані значки трея (текстовий файл)"), Kind::Action, |_| edit_hide_file()).hint(t!("по одному имени программы или GUID на строку", "one exe name or GUID per line", ja: "行ごとに 1 つの exe 名または GUID", pt: "um nome exe ou GUID por linha", zh: "每行一个程序名或 GUID", es: "un nombre exe o GUID por línea", de: "ein exe-Name oder eine GUID pro Zeile", fr: "un nom exe ou un GUID par ligne", tr: "satır başına bir exe adı veya GUID", tw: "每行一個程式名稱或 GUID", ko: "줄마다 exe 이름 또는 GUID 하나", uk: "по одній назві exe або GUID на рядок")),
        head(t!("Параметры", "Settings", ja: "設定", pt: "Configurações", zh: "设置", es: "Configuración", de: "Einstellungen", fr: "Paramètres", tw: "設定", uk: "Параметри")),
        choice(t!("Win+I открывает", "Win+I opens", ja: "Win+I で開くもの", pt: "Win+I abre", zh: "Win+I 打开", es: "Win+I abre", de: "Win+I öffnet", fr: "Win+I ouvre", tw: "按下 Win+I 時開啟", uk: "Win+I відкриває"),
            &[(false, t!("Параметры WinRust", "WinRust Settings", tw: "WinRust 設定", uk: "Параметри WinRust").to_string()), (true, t!("Параметры Windows", "Windows Settings", ja: "Windows の設定", pt: "Configurações do Windows", zh: "Windows 设置", es: "Configuración de Windows", de: "Windows-Einstellungen", fr: "Paramètres Windows", tw: "Windows 設定", uk: "Параметри Windows").to_string())],
            winrust_common::settings::native(), winrust_common::settings::set_native),
        choice(t!("Сочетание Win+D (рабочий стол)", "Show desktop shortcut (Win+D)", ja: "デスクトップの表示ショートカット (Win+D)", pt: "Atalho Mostrar área de trabalho (Win+D)", zh: "显示桌面快捷键 (Win+D)", cs: "Zkratka Zobrazit plochu (Win+D)", es: "Atajo Mostrar escritorio (Win+D)", de: "Tastenkürzel Desktop anzeigen (Win+D)", fr: "Raccourci Afficher le bureau (Win+D)", tr: "Masaüstünü göster kısayolu (Win+D)", tw: "顯示桌面快速鍵 (Win+D)", ko: "바탕 화면 보기 단축키 (Win+D)", uk: "Сполучення Win+D (робочий стіл)"),
            &[(false, t!("Все мониторы", "All monitors", ja: "すべてのモニター", pt: "Todos os monitores", zh: "所有显示器", cs: "Všechny monitory", es: "Todos los monitores", de: "Alle Monitore", fr: "Tous les écrans", tr: "Tüm monitörler", tw: "所有顯示器", ko: "모든 모니터", uk: "Усі монітори").to_string()), (true, t!("Только основной монитор", "Primary monitor only", ja: "メイン モニターのみ", pt: "Apenas o monitor principal", zh: "仅主显示器", cs: "Jen hlavní monitor", es: "Solo el monitor principal", de: "Nur Hauptmonitor", fr: "Écran principal uniquement", tr: "Yalnızca ana monitör", tw: "僅主要顯示器", ko: "주 모니터만", uk: "Лише основний монітор").to_string())],
            winrust_common::desktop::primary_only(), winrust_common::desktop::set_primary_only),
        head(t!("Виджеты", "Widgets", ja: "ウィジェット", pt: "Widgets", zh: "小组件", tr: "Araçlar", tw: "小工具", ko: "위젯", uk: "Віджети")),
        choice(t!("Загрузка процессора", "Processor load", ja: "CPU 使用率", pt: "Uso do processador", zh: "处理器占用", es: "Carga del procesador", de: "Prozessorauslastung", fr: "Charge du processeur", tr: "İşlemci yükü", tw: "處理器使用率", ko: "CPU 사용량", uk: "Завантаження процесора"), &cpu, crate::opt(Opt::CpuWidget), |v| {
            crate::set_opt(Opt::CpuWidget, v);
            crate::widgets::poll();
            relook(true);
        }),
        toggle(t!("Занятая память", "Memory in use", ja: "メモリ使用率", pt: "Memória em uso", zh: "内存占用", es: "Memoria en uso", de: "Belegter Arbeitsspeicher", fr: "Mémoire utilisée", tr: "Kullanılan bellek", tw: "記憶體使用率", ko: "메모리 사용량", uk: "Зайнята пам'ять"), crate::opt(Opt::MemWidget) != 0, tb(|| {
            flip(Opt::MemWidget);
            crate::widgets::poll();
        })),
        toggle(t!("Загрузка видеокарты", "Graphics card load", ja: "GPU 使用率", pt: "Uso da placa de vídeo", zh: "显卡占用", es: "Carga de la GPU", de: "GPU-Auslastung", fr: "Charge du GPU", tr: "Ekran kartı yükü", tw: "GPU 使用率", ko: "GPU 사용량", uk: "Завантаження відеокарти"), crate::opt(Opt::GpuWidget) != 0, tb(|| {
            flip(Opt::GpuWidget);
            crate::widgets::poll();
        })),
        toggle(t!("Скорость сети", "Network speed", ja: "ネットワーク速度", pt: "Velocidade da rede", zh: "网速", es: "Velocidad de red", de: "Netzwerkgeschwindigkeit", fr: "Débit réseau", tr: "Ağ hızı", tw: "網路速度", ko: "네트워크 속도", uk: "Швидкість мережі"), crate::opt(Opt::NetWidget) != 0, tb(|| {
            flip(Opt::NetWidget);
            crate::widgets::poll();
        })),
        // compact: the two readings share one pill, CPU over RAM, instead of two pills of the row
        toggle(t!("CPU и RAM в одной кнопке", "Compact CPU and RAM", ja: "CPU と RAM を 1 枚に", pt: "CPU e RAM compactos", zh: "CPU 与 RAM 合并为一张卡片", es: "CPU y RAM compactos", de: "CPU und RAM kompakt", fr: "CPU et RAM compacts", tr: "Kompakt CPU ve RAM", tw: "CPU 與 RAM 合併為一張卡片", ko: "CPU·RAM 한 장으로", uk: "CPU і RAM в одній кнопці"), crate::opt(Opt::CompactStats) != 0, tb(|| {
            flip(Opt::CompactStats);
            crate::widgets::poll();
            relook(true);
        })).hint(t!("одна кнопка: процессор над памятью", "one pill: the processor over the memory", ja: "1 枚に: CPU の上にメモリ", pt: "um cartão: CPU sobre a memória", zh: "一张卡片：处理器在上，内存在下", es: "una tarjeta: CPU sobre la memoria", de: "eine Karte: Prozessor über dem Speicher", fr: "une carte : CPU au-dessus de la mémoire", tr: "tek kart: işlemci belleğin üstünde", tw: "一張卡片：處理器在上，記憶體在下", ko: "한 장: CPU 위, 메모리 아래", uk: "одна кнопка: процесор над пам'яттю")),
    ]
}
