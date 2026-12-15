// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! The launcher's languages — the same six the trainer's menu speaks:
//! English, French, Spanish, Turkish, Simplified and Traditional
//! Chinese, with the same settings keys so a pick feels familiar
//! everywhere. English unless the user picks otherwise.

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::log_path;

/// The languages the launcher speaks, in the dropdown's order — the
/// trainer menu's order, so the two never disagree.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En = 0,
    Fr = 1,
    Es = 2,
    Tr = 3,
    Zh = 4,
    ZhHant = 5,
}

/// The languages' count — the dropdown's rows.
pub const COUNT: usize = 6;

/// Each language's name in its own tongue, in the dropdown's order.
pub const NAMES: [&str; COUNT] =
    ["English", "Français", "Español", "Türkçe", "简体中文", "繁體中文"];

/// The persistence keys — the trainer menu's own, so the two files
/// could even be merged one day without a migration.
const KEYS: [&str; COUNT] = ["en", "fr", "es", "tr", "zh", "zh-tw"];

static LANG: AtomicUsize = AtomicUsize::new(usize::MAX);

/// The language file sits beside the install note and the log.
fn lang_path() -> std::path::PathBuf {
    log_path()
        .parent()
        .map(|dir| dir.join("injector-lang.txt"))
        .unwrap_or_else(|| std::path::PathBuf::from("injector-lang.txt"))
}

/// The index's language.
pub fn at(index: usize) -> Lang {
    match index {
        1 => Lang::Fr,
        2 => Lang::Es,
        3 => Lang::Tr,
        4 => Lang::Zh,
        5 => Lang::ZhHant,
        _ => Lang::En,
    }
}

/// The picked language's index: the file's word wins; without one,
/// Windows' own UI language decides.
pub fn index() -> usize {
    let cached = LANG.load(Ordering::Relaxed);
    if cached != usize::MAX {
        return cached;
    }
    // English unless the user picked otherwise — the file is the only vote.
    let index = std::fs::read_to_string(lang_path())
        .ok()
        .and_then(|v| KEYS.iter().position(|&k| k == v.trim()))
        .unwrap_or(0);
    LANG.store(index, Ordering::Relaxed);
    index
}

/// The current language.
pub fn current() -> Lang {
    at(index())
}

/// Picks the language by its dropdown row and remembers it.
pub fn set_index(i: usize) {
    let i = i.min(COUNT - 1);
    LANG.store(i, Ordering::Relaxed);
    let path = lang_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, KEYS[i]);
}

