//! Backend-side strings (tray menu, window titles, native toasts) in the 14 UI languages. Everything
//! else is localized in the webviews (`src/i18n/translations.ts`); keep the two in sync when wording
//! changes. The table is `[[&str; TEXTS]; LANGS]`: a missing translation does not compile.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Fr,
    En,
    Es,
    De,
    Tr,
    Ar,
    Ja,
    Pt,
    It,
    Ru,
    Ko,
    Zh,
    Nl,
    Fa,
}

/// Settings codes (`Settings.language`), same order as `Lang`.
const CODES: [&str; 14] = ["fr", "en", "es", "de", "tr", "ar", "ja", "pt", "it", "ru", "ko", "zh", "nl", "fa"];
const LANGS: [Lang; 14] = [Lang::Fr, Lang::En, Lang::Es, Lang::De, Lang::Tr, Lang::Ar, Lang::Ja, Lang::Pt, Lang::It, Lang::Ru, Lang::Ko, Lang::Zh, Lang::Nl, Lang::Fa];

impl Lang {
    /// Case-insensitive like the UI's `normalizeLang`; French for anything unknown.
    pub fn parse(code: &str) -> Lang {
        CODES.iter().position(|c| c.eq_ignore_ascii_case(code)).map_or(Lang::Fr, |i| LANGS[i])
    }
}

/// The settings code for a language tag such as "en-US", "pt_BR.UTF-8" or "zh-Hans": English when Zima doesn't
/// speak it.
pub fn code_for_tag(tag: &str) -> &'static str {
    let base = tag.split(['-', '_', '.']).next().unwrap_or_default();
    CODES.iter().copied().find(|c| c.eq_ignore_ascii_case(base)).unwrap_or("en")
}

