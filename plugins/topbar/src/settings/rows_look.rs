//! Bar settings rows: theme/colors (section 0) and saved looks (section 1).

use super::*;

pub(super) unsafe fn theme_rows() -> Vec<Row> {
    use i18n::style::{self as st, ALL, PALS, Theme};
    let mut v = vec![head(t!("Тема", "Theme", ja: "テーマ", pt: "Tema", zh: "主题", es: "Tema", de: "Design", fr: "Thème", tr: "Tema", tw: "佈景主題", ko: "테마", uk: "Тема"))];
    if st::custom_colors().is_some() && !st::following_windows() {
        v.push(Row::new(t!("Цвета вашего вида остаются при смене темы", "Your look's colors stay on when you switch the theme", ja: "テーマを切り替えても外観の色はそのままです", pt: "As cores da sua aparência continuam ao trocar o tema", zh: "切换主题时，外观的颜色保持不变", tw: "切換佈景主題時，外觀的色彩會維持不變", uk: "Кольори вашого вигляду залишаються під час зміни теми"), Kind::Note, |_| {}));
    }
    for (k, &s) in ALL.iter().enumerate() {
        v.push(radio(style_name(s), s == style(), move || {
            st::set_style(s);
            relook(false);
        }).swatch(PALS[k].accent).hint(if s.beta() { "BETA" } else { "" }));
    }
    v.push(head(t!("Цвета поверх темы", "Colors on top of the theme", ja: "テーマの上に適用する色", pt: "Cores sobre o tema", zh: "在主题之上的颜色", es: "Colores sobre el tema", de: "Farben über dem Design", fr: "Couleurs personnalisées par-dessus le thème", tr: "Temanın üstüne renk ekle", tw: "覆蓋於佈景主題上的色彩", ko: "테마 색상 사용자 지정", uk: "Кольори поверх теми")));
    let names = [
        t!("Фон", "Background", ja: "背景", pt: "Fundo", zh: "背景", es: "Fondo", de: "Hintergrund", fr: "Arrière-plan", tr: "Arka plan", tw: "背景", ko: "배경", uk: "Тло"),
        t!("Линии и рамки", "Lines and borders", ja: "線と枠", pt: "Linhas e bordas", zh: "线条与边框", es: "Líneas y bordes", de: "Linien und Rahmen", fr: "Lignes et bordures", tr: "Çizgiler ve kenarlıklar", tw: "線條與邊框", ko: "선 및 테두리", uk: "Лінії та рамки"),
        t!("Наведение", "Hover", ja: "ホバー", pt: "Passar o mouse", zh: "悬停", es: "Al pasar el puntero", fr: "Survol", tr: "Üzerine gelince", tw: "滑鼠懸停", ko: "마우스를 올렸을 때", uk: "Наведення"),
        t!("Нажатие и выбранное", "Pressed and selected", ja: "押下中と選択中", pt: "Pressionado e selecionado", zh: "按下和选中", es: "Presionado y seleccionado", de: "Gedrückt und ausgewählt", fr: "Enfoncé et sélectionné", tr: "Basılı ve seçili", tw: "按下與選取", ko: "눌림 및 선택", uk: "Натиснуте та вибране"),
        t!("Акцент", "Accent", ja: "アクセント", pt: "Destaque", zh: "强调色", es: "Énfasis", de: "Akzent", fr: "Accentuation", tr: "Vurgu", tw: "強調色", ko: "강조색", uk: "Акцент"),
        t!("Текст", "Text", ja: "テキスト", pt: "Texto", zh: "文本", es: "Texto", fr: "Texte", tr: "Metin", tw: "文字", ko: "글자 크기", uk: "Текст"),
        t!("Второстепенный текст", "Secondary text", ja: "補助テキスト", pt: "Texto secundário", zh: "次要文本", es: "Texto secundario", de: "Sekundärer Text", fr: "Texte secondaire", tr: "İkincil metin", tw: "次要文字", ko: "보조 텍스트", uk: "Другорядний текст"),
    ];
    let cur = st::custom_colors().unwrap_or([u32::MAX; 7]);
    let p = st::pal();
    let now = [p.bg, p.line, p.hover, p.active, p.accent, p.text, p.dim]; // what is shown now: the dialog starts there
    for (i, n) in names.into_iter().enumerate() {
        let mine = if cur[i] != u32::MAX { t!("свой", "custom", ja: "カスタム", pt: "personalizada", zh: "自定义", es: "personalizado", de: "eigene", fr: "personnalisé", tr: "özel", tw: "自訂", ko: "사용자 지정", uk: "власний") } else { "" };
        v.push(Row::new(n, Kind::Action, move |_| pick_color(i, now[i])).swatch(now[i]).hint(mine));
    }
    v.push(Row::new(t!("Вернуть цвета темы", "Back to the theme's colors", ja: "テーマの色に戻す", pt: "Voltar às cores do tema", zh: "恢复主题颜色", es: "Volver a los colores del tema", de: "Zurück zu den Farben des Designs", fr: "Rétablir les couleurs du thème", tr: "Temanın renklerine dön", tw: "還原為佈景主題色彩", ko: "테마 색상으로 되돌리기", uk: "Повернути кольори теми"), Kind::Danger, |_| {
        st::reset_custom();
        relook(false);
    }));
    v.push(head(t!("Прозрачность", "Transparency", ja: "透明度", pt: "Transparência", zh: "透明度", es: "Transparencia", de: "Transparenz", fr: "Transparence", tr: "Saydamlık", tw: "透明度", ko: "투명도", uk: "Прозорість")));
    let opts: Vec<_> = st::OPACITIES.into_iter().map(|v| (v, pct(v))).collect();
    v.push(choice(t!("Непрозрачность панели", "Bar opacity", ja: "バーの不透明度", pt: "Opacidade da barra", zh: "任务栏不透明度", es: "Opacidad de la barra", de: "Deckkraft der Leiste", fr: "Opacité de la barre", tr: "Çubuk opaklığı", tw: "工作列不透明度", ko: "작업 표시줄 불투명도", uk: "Непрозорість панелі"), &opts, st::bar_opacity(), |v| {
        st::set_bar_opacity(v);
        relook(false);
    }));
    v.push(toggle(t!("Прозрачный фон превью окон", "Transparent preview background", ja: "プレビューの背景を透過", pt: "Fundo transparente nas prévias", zh: "透明预览背景", tw: "視窗預覽透明背景", uk: "Прозорий фон попереднього перегляду вікон"), opt(Opt::PreviewGlass) != 0, || flip(Opt::PreviewGlass)));
    v
}