/// Every translatable string the window shows, one struct per language
/// so a missing translation fails to compile instead of falling back.
/// `{c}` and `{e}` in a `_fmt` string are placeholders replaced at use.
pub struct Tr {
    // Tabs and header.
    pub tab_inject: &'static str,
    pub tab_install: &'static str,
    pub tagline: &'static str,
    // The Injection page.
    pub inject_explainer: &'static str,
    pub no_processes: &'static str,
    pub inject_btn: &'static str,
    pub injecting_btn: &'static str,
    pub injected_btn: &'static str,
    pub inject_hint: &'static str,
    pub inject_failed_fmt: &'static str,
    pub injecting_fmt: &'static str,
    pub injected_into_fmt: &'static str,
    pub already_injected_fmt: &'static str,
    pub already_loaded_fmt: &'static str,
    pub select_first: &'static str,
    pub no_process_status: &'static str,
    pub process_count_fmt: &'static str,
    // The Installation page.
    pub install_how_title: &'static str,
    pub install_how: [&'static str; 4],
    pub install_do_title: &'static str,
    pub install_steps: [&'static str; 4],
    pub install_note: [&'static str; 2],
    pub install_status_title: &'static str,
    pub install_not_installed: &'static str,
    pub installed_status: &'static str,
    pub missing_status: &'static str,
    pub place_again: &'static str,
    pub loaders_fmt: &'static str,
    pub no_loaders: &'static str,
    pub install_btn: &'static str,
    pub uninstall_btn: &'static str,
    pub update_install_btn: &'static str,
    pub outdated_status: &'static str,
    pub close_game: &'static str,
    // The outcomes shared with main.rs.
    pub installed_fmt: &'static str,
    pub installed_warn: &'static str,
    pub removed_ok: &'static str,
    pub removed_none: &'static str,
    pub nothing_installed: &'static str,
    pub no_runner_exe: &'static str,
    pub pick_folder_title: &'static str,
    pub confirm_inject_fmt: &'static str,
    pub confirm_inject_title: &'static str,
}

/// English — the fallback every other language is measured against.
pub const EN: Tr = Tr {
    tab_inject: "Injection",
    tab_install: "Installation",
    tagline: "trainer launcher",
    inject_explainer: "Pick the title's process — the trainer rides inside it.",
    no_processes: "No window detected yet.",
    inject_btn: "INJECT",
    injecting_btn: "INJECTING…",
    injected_btn: "INJECTED ✓",
    inject_hint: "↑ ↓ select · Enter or click Inject",
    inject_failed_fmt: "Injection into {c} failed: {e}",
    injecting_fmt: "Injecting into {c}…",
    injected_into_fmt: "Injected into {c} — everything is in place; you can close this window.",
    already_injected_fmt:
        "Already injected into {c} — close this window, or restart it for another round.",
    already_loaded_fmt:
        "CptnTrainer.dll is already loaded in {c}. Restart the game before re-injecting.",
    select_first: "Select an application from the list first.",
    no_process_status: "No process detected · searching again in 5 s",
    process_count_fmt: "{c} processes · auto-refresh: 5 s",
    install_how_title: "HOW IT WORKS",
    install_how: [
        "CptnTrainer.dll is copied into the runner's mods folder, beside its exe.",
        "Port runners of the LarpCity family (vodka, CNF, forks…) natively load",
        "every dll in that folder before the game starts — the trainer simply",
        "rides along, whichever port you use. Nothing of the game is modified.",
    ],
    install_do_title: "WHAT YOU DO",
    install_steps: [
        "1.  Press Install and pick the runner's folder — the one holding",
        "     vodka.exe or larp.exe — NOT the game's own folder.",
        "2.  Launch the game as usual — the trainer comes up by itself.",
        "3.  Uninstall deletes the copied file — nothing else is touched.",
    ],
    install_note: [
        "Tested on vodka and LarpCity ports, if it's no working for you",
        " on other ports, use the classic way instead — Injection always works.",
    ],
    install_status_title: "STATUS",
    install_not_installed: "Not installed — press Install to set it up.",
    installed_status: "Installed — the trainer loads with every launch.",
    missing_status: "Folder remembered, but the files are missing:",
    place_again: "Press Install to place them again.",
    loaders_fmt: "Mods loaders detected there: {c}",
    no_loaders: "No runner here advertises mods support — it may not load.",
    install_btn: "INSTALL",
    uninstall_btn: "UNINSTALL",
    update_install_btn: "UPDATE INSTALL",
    outdated_status: "A new version is ready: press UPDATE (game closed).",
    close_game: "Some files are still in use: close the game and the runner, then press UNINSTALL again.",
    installed_fmt: "Installed — {c} will load it at start",
    installed_warn: "Installed — but no runner here advertises mods support, it may not load",
    removed_ok: "Removed CptnTrainer.dll from the mods folder",
    removed_none: "Nothing to remove there — forgotten",
    nothing_installed: "nothing is installed",
    no_runner_exe: "no runner exe in that folder",
    pick_folder_title: "Pick the runner's folder — the one holding vodka.exe / larp.exe",
    confirm_inject_fmt: "{c} is not a known game port — inject the trainer into it anyway?",
    confirm_inject_title: "Unrecognized target",
};

/// Français — même couverture, mot pour mot à sa place.
pub const FR: Tr = Tr {
    tab_inject: "Injection",
    tab_install: "Installation",
    tagline: "lanceur du trainer",
    inject_explainer: "Choisis le processus du titre — le trainer embarque dedans.",
    no_processes: "Aucune fenêtre détectée pour l'instant.",
    inject_btn: "INJECTER",
    injecting_btn: "INJECTION…",
    injected_btn: "INJECTÉ ✓",
    inject_hint: "↑ ↓ choisir · Entrée ou clic Injecter",
    inject_failed_fmt: "Injection dans {c} échouée : {e}",
    injecting_fmt: "Injection dans {c}…",
    injected_into_fmt: "Injecté dans {c} — tout est en place ; tu peux fermer cette fenêtre.",
    already_injected_fmt:
        "Déjà injecté dans {c} — ferme cette fenêtre, ou relance-la pour une autre passe.",
    already_loaded_fmt:
        "CptnTrainer.dll est déjà chargée dans {c}. Relance le jeu avant de réinjecter.",
    select_first: "Choisis d'abord une application dans la liste.",
    no_process_status: "Aucun processus détecté · nouvelle recherche dans 5 s",
    process_count_fmt: "{c} processus · rafraîchissement : 5 s",
    install_how_title: "COMMENT ÇA MARCHE",
    install_how: [
        "CptnTrainer.dll est copiée dans le dossier mods du runner, à côté de son exe.",
        "Les ports de la famille LarpCity (vodka, CNF, forks…) chargent nativement",
        "chaque dll de ce dossier avant le démarrage du jeu — le trainer est",
        "simplement du voyage, quel que soit le port. Le jeu n'est pas modifié.",
    ],
    install_do_title: "CE QUE TU FAIS",
    install_steps: [
        "1.  Appuie sur Install et choisis le dossier du runner — celui qui",
        "     contient vodka.exe ou larp.exe — PAS le dossier du jeu.",
        "2.  Lance le jeu comme d'habitude — le trainer arrive tout seul.",
        "3.  Uninstall supprime le fichier copié — rien d'autre n'est touché.",
    ],
    install_note: [
        "Testé sur vodka et les ports de la famille LarpCity — mais les ports diffèrent :",
        "si le tien ne le charge pas, utilise l'ancienne technique — Injection marche toujours.",
    ],
    install_status_title: "ÉTAT",
    install_not_installed: "Non installé — appuie sur Install pour le mettre en place.",
    installed_status: "Installé — le trainer se charge à chaque lancement.",
    missing_status: "Dossier mémorisé, mais les fichiers manquent :",
    place_again: "Appuie sur Install pour les replacer.",
    loaders_fmt: "Chargeurs de mods détectés là-bas : {c}",
    no_loaders: "Aucun runner ici n'annonce le support des mods — ça peut ne pas charger.",
    install_btn: "INSTALL",
    uninstall_btn: "UNINSTALL",
    update_install_btn: "METTRE À JOUR",
    outdated_status: "Nouvelle version disponible : METTRE À JOUR (jeu fermé).",
    close_game: "Des fichiers sont encore utilisés : ferme le jeu et le runner, puis refais UNINSTALL.",
    installed_fmt: "Installé — chargé au démarrage par {c}",
    installed_warn:
        "Installé — mais aucun runner ici n'annonce le support des mods, ça peut ne pas charger",
    removed_ok: "CptnTrainer.dll retirée du dossier mods",
    removed_none: "Rien à retirer là-bas — oublié",
    nothing_installed: "rien n'est installé",
    no_runner_exe: "aucun exe de runner dans ce dossier",
    pick_folder_title: "Choisis le dossier du runner — celui qui contient vodka.exe / larp.exe",
    confirm_inject_fmt: "{c} n'est pas un port de jeu connu — injecter le trainer quand même ?",
    confirm_inject_title: "Cible non reconnue",
};

/// Türkçe — aynı kapsam, yerli yerinde. Düğme adları öteki dillerle
/// aynı tutulur: INSTALL / UNINSTALL her dilde İngilizce kalır.
pub const TR_TR: Tr = Tr {
    tab_inject: "Enjeksiyon",
    tab_install: "Kurulum",
    tagline: "trainer başlatıcısı",
    inject_explainer: "Oyunun işlemini seç — trainer onun içine yerleşir.",
    no_processes: "Henüz pencere algılanmadı.",
    inject_btn: "ENJEKTE ET",
    injecting_btn: "ENJEKTE EDİLİYOR…",
    injected_btn: "ENJEKTE EDİLDİ ✓",
    inject_hint: "↑ ↓ seç · Enter ya da tıkla Enjekte Et",
    inject_failed_fmt: "{c} içine enjeksiyon başarısız: {e}",
    injecting_fmt: "{c} içine enjekte ediliyor…",
    injected_into_fmt: "{c} içine enjekte edildi — her şey yerinde; bu pencereyi kapatabilirsin.",
    already_injected_fmt:
        "{c} içine zaten enjekte edildi — bu pencereyi kapat ya da yeni bir tur için yeniden başlat.",
    already_loaded_fmt:
        "CptnTrainer.dll zaten {c} içinde yüklü. Yeniden enjekte etmeden önce oyunu yeniden başlat.",
    select_first: "Önce listeden bir uygulama seç.",
    no_process_status: "İşlem algılanmadı · 5 sn içinde yeniden aranıyor",
    process_count_fmt: "{c} işlem · otomatik yenileme: 5 sn",
    install_how_title: "NASIL ÇALIŞIR",
    install_how: [
        "CptnTrainer.dll, runner'ın mods klasörüne, exe'sinin yanına kopyalanır.",
        "LarpCity ailesinin port runner'ları (vodka, CNF, fork'lar…) o klasördeki",
        "her dll'i oyun başlamadan önce kendiliğinden yükler — trainer da hangi",
        "portu kullanırsan kullan onlarla birlikte gelir. Oyunda hiçbir şey değiştirilmez.",
    ],
    install_do_title: "YAPMAN GEREKENLER",
    install_steps: [
        "1.  Install'a bas ve runner'ın klasörünü seç — vodka.exe ya da larp.exe",
        "     dosyasını içeren klasörü — oyunun kendi klasörünü DEĞİL.",
        "2.  Oyunu her zamanki gibi başlat — trainer kendiliğinden gelir.",
        "3.  Uninstall kopyalanan dosyayı siler — başka hiçbir şeye dokunulmaz.",
    ],
    install_note: [
        "vodka ve LarpCity ailesi portlarında test edildi — ama portlar farklıdır:",
        "seninki yüklemezse klasik yolu kullan — Enjeksiyon her zaman çalışır.",
    ],
    install_status_title: "DURUM",
    install_not_installed: "Kurulu değil — kurmak için Install'a bas.",
    installed_status: "Kurulu — trainer her açılışta yüklenir.",
    missing_status: "Klasör hatırlanıyor ama dosyalar eksik:",
    place_again: "Yeniden yerleştirmek için Install'a bas.",
    loaders_fmt: "Orada algılanan mods yükleyicileri: {c}",
    no_loaders: "Buradaki hiçbir runner mods desteğini bildirmiyor — yüklenmeyebilir.",
    install_btn: "INSTALL",
    uninstall_btn: "UNINSTALL",
    update_install_btn: "ACTUALIZAR",
    outdated_status: "Hay una versión nueva: pulsa ACTUALIZAR (juego cerrado).",
    close_game: "Bazı dosyalar hâlâ kullanımda: oyunu ve çalıştırıcıyı kapatıp UNINSTALL'a tekrar basın.",
    installed_fmt: "Kuruldu — {c} açılışta yükleyecek",
    installed_warn:
        "Kuruldu — ama buradaki hiçbir runner mods desteğini bildirmiyor, yüklenmeyebilir",
    removed_ok: "CptnTrainer.dll mods klasöründen kaldırıldı",
    removed_none: "Orada kaldırılacak bir şey yok — unutuldu",
    nothing_installed: "hiçbir şey kurulu değil",
    no_runner_exe: "o klasörde runner exe'si yok",
    pick_folder_title: "Runner'ın klasörünü seç — vodka.exe / larp.exe dosyasını içeren klasörü",
    confirm_inject_fmt: "{c} bilinen bir oyun portu değil — trainer yine de enjekte edilsin mi?",
    confirm_inject_title: "Tanınmayan hedef",
};

/// Español — la misma cobertura, en su lugar.
pub const ES: Tr = Tr {
    tab_inject: "Inyección",
    tab_install: "Instalación",
    tagline: "lanzador del trainer",
    inject_explainer: "Elige el proceso del juego — el trainer viaja dentro.",
    no_processes: "Ninguna ventana detectada por ahora.",
    inject_btn: "INYECTAR",
    injecting_btn: "INYECTANDO…",
    injected_btn: "INYECTADO ✓",
    inject_hint: "↑ ↓ elegir · Intro o clic en Inyectar",
    inject_failed_fmt: "La inyección en {c} falló: {e}",
    injecting_fmt: "Inyectando en {c}…",
    injected_into_fmt: "Inyectado en {c} — todo está en su sitio; puedes cerrar esta ventana.",
    already_injected_fmt:
        "Ya inyectado en {c} — cierra esta ventana, o reiníciala para otra ronda.",
    already_loaded_fmt:
        "CptnTrainer.dll ya está cargada en {c}. Reinicia el juego antes de reinyectar.",
    select_first: "Elige primero una aplicación de la lista.",
    no_process_status: "Ningún proceso detectado · nueva búsqueda en 5 s",
    process_count_fmt: "{c} procesos · actualización: 5 s",
    install_how_title: "CÓMO FUNCIONA",
    install_how: [
        "CptnTrainer.dll se copia en la carpeta mods del runner, junto a su exe.",
        "Los ports de la familia LarpCity (vodka, CNF, forks…) cargan de forma",
        "nativa cada dll de esa carpeta antes de que arranque el juego — el",
        "trainer simplemente viaja con ellos. Nada del juego se modifica.",
    ],
    install_do_title: "LO QUE HACES",
    install_steps: [
        "1.  Pulsa Install y elige la carpeta del runner — la que contiene",
        "     vodka.exe o larp.exe — NO la carpeta del juego.",
        "2.  Inicia el juego como siempre — el trainer aparece solo.",
        "3.  Uninstall borra el archivo copiado — nada más se toca.",
    ],
    install_note: [
        "Probado en vodka y ports de la familia LarpCity — pero los ports difieren:",
        "si el tuyo no lo carga, usa el método clásico — Inyección siempre funciona.",
    ],
    install_status_title: "ESTADO",
    install_not_installed: "No instalado — pulsa Install para configurarlo.",
    installed_status: "Instalado — el trainer se carga con cada inicio.",
    missing_status: "Carpeta recordada, pero faltan los archivos:",
    place_again: "Pulsa Install para colocarlos de nuevo.",
    loaders_fmt: "Cargadores de mods detectados allí: {c}",
    no_loaders: "Ningún runner aquí anuncia soporte de mods — puede no cargarse.",
    install_btn: "INSTALL",
    uninstall_btn: "UNINSTALL",
    update_install_btn: "GÜNCELLE",
    outdated_status: "Yeni sürüm hazır: GÜNCELLE'ye basın (oyun kapalı).",
    close_game: "Algunos archivos siguen en uso: cierra el juego y el runner y pulsa UNINSTALL otra vez.",
    installed_fmt: "Instalado — {c} lo cargará al inicio",
    installed_warn: "Instalado — pero ningún runner aquí anuncia soporte de mods, puede no cargarse",
    removed_ok: "CptnTrainer.dll retirada de la carpeta mods",
    removed_none: "Nada que retirar allí — olvidado",
    nothing_installed: "nada está instalado",
    no_runner_exe: "ningún exe de runner en esa carpeta",
    pick_folder_title: "Elige la carpeta del runner — la que contiene vodka.exe / larp.exe",
    confirm_inject_fmt: "{c} no es un port de juego conocido — ¿inyectar el trainer de todos modos?",
    confirm_inject_title: "Objetivo no reconocido",
};

/// 简体中文 — 同样的覆盖范围。
pub const ZH: Tr = Tr {
    tab_inject: "注入",
    tab_install: "安装",
    tagline: "修改器启动器",
    inject_explainer: "选择游戏进程 — 修改器将注入其中。",
    no_processes: "暂未检测到窗口。",
    inject_btn: "注入",
    injecting_btn: "注入中…",
    injected_btn: "已注入 ✓",
    inject_hint: "↑ ↓ 选择 · 回车或点击注入",
    inject_failed_fmt: "注入 {c} 失败:{e}",
    injecting_fmt: "正在注入 {c}…",
    injected_into_fmt: "已注入 {c} — 一切就绪;你可以关闭此窗口。",
    already_injected_fmt: "已注入到 {c} — 关闭此窗口,或重新启动以再次注入。",
    already_loaded_fmt: "CptnTrainer.dll 已加载到 {c} 中。重新注入前请重启游戏。",
    select_first: "请先从列表中选择一个应用程序。",
    no_process_status: "未检测到进程 · 5 秒后重新搜索",
    process_count_fmt: "{c} 个进程 · 自动刷新:5 秒",
    install_how_title: "工作原理",
    install_how: [
        "CptnTrainer.dll 会被复制到运行器的 mods 文件夹,与其 exe 并列。",
        "LarpCity 家族的移植版(vodka、CNF、forks…)会在游戏启动前",
        "原生加载该文件夹中的每个 dll — 修改器只是搭个便车,",
        "无论你用哪个移植版。游戏本身不会被修改。",
    ],
    install_do_title: "你需要做的",
    install_steps: [
        "1.  点击 Install 并选择运行器文件夹 — 即包含",
        "     vodka.exe 或 larp.exe 的文件夹 — 不是游戏本身的文件夹。",
        "2.  照常启动游戏 — 修改器会自行出现。",
        "3.  Uninstall 只会删除复制的文件 — 不碰任何其他内容。",
    ],
    install_note: [
        "已在 vodka 及 LarpCity 家族移植版上测试 — 但各移植版有差异:",
        "如果你的版本无法加载,请使用经典方式 — 注入始终有效。",
    ],
    install_status_title: "状态",
    install_not_installed: "未安装 — 点击 Install 进行设置。",
    installed_status: "已安装 — 修改器随每次启动加载。",
    missing_status: "已记住文件夹,但文件缺失:",
    place_again: "点击 Install 重新放置。",
    loaders_fmt: "在该处检测到 mods 加载器:{c}",
    no_loaders: "此处没有运行器声明支持 mods — 可能无法加载。",
    install_btn: "INSTALL",
    uninstall_btn: "UNINSTALL",
    update_install_btn: "更新",
    outdated_status: "有新版本:请关闭游戏后点击“更新”。",
    close_game: "部分文件仍在使用中：请关闭游戏和运行器，然后再次点击 UNINSTALL。",
    installed_fmt: "已安装 — 启动时由 {c} 加载",
    installed_warn: "已安装 — 但此处没有运行器声明支持 mods,可能无法加载",
    removed_ok: "已从 mods 文件夹移除 CptnTrainer.dll",
    removed_none: "那里没有可移除的内容 — 已遗忘",
    nothing_installed: "未安装任何内容",
    no_runner_exe: "该文件夹中没有运行器 exe",
    pick_folder_title: "选择运行器文件夹 — 即包含 vodka.exe / larp.exe 的文件夹",
    confirm_inject_fmt: "{c} 不是已知的游戏端口 — 仍要注入 trainer 吗？",
    confirm_inject_title: "未识别的目标",
};

/// 繁體中文 — 同樣的覆蓋範圍。
pub const ZH_HANT: Tr = Tr {
    tab_inject: "注入",
    tab_install: "安裝",
    tagline: "修改器啟動器",
    inject_explainer: "選擇遊戲進程 — 修改器將注入其中。",
    no_processes: "暫未偵測到視窗。",
    inject_btn: "注入",
    injecting_btn: "注入中…",
    injected_btn: "已注入 ✓",
    inject_hint: "↑ ↓ 選擇 ·  Enter 或點擊注入",
    inject_failed_fmt: "注入 {c} 失敗:{e}",
    injecting_fmt: "正在注入 {c}…",
    injected_into_fmt: "已注入 {c} — 一切就緒;你可以關閉此視窗。",
    already_injected_fmt: "已注入到 {c} — 關閉此視窗,或重新啟動以再次注入。",
    already_loaded_fmt: "CptnTrainer.dll 已載入到 {c} 中。重新注入前請重啟遊戲。",
    select_first: "請先從清單中選擇一個應用程式。",
    no_process_status: "未偵測到進程 · 5 秒後重新搜尋",
    process_count_fmt: "{c} 個進程 · 自動重新整理:5 秒",
    install_how_title: "運作原理",
    install_how: [
        "CptnTrainer.dll 會被複製到運行器的 mods 資料夾,與其 exe 並列。",
        "LarpCity 家族的移植版(vodka、CNF、forks…)會在遊戲啟動前",
        "原生載入該資料夾中的每個 dll — 修改器只是搭個便車,",
        "無論你用哪個移植版。遊戲本身不會被修改。",
    ],
    install_do_title: "你需要做的",
    install_steps: [
        "1.  按下 Install 並選擇運行器資料夾 — 即包含",
        "     vodka.exe 或 larp.exe 的資料夾 — 不是遊戲本身的資料夾。",
        "2.  照常啟動遊戲 — 修改器會自行出現。",
        "3.  Uninstall 只會刪除複製的檔案 — 不碰任何其他內容。",
    ],
    install_note: [
        "已在 vodka 及 LarpCity 家族移植版上測試 — 但各移植版有差異:",
        "如果你的版本無法載入,請使用經典方式 — 注入始終有效。",
    ],
    install_status_title: "狀態",
    install_not_installed: "未安裝 — 按下 Install 進行設定。",
    installed_status: "已安裝 — 修改器隨每次啟動載入。",
    missing_status: "已記住資料夾,但檔案缺失:",
    place_again: "按下 Install 重新放置。",
    loaders_fmt: "在該處偵測到 mods 載入器:{c}",
    no_loaders: "此處沒有運行器聲明支援 mods — 可能無法載入。",
    install_btn: "INSTALL",
    uninstall_btn: "UNINSTALL",
    update_install_btn: "更新",
    outdated_status: "有新版本:請關閉遊戲後點擊「更新」。",
    close_game: "部分檔案仍在使用中：請關閉遊戲和運行器，然後再次按下 UNINSTALL。",
    installed_fmt: "已安裝 — 啟動時由 {c} 載入",
    installed_warn: "已安裝 — 但此處沒有運行器聲明支援 mods,可能無法載入",
    removed_ok: "已從 mods 資料夾移除 CptnTrainer.dll",
    removed_none: "那裡沒有可移除的內容 — 已遺忘",
    nothing_installed: "未安裝任何內容",
    no_runner_exe: "該資料夾中沒有運行器 exe",
    pick_folder_title: "選擇運行器資料夾 — 即包含 vodka.exe / larp.exe 的資料夾",
    confirm_inject_fmt: "{c} 不是已知的遊戲端口 — 仍要注入 trainer 嗎？",
    confirm_inject_title: "未識別的目標",
};

/// The current language's strings.
pub fn tr() -> &'static Tr {
    match current() {
        Lang::En => &EN,
        Lang::Fr => &FR,
        Lang::Es => &ES,
        Lang::Tr => &TR_TR,
        Lang::Zh => &ZH,
        Lang::ZhHant => &ZH_HANT,
    }
}