/// A fresh install speaks the system's language (Windows display language; `LANG` elsewhere), English otherwise.
pub fn system_language() -> &'static str {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
        let lang = unsafe { GetUserDefaultUILanguage() };
        let mut buf = [0u16; 85];
        let n = unsafe { LCIDToLocaleName(lang as u32, Some(&mut buf), 0) };
        if n > 1 {
            return code_for_tag(&String::from_utf16_lossy(&buf[..(n as usize - 1)]));
        }
        "en"
    }
    #[cfg(not(windows))]
    {
        let tag = std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")).unwrap_or_default();
        code_for_tag(&tag)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Text {
    TraySettings,
    TrayAddWidgets,
    TrayRestore,
    TrayRestoreQuit,
    PickerTitle,
    SettingsTitle,
    ToastTaskbarRestored,
    ToastTaskbarRestoredSub,
    /// `{name}` is a paired device.
    LinkClipboardFrom,
    LinkFileFrom,
    LinkPaired,
    LinkRing,
    /// `{version}`: a newer Zima the automatic check found.
    UpdateTitle,
    UpdateBody,
}

/// One row per `Lang`, one column per `Text`, in declaration order.
const TABLE: [[&str; 14]; 14] = [
    // fr
    [
        "Paramètres…",
        "Ajouter des widgets…",
        "Restaurer la barre des tâches",
        "Restaurer la barre des tâches et quitter",
        "Ajouter des widgets",
        "Paramètres Zima",
        "Barre des tâches Windows restaurée",
        "Ctrl + Alt + Maj + R · Zima reste ouvert",
        "Presse-papiers de {name}",
        "{name} a envoyé un fichier",
        "{name} est associé",
        "{name} cherche cet ordinateur",
        "Zima {version} est disponible",
        "Ouvrez les Paramètres et cliquez sur le bouton de mise à jour à côté de la version.",
    ],
    // en
    [
        "Settings…",
        "Add Widgets…",
        "Restore Windows Taskbar",
        "Restore Windows Taskbar & Quit",
        "Add Widgets",
        "Zima Settings",
        "Windows taskbar restored",
        "Ctrl + Alt + Shift + R · Zima keeps running",
        "Clipboard from {name}",
        "{name} sent a file",
        "{name} is paired",
        "{name} is looking for this computer",
        "Zima {version} is available",
        "Open Settings and click the update button next to the version to install it.",
    ],
    // es
    [
        "Configuración…",
        "Añadir widgets…",
        "Restaurar la barra de tareas",
        "Restaurar la barra de tareas y salir",
        "Añadir widgets",
        "Configuración de Zima",
        "Barra de tareas de Windows restaurada",
        "Ctrl + Alt + Mayús + R · Zima sigue abierto",
        "Portapapeles de {name}",
        "{name} envió un archivo",
        "{name} está vinculado",
        "{name} está buscando este ordenador",
        "Zima {version} está disponible",
        "Abre Ajustes y pulsa el botón de actualizar junto a la versión para instalarla.",
    ],
    // de
    [
        "Einstellungen…",
        "Widgets hinzufügen…",
        "Taskleiste wiederherstellen",
        "Taskleiste wiederherstellen und beenden",
        "Widgets hinzufügen",
        "Zima-Einstellungen",
        "Windows-Taskleiste wiederhergestellt",
        "Strg + Alt + Umschalt + R · Zima läuft weiter",
        "Zwischenablage von {name}",
        "{name} hat eine Datei gesendet",
        "{name} ist gekoppelt",
        "{name} sucht diesen Computer",
        "Zima {version} ist verfügbar",
        "Öffne die Einstellungen und klicke neben der Version auf die Aktualisieren-Taste.",
    ],
    // tr
    [
        "Ayarlar…",
        "Widget ekle…",
        "Görev çubuğunu geri yükle",
        "Görev çubuğunu geri yükle ve çık",
        "Widget ekle",
        "Zima Ayarları",
        "Windows görev çubuğu geri yüklendi",
        "Ctrl + Alt + Shift + R · Zima çalışmaya devam ediyor",
        "{name} cihazından pano",
        "{name} bir dosya gönderdi",
        "{name} eşlendi",
        "{name} bu bilgisayarı arıyor",
        "Zima {version} hazır",
        "Ayarlar'ı açın ve yüklemek için sürümün yanındaki güncelle düğmesine tıklayın.",
    ],
    // ar
    [
        "الإعدادات…",
        "إضافة أدوات…",
        "استعادة شريط المهام",
        "استعادة شريط المهام والخروج",
        "إضافة أدوات",
        "إعدادات Zima",
        "تمت استعادة شريط مهام Windows",
        "Ctrl + Alt + Shift + R · يبقى Zima قيد التشغيل",
        "الحافظة من {name}",
        "أرسل {name} ملفًا",
        "تم ربط {name}",
        "{name} يبحث عن هذا الحاسوب",
        "Zima {version} متاح",
        "افتح الإعدادات وانقر زر التحديث بجانب الإصدار لتثبيته.",
    ],
    // ja
    [
        "設定…",
        "ウィジェットを追加…",
        "タスクバーを元に戻す",
        "タスクバーを元に戻して終了",
        "ウィジェットを追加",
        "Zima の設定",
        "Windows のタスクバーを元に戻しました",
        "Ctrl + Alt + Shift + R · Zima は動作を続けます",
        "{name} からのクリップボード",
        "{name} がファイルを送信しました",
        "{name} をペアリングしました",
        "{name} がこのコンピューターを探しています",
        "Zima {version} が利用可能です",
        "設定を開き、バージョンの横にある更新ボタンを押してインストールしてください。",
    ],
    // pt (Brasil)
    [
        "Configurações…",
        "Adicionar widgets…",
        "Restaurar a barra de tarefas",
        "Restaurar a barra de tarefas e sair",
        "Adicionar widgets",
        "Configurações do Zima",
        "Barra de tarefas do Windows restaurada",
        "Ctrl + Alt + Shift + R · O Zima continua aberto",
        "Área de transferência de {name}",
        "{name} enviou um arquivo",
        "{name} está emparelhado",
        "{name} está procurando este computador",
        "Zima {version} está disponível",
        "Abra as Configurações e clique no botão de atualizar ao lado da versão para instalar.",
    ],
    // it
    [
        "Impostazioni…",
        "Aggiungi widget…",
        "Ripristina la barra delle applicazioni",
        "Ripristina la barra delle applicazioni ed esci",
        "Aggiungi widget",
        "Impostazioni di Zima",
        "Barra delle applicazioni ripristinata",
        "Ctrl + Alt + Maiusc + R · Zima resta aperto",
        "Appunti da {name}",
        "{name} ha inviato un file",
        "{name} è abbinato",
        "{name} sta cercando questo computer",
        "Zima {version} è disponibile",
        "Apri le Impostazioni e fai clic sul pulsante di aggiornamento accanto alla versione.",
    ],
    // ru
    [
        "Параметры…",
        "Добавить виджеты…",
        "Восстановить панель задач",
        "Восстановить панель задач и выйти",
        "Добавить виджеты",
        "Параметры Zima",
        "Панель задач Windows восстановлена",
        "Ctrl + Alt + Shift + R · Zima продолжает работать",
        "Буфер обмена с {name}",
        "{name} отправил файл",
        "{name} связано",
        "{name} ищет этот компьютер",
        "Доступна Zima {version}",
        "Откройте Настройки и нажмите кнопку обновления рядом с версией, чтобы установить.",
    ],
    // ko
    [
        "설정…",
        "위젯 추가…",
        "작업 표시줄 복원",
        "작업 표시줄 복원 후 종료",
        "위젯 추가",
        "Zima 설정",
        "Windows 작업 표시줄이 복원되었습니다",
        "Ctrl + Alt + Shift + R · Zima는 계속 실행됩니다",
        "{name}의 클립보드",
        "{name}에서 파일을 보냈습니다",
        "{name} 페어링됨",
        "{name}에서 이 컴퓨터를 찾고 있습니다",
        "Zima {version} 사용 가능",
        "설정을 열고 버전 옆의 업데이트 버튼을 눌러 설치하세요.",
    ],
    // zh (简体)
    [
        "设置…",
        "添加小组件…",
        "还原任务栏",
        "还原任务栏并退出",
        "添加小组件",
        "Zima 设置",
        "已还原 Windows 任务栏",
        "Ctrl + Alt + Shift + R · Zima 仍在运行",
        "来自 {name} 的剪贴板",
        "{name} 发送了一个文件",
        "{name} 已配对",
        "{name} 正在查找这台电脑",
        "Zima {version} 已可用",
        "打开设置，点击版本号旁的更新按钮即可安装。",
    ],
    // nl
    [
        "Instellingen…",
        "Widgets toevoegen…",
        "Taakbalk terugzetten",
        "Taakbalk terugzetten en afsluiten",
        "Widgets toevoegen",
        "Instellingen van Zima",
        "Windows-taakbalk teruggezet",
        "Ctrl + Alt + Shift + R · Zima blijft actief",
        "Klembord van {name}",
        "{name} heeft een bestand gestuurd",
        "{name} is gekoppeld",
        "{name} zoekt deze computer",
        "Zima {version} is beschikbaar",
        "Open Instellingen en klik op de updateknop naast de versie om te installeren.",
    ],
    // fa
    [
        "تنظیمات…",
        "افزودن ابزارک‌ها…",
        "بازیابی نوار وظیفه ویندوز",
        "بازیابی نوار وظیفه ویندوز و خروج",
        "افزودن ابزارک‌ها",
        "تنظیمات Zima",
        "نوار وظیفه ویندوز بازیابی شد",
        "Ctrl + Alt + Shift + R · Zima باز می‌ماند",
        "کلیپ‌بورد از {name}",
        "{name} یک فایل فرستاد",
        "{name} جفت شد",
        "{name} دنبال این رایانه است",
        "Zima {version} در دسترس است",
        "تنظیمات را باز کنید و برای نصب، دکمهٔ به‌روزرسانی کنار نسخه را بزنید.",
    ],
];

pub fn tr(lang: Lang, text: Text) -> &'static str {
    TABLE[lang as usize][text as usize]
}