pub(super) unsafe fn saved_looks_rows() -> Vec<Row> {
    use i18n::style::{self as st, ALL, PALS, Theme};
    let list = st::themes();
    let now = Theme::current("");
    let mut v = vec![head(if list.is_empty() { t!("Пока пусто: настройте вид и сохраните", "None yet: set up a look and save it", ja: "まだありません: 外観を設定して保存してください", pt: "Nenhum ainda: monte uma aparência e salve", zh: "暂无：设置好外观后保存", es: "Ninguna todavía: crea una apariencia y guárdala", de: "Noch keine: Gestalten Sie ein Design und speichern Sie es", fr: "Aucune pour le moment : configurez une apparence et enregistrez-la", tr: "Henüz yok: bir görünüm ayarla ve kaydet", tw: "尚無外觀：設定好外觀後即可儲存", ko: "저장된 모양이 없습니다. 모양을 설정한 뒤 저장하세요.", uk: "Поки що порожньо: налаштуйте вигляд і збережіть") } else { t!("Мои виды", "My looks", ja: "マイ外観", pt: "Minhas aparências", zh: "我的外观", es: "Mis aspectos", de: "Meine Designs", fr: "Mes apparences", tr: "Görünümlerim", tw: "我的外觀", ko: "내 모양", uk: "Мої вигляди") })];
    let active = active_look(&list, &now);
    for (k, th) in list.iter().enumerate() {
        let accent = if th.colors[4] != u32::MAX { th.colors[4] } else { PALS[ALL.iter().position(|&s| s == th.style).unwrap_or(0)].accent };
        let same = active == Some(k);
        let hint = if same && th.style != now.style {
            tf!("{} (сейчас {})", "{} (now {})", ja: "{} (現在 {})", pt: "{} (agora {})", zh: "{}（当前 {}）", tw: "{}（目前為 {}）", uk: "{} (зараз {})", style_name(th.style), style_name(now.style))
        } else {
            style_name(th.style).to_string()
        };
        let name = th.name.clone();
        v.push(radio(th.name.clone(), same, move || {
            if let Some(t) = st::themes().get(k) {
                t.apply();
                ACTIVE_LOOK.with(|a| *a.borrow_mut() = Some(name.clone()));
                relook(false);
            }
        }).swatch(accent).hint(hint));
    }
    // Follow Windows: one saved look for the light app mode, one for the dark; a click takes the next one
    if !list.is_empty() {
        let names = st::windows_looks();
        v.push(head(t!("Как в Windows", "Follow Windows", ja: "Windows に合わせる", pt: "Seguir o Windows", zh: "跟随 Windows", tw: "跟隨 Windows", uk: "Як у Windows")));
        for light in [true, false] {
            let label = if light { t!("Светлый", "Light", ja: "ライト", pt: "Claro", zh: "浅色", tw: "淺色", uk: "Світлий") } else { t!("Тёмный", "Dark", ja: "ダーク", pt: "Escuro", zh: "深色", tw: "深色", uk: "Темний") };
            let cur = if light { &names.light } else { &names.dark };
            let hint = if cur.is_empty() { t!("Выбрать…", "Choose…", ja: "選択…", pt: "Escolher…", zh: "选择…", tw: "選擇…", uk: "Вибрати…").to_string() } else { cur.clone() };
            v.push(Row::new(label, Kind::Action, move |_| {
                let list = st::themes();
                let mut names = st::windows_looks();
                let slot = if light { &mut names.light } else { &mut names.dark };
                let next = list.iter().position(|t| t.name == *slot).map_or(0, |i| (i + 1) % list.len().max(1));
                if let Some(t) = list.get(next) {
                    *slot = t.name.clone();
                    let _ = st::set_windows_looks(&names);
                    relook(true);
                }
            }).hint(hint));
        }
        if names != st::WindowsLooks::default() {
            v.push(Row::new(t!("Использовать постоянный вид", "Use the fixed look", ja: "固定の外観を使う", pt: "Usar aparência fixa", zh: "恢复固定外观", tw: "改用單一外觀", uk: "Використовувати постійний вигляд"), Kind::Action, |_| {
                let _ = st::set_windows_looks(&Default::default());
                relook(true);
            }));
        }
    }
    if !list.is_empty() {
        v.push(head("")); // the button on a card of its own
    }
    v.push(Row::new(t!("Запомнить то, что сейчас на экране", "Save what is on screen now", ja: "今の外観を保存", pt: "Salvar o que está na tela agora", zh: "保存当前外观", es: "Guardar lo que se ve ahora", de: "Aktuelle Ansicht speichern", fr: "Enregistrer l’apparence actuelle", tr: "Ekrandaki görünümü kaydet", tw: "儲存目前畫面外觀", ko: "현재 모양 저장", uk: "Зберегти те, що зараз на екрані"), Kind::Action, |_| {
        let mut list = st::themes();
        let name = |n: usize| tf!("Шаблон {}", "Template {}", ja: "テンプレート {}", pt: "Modelo {}", zh: "模板 {}", es: "Plantilla {}", de: "Vorlage {}", fr: "Modèle {}", tr: "Şablon {}", tw: "範本 {}", ko: "테마 {}", uk: "Шаблон {}", n);
        let n = (1..).find(|&n| !list.iter().any(|t| t.name == name(n))).unwrap_or(1);
        list.push(Theme::current(&name(n)));
        st::save_themes(&list);
    }));
    v.push(Row::new(t!("Сохранить виды в файл…", "Export the looks to a file…", ja: "外観をファイルに書き出す…", pt: "Exportar as aparências para um arquivo…", zh: "将外观导出到文件…", es: "Exportar los aspectos a un archivo…", de: "Designs in eine Datei exportieren…", fr: "Exporter les apparences vers un fichier…", tr: "Görünümleri bir dosyaya aktar…", tw: "將外觀匯出到檔案…", ko: "모양을 파일로 내보내기…", uk: "Зберегти вигляди у файл…"), Kind::Action, |_| {
        export_looks();
    }));
    v.push(Row::new(t!("Добавить виды из файла…", "Import looks from a file…", ja: "外観をファイルから読み込む…", pt: "Importar aparências de um arquivo…", zh: "从文件导入外观…", es: "Importar aspectos de un archivo…", de: "Designs aus einer Datei importieren…", fr: "Importer des apparences depuis un fichier…", tr: "Görünümleri bir dosyadan al…", tw: "從檔案匯入外觀…", ko: "파일에서 모양 가져오기…", uk: "Імпортувати вигляди з файлу…"), Kind::Action, |_| {
        import_looks();
    }));
    // every saved look has its own Share, Rename and Delete chips; Import and Rename open a text box in the row itself
    let field = FIELD.with(|f| f.borrow().clone());
    let field_hint = |f: &Field| -> String {
        if !f.error.is_empty() {
            f.error.clone()
        } else if f.mode == FieldMode::Import {
            t!("Вставьте код (Ctrl+V), Enter: импорт, Esc: отмена", "Paste the code (Ctrl+V), Enter: import, Esc: cancel", ja: "コードを貼り付け (Ctrl+V)、Enter: インポート、Esc: キャンセル", pt: "Cole o código (Ctrl+V), Enter: importar, Esc: cancelar", zh: "粘贴代码（Ctrl+V），Enter 导入，Esc 取消", tw: "貼上代碼（Ctrl+V），Enter：匯入，Esc：取消", uk: "Вставте код (Ctrl+V), Enter: імпорт, Esc: скасувати").to_string()
        } else {
            t!("Enter: сохранить, Esc: отмена", "Enter: save, Esc: cancel", ja: "Enter: 保存、Esc: キャンセル", pt: "Enter: salvar, Esc: cancelar", zh: "Enter 保存，Esc 取消", tw: "Enter：儲存，Esc：取消", uk: "Enter: зберегти, Esc: скасувати").to_string()
        }
    };
    match &field {
        Some(f) if f.mode == FieldMode::Import => {
            v.push(Row::new(f.text.clone(), Kind::Field, |_| {}).hint(field_hint(f)));
        }
        _ => {
            v.push(Row::new(t!("Импортировать вид из кода", "Import a look from code", ja: "コードから外観をインポート", pt: "Importar aparência de um código", zh: "从代码导入外观", tw: "從代碼匯入外觀", uk: "Імпортувати вигляд із коду"), Kind::Action, |_| open_field(FieldMode::Import, String::new())));
        }
    }
    if !list.is_empty() {
        v.push(head(t!("Мои виды: поделиться, переименовать, удалить", "My looks: share, rename, delete", ja: "マイ外観: 共有・名前の変更・削除", pt: "Minhas aparências: compartilhar, renomear, excluir", zh: "我的外观：分享、重命名、删除", tw: "我的外觀：分享、重新命名、刪除", uk: "Мої вигляди: поділитися, перейменувати, видалити")));
        let now = Theme::current("");
        let active = active_look(&list, &now);
        for (k, th) in list.iter().enumerate() {
            if let Some(f) = field.as_ref().filter(|f| f.mode == FieldMode::Rename(k)) {
                v.push(Row::new(f.text.clone(), Kind::Field, |_| {}).hint(field_hint(f)));
                continue;
            }
            let accent = if th.colors[4] != u32::MAX { th.colors[4] } else { PALS[ALL.iter().position(|&s| s == th.style).unwrap_or(0)].accent };
            let chips = vec![
                t!("Поделиться", "Share", ja: "共有", pt: "Compartilhar", zh: "分享", tw: "分享", uk: "Поділитися").to_string(),
                t!("Переименовать", "Rename", ja: "名前を変更", pt: "Renomear", zh: "重命名", tw: "重新命名", uk: "Перейменувати").to_string(),
                t!("Удалить", "Delete", ja: "削除", pt: "Excluir", zh: "删除", tw: "刪除", uk: "Видалити").to_string(),
            ];
            let (name, style) = (th.name.clone(), style_name(th.style));
            let on = active == Some(k);
            let hint = if COPIED.get() == Some(k) {
                t!("Скопировано", "Copied", ja: "コピーしました", pt: "Copiado", zh: "已复制", tw: "已複製", uk: "Скопійовано").to_string()
            } else if on && th.style != now.style {
                tf!("{} (сейчас {})", "{} (now {})", ja: "{} (現在 {})", pt: "{} (agora {})", zh: "{}（当前 {}）", tw: "{}（目前為 {}）", uk: "{} (зараз {})", style, style_name(now.style))
            } else {
                style.to_string()
            };
            v.push(Row::new(th.name.clone(), Kind::Choice(chips, None), move |opt| match opt {
                0 => {
                    if let Some(mut t) = st::themes().get(k).cloned() {
                        // the code carries the base theme that is on screen now, so the receiver matches
                        let cur = Theme::current("");
                        if look_is_on(&t, &cur) {
                            t.style = cur.style;
                        }
                        if super::hist::set_text(WIN.get(), &t.share_code()) {
                            COPIED.set(Some(k));
                        }
                    }
                }
                1 => open_field(FieldMode::Rename(k), name.clone()),
                2 => {
                    let mut list = st::themes();
                    if k < list.len() {
                        list.remove(k);
                        st::save_themes(&list);
                        relook(false);
                    }
                    COPIED.set(None);
                }
                _ => {}
            }).swatch(accent).hint(hint));
        }
    }
    v
}