/// The notification for a newer version: (title, body).
pub fn update_available(lang: Lang, version: &str) -> (String, String) {
    (tr(lang, Text::UpdateTitle).replace("{version}", version), tr(lang, Text::UpdateBody).to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn system_tags_map_to_zima_languages_or_english() {
        assert_eq!(super::code_for_tag("en-US"), "en");
        assert_eq!(super::code_for_tag("fr-FR"), "fr");
        assert_eq!(super::code_for_tag("pt_BR.UTF-8"), "pt");
        assert_eq!(super::code_for_tag("zh-Hans-CN"), "zh");
        assert_eq!(super::code_for_tag("yo-NG"), "en");
        assert_eq!(super::code_for_tag(""), "en");
        assert_eq!(super::code_for_tag("C.UTF-8"), "en");
    }

    use super::*;

    const TEXTS: [Text; 12] = [
        Text::TraySettings,
        Text::TrayAddWidgets,
        Text::TrayRestore,
        Text::TrayRestoreQuit,
        Text::PickerTitle,
        Text::SettingsTitle,
        Text::ToastTaskbarRestored,
        Text::ToastTaskbarRestoredSub,
        Text::LinkClipboardFrom,
        Text::LinkFileFrom,
        Text::LinkPaired,
        Text::LinkRing,
    ];

    #[test]
    fn every_ui_language_parses_and_french_is_the_default() {
        for (i, code) in CODES.iter().enumerate() {
            assert_eq!(Lang::parse(code), LANGS[i]);
            assert_eq!(LANGS[i] as usize, i, "LANGS out of order at {code}");
        }
        assert_eq!(Lang::parse("EN"), Lang::En);
        assert_eq!(Lang::parse("de"), Lang::De);
        assert_eq!(Lang::parse(""), Lang::Fr);
        assert_eq!(Lang::parse("xx"), Lang::Fr);
    }

    #[test]
    fn every_language_has_every_string() {
        for lang in LANGS {
            for text in TEXTS {
                assert!(!tr(lang, text).trim().is_empty(), "{lang:?} {text:?} is empty");
            }
            // The hotkey hint keeps the shortcut; Zima stays a brand name everywhere.
            assert!(tr(lang, Text::ToastTaskbarRestoredSub).contains("R ·"));
            assert!(tr(lang, Text::SettingsTitle).contains("Zima"));
        }
    }

    /// `"key": "value"` pairs of one TS object literal starting at `start` and ending at the first
    /// line that is just `}` / `};` (values keep their TS escapes; only keys and `{placeholders}` matter).
    fn pairs(src: &str, start: &str) -> Vec<(String, String)> {
        let from = src.find(start).unwrap_or_else(|| panic!("{start} not found")) + start.len();
        let body = &src[from..from + src[from..].find("\n}").expect("object end")];
        let mut strings = Vec::new(); // (literal, followed by ':')
        let mut chars = body.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if c != '"' {
                continue;
            }
            let mut end = i + 1;
            while let Some((j, c)) = chars.next() {
                end = j;
                if c == '\\' {
                    chars.next();
                } else if c == '"' {
                    break;
                }
            }
            let colon = body[end + 1..].trim_start().starts_with(':');
            strings.push((body[i + 1..end].to_string(), colon));
        }
        let mut out = Vec::new();
        let mut it = strings.into_iter();
        while let Some((s, colon)) = it.next() {
            if colon {
                out.push((s, it.next().expect("value").0));
            }
        }
        out
    }

    fn placeholders(v: &str) -> Vec<&str> {
        let mut out: Vec<&str> = v
            .match_indices('{')
            .filter_map(|(i, _)| {
                let rest = &v[i + 1..];
                let end = rest.find('}')?;
                let name = &rest[..end];
                (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some(name)
            })
            .collect();
        out.sort_unstable();
        out
    }

    #[test]
    fn every_ui_language_has_every_key_with_the_same_placeholders() {
        let base = include_str!("../../src/i18n/translations.ts");
        let en = pairs(base, "const en = {");
        assert!(en.len() > 800, "only {} English keys parsed", en.len());
        let locales = [
            ("fr", pairs(base, "const fr: Dictionary = {")),
            ("es", pairs(include_str!("../../src/i18n/locales/es.ts"), "= {")),
            ("de", pairs(include_str!("../../src/i18n/locales/de.ts"), "= {")),
            ("tr", pairs(include_str!("../../src/i18n/locales/tr.ts"), "= {")),
            ("ar", pairs(include_str!("../../src/i18n/locales/ar.ts"), "= {")),
            ("ja", pairs(include_str!("../../src/i18n/locales/ja.ts"), "= {")),
            ("pt", pairs(include_str!("../../src/i18n/locales/pt.ts"), "= {")),
            ("it", pairs(include_str!("../../src/i18n/locales/it.ts"), "= {")),
            ("ru", pairs(include_str!("../../src/i18n/locales/ru.ts"), "= {")),
            ("ko", pairs(include_str!("../../src/i18n/locales/ko.ts"), "= {")),
            ("zh", pairs(include_str!("../../src/i18n/locales/zh.ts"), "= {")),
            ("nl", pairs(include_str!("../../src/i18n/locales/nl.ts"), "= {")),
            ("fa", pairs(include_str!("../../src/i18n/locales/fa.ts"), "= {")),
        ];
        assert_eq!(locales.len() + 1, CODES.len(), "a UI language has no dictionary here");
        let en_map: std::collections::HashMap<_, _> = en.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        for (lang, dict) in &locales {
            let mut seen = std::collections::HashSet::new();
            for (k, v) in dict {
                assert!(seen.insert(k.as_str()), "{lang}: duplicate key {k}");
                let en_v = en_map.get(k.as_str()).unwrap_or_else(|| panic!("{lang}: unknown key {k}"));
                assert!(!v.trim().is_empty(), "{lang}: {k} is empty");
                assert_eq!(placeholders(v), placeholders(en_v), "{lang}: {k} placeholders differ");
            }
            let missing: Vec<_> = en.iter().map(|(k, _)| k.as_str()).filter(|k| !seen.contains(k)).collect();
            assert!(missing.is_empty(), "{lang}: missing {missing:?}");
        }
        assert_eq!(placeholders("Hi {name}, {n} × {w}"), ["n", "name", "w"]);
    }

    #[test]
    fn tray_strings_switch_with_the_language() {
        assert_eq!(tr(Lang::Fr, Text::TrayRestoreQuit), "Restaurer la barre des tâches et quitter");
        assert_eq!(tr(Lang::En, Text::TrayRestoreQuit), "Restore Windows Taskbar & Quit");
        assert_eq!(tr(Lang::De, Text::TraySettings), "Einstellungen…");
        assert_ne!(tr(Lang::Fr, Text::TraySettings), tr(Lang::En, Text::TraySettings));
    }
}
