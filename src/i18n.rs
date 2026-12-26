//! Translations of irie's own words: English, Japanese and Chinese
//! (traditional and simplified). Names from Spotify stay as they are.
//!
//! Each string is looked up by its English text; anything without a
//! translation shows in English.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    En,
    Ja,
    ZhHant,
    ZhHans,
}

impl Lang {
    pub const ALL: [Lang; 4] = [Lang::En, Lang::Ja, Lang::ZhHant, Lang::ZhHans];

    /// From a config value or a locale such as `ja_JP.UTF-8` or `zh-Hant-TW`.
    /// The code `parse` reads back.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ja => "ja",
            Lang::ZhHant => "zh-Hant",
            Lang::ZhHans => "zh-Hans",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().to_lowercase().replace('_', "-");
        let s = s.split('.').next().unwrap_or_default();
        if s.starts_with("ja") {
            return Some(Lang::Ja);
        }
        if s.starts_with("zh") {
            let traditional = ["hant", "-tw", "-hk", "-mo"].iter().any(|t| s.contains(t));
            return Some(if traditional {
                Lang::ZhHant
            } else {
                Lang::ZhHans
            });
        }
        if s.starts_with("en") || s == "c" || s == "posix" {
            return Some(Lang::En);
        }
        None
    }

    /// `language` from the config ("auto" or missing: the system's).
    pub fn choose(config: Option<&str>) -> Self {
        if let Some(l) = config.filter(|c| *c != "auto").and_then(Lang::parse) {
            return l;
        }
        // LANG and friends first: they're how terminals usually say it.
        let env = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|k| std::env::var(k).ok())
            .find(|v| !v.is_empty() && v != "C" && v != "POSIX");
        env.into_iter()
            .chain(sys_locale::get_locales())
            .find_map(|l| Lang::parse(&l))
            .unwrap_or_default()
    }

    fn column(self) -> usize {
        self as usize - 1
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);

#[cfg(test)]
thread_local! {
    static TEST_LANG: std::cell::Cell<Option<Lang>> = const { std::cell::Cell::new(None) };
}

pub fn set(lang: Lang) {
    #[cfg(test)]
    TEST_LANG.with(|l| l.set(Some(lang)));
    #[cfg(not(test))]
    LANG.store(lang as u8, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    #[cfg(test)]
    if let Some(l) = TEST_LANG.with(|l| l.get()) {
        return l;
    }
    Lang::ALL[LANG.load(Ordering::Relaxed) as usize]
}

fn table() -> &'static HashMap<&'static str, [&'static str; 3]> {
    static T: OnceLock<HashMap<&'static str, [&'static str; 3]>> = OnceLock::new();
    T.get_or_init(|| STRINGS.iter().map(|(en, rest)| (*en, *rest)).collect())
}

pub fn lookup(lang: Lang, s: &str) -> Option<&'static str> {
    if lang == Lang::En {
        return None;
    }
    table().get(s).map(|t| t[lang.column()])
}

/// `s` in the chosen language.
pub fn tr(s: &str) -> &str {
    lookup(lang(), s).unwrap_or(s)
}

/// `s` in the chosen language, with each `{}` replaced by the next argument.
pub fn trf(s: &str, args: &[&dyn Display]) -> String {
    let mut out = String::new();
    let mut args = args.iter();
    let mut parts = tr(s).split("{}");
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    for part in parts {
        if let Some(a) = args.next() {
            out.push_str(&a.to_string());
        }
        out.push_str(part);
    }
    out
}

/// Columns `s` takes in a terminal (Japanese and Chinese take two each).
pub fn width(s: &str) -> usize {
    unicode_width::UnicodeWidthStr::width(s)
}

/// `s` padded with spaces to `cols` columns.
pub fn pad(s: &str, cols: usize) -> String {
    format!("{s}{}", " ".repeat(cols.saturating_sub(width(s))))
}

/// English, then Japanese, Traditional Chinese and Simplified Chinese.
static STRINGS: &[(&str, [&str; 3])] = &[
    (
        "Lyrics follow the song",
        [
            "歌詞は曲に合わせて進みます",
            "歌詞會跟著歌曲捲動",
            "歌词会跟着歌曲滚动",
        ],
    ),
    (
        "Lyrics stay put; ↑ ↓ to scroll, f to follow again",
        [
            "歌詞を固定しました。↑ ↓ でスクロール、f で再び追従",
            "歌詞已固定；按 ↑ ↓ 捲動，按 f 恢復跟隨",
            "歌词已固定；按 ↑ ↓ 滚动，按 f 恢复跟随",
        ],
    ),
    (
        "Play a song first",
        [
            "先に曲を再生してください",
            "請先播放一首歌",
            "请先播放一首歌",
        ],
    ),
    (
        "Podcasts and audiobooks don't have lyrics to pick",
        [
            "ポッドキャストとオーディオブックには選べる歌詞がありません",
            "Podcast 和有聲書沒有可選的歌詞",
            "播客和有声书没有可选的歌词",
        ],
    ),
    (
        "Saved: this song will always use these lyrics",
        [
            "保存しました。この曲では常にこの歌詞を使います",
            "已儲存：這首歌之後都會使用這份歌詞",
            "已保存：这首歌以后都会使用这份歌词",
        ],
    ),
    (
        "Back to finding lyrics automatically",
        [
            "歌詞の自動検索に戻しました",
            "已恢復自動尋找歌詞",
            "已恢复自动查找歌词",
        ],
    ),
    (
        "Couldn't save your lyrics choice: {}",
        [
            "歌詞の選択を保存できませんでした: {}",
            "無法儲存你選的歌詞：{}",
            "无法保存你选的歌词：{}",
        ],
    ),
    (
        "Couldn't search for lyrics: {}",
        [
            "歌詞を検索できませんでした: {}",
            "無法搜尋歌詞：{}",
            "无法搜索歌词：{}",
        ],
    ),
    (
        "Find lyrics · enter to search or pick · esc",
        [
            "歌詞を探す · Enter で検索/決定 · Esc",
            "尋找歌詞 · 按 Enter 搜尋或選擇 · Esc",
            "查找歌词 · 按 Enter 搜索或选择 · Esc",
        ],
    ),
    (
        "Nothing found. Try fewer words, or just the title.",
        [
            "見つかりませんでした。単語を減らすか、曲名だけで試してください。",
            "找不到結果。試著減少關鍵字，或只輸入歌名。",
            "没有找到。试着减少关键词，或只输入歌名。",
        ],
    ),
    (
        "{} results · the song is {} long",
        [
            "{} 件 · この曲の長さは {}",
            "{} 個結果 · 這首歌長 {}",
            "{} 个结果 · 这首歌长 {}",
        ],
    ),
    ("synced", ["同期", "同步", "同步"]),
    ("plain", ["テキスト", "純文字", "纯文本"]),
    ("instrumental", ["インスト", "純音樂", "纯音乐"]),
    ("empty", ["なし", "無內容", "无内容"]),
    (
        "Use automatic lookup",
        ["自動検索に戻す", "改回自動尋找", "改回自动查找"],
    ),
    (
        "not following the song · f to follow",
        [
            "曲に追従していません · f で追従",
            "未跟隨歌曲 · 按 f 跟隨",
            "未跟随歌曲 · 按 f 跟随",
        ],
    ),
    ("scroll", ["スクロール", "捲動", "滚动"]),
    ("stop following", ["追従をやめる", "停止跟隨", "停止跟随"]),
    ("follow", ["追従", "跟隨", "跟随"]),
    ("find lyrics", ["歌詞を探す", "尋找歌詞", "查找歌词"]),
    ("visualizer", ["ビジュアライザー", "視覺化", "可视化"]),
    (
        "find and pick the right lyrics",
        [
            "正しい歌詞を探して選ぶ",
            "尋找並選擇正確的歌詞",
            "查找并选择正确的歌词",
        ],
    ),
    (
        "lyrics follow the song, or stay put",
        [
            "歌詞の追従 / 固定を切り替え",
            "歌詞跟隨歌曲或固定",
            "歌词跟随歌曲或固定",
        ],
    ),
    (
        "No lyrics for this song, so here's the visualizer",
        [
            "この曲には歌詞がないので、ビジュアライザーを表示しています",
            "這首歌沒有歌詞，所以顯示視覺化效果",
            "这首歌没有歌词，所以显示可视化效果",
        ],
    ),
    (
        "♪ Instrumental, so here's the visualizer",
        [
            "♪ インストゥルメンタルなので、ビジュアライザーを表示しています",
            "♪ 純音樂，所以顯示視覺化效果",
            "♪ 纯音乐，所以显示可视化效果",
        ],
    ),
    (
        "back to the song in a few seconds",
        [
            "数秒で曲の位置に戻ります",
            "幾秒後回到目前歌詞",
            "几秒后回到当前歌词",
        ],
    ),
    (
        "History is off: remove history = false from your config",
        [
            "再生履歴がオフです。設定の history = false を削除してください",
            "播放紀錄已關閉：請從設定中移除 history = false",
            "播放记录已关闭：请从配置中删除 history = false",
        ],
    ),
    (
        "Played %-d %b",
        [
            "%-m月%-d日の再生",
            "%-m月%-d日的播放紀錄",
            "%-m月%-d日的播放记录",
        ],
    ),
    (
        "Spotify says you need to buy this book to play this chapter. Press enter again to try anyway.",
        [
            "このチャプターを再生するには本の購入が必要です。それでも試すにはもう一度 Enter を押してください。",
            "Spotify 表示需要購買這本書才能播放此章節。仍要嘗試請再按一次 Enter。",
            "Spotify 提示需要购买这本书才能播放此章节。仍要尝试请再按一次 Enter。",
        ],
    ),
    (
        "Resuming {} at {}",
        [
            "{} を {} から再開",
            "繼續播放 {}，從 {} 開始",
            "继续播放 {}，从 {} 开始",
        ],
    ),
    ("Playing {}", ["{} を再生中", "正在播放 {}", "正在播放 {}"]),
    (
        "No active device; play something first",
        [
            "再生中のデバイスがありません。先に何か再生してください",
            "沒有使用中的裝置，請先播放內容",
            "没有活动的设备，请先播放内容",
        ],
    ),
    (
        "{} doesn't let apps change its volume",
        [
            "{} はアプリからの音量変更に対応していません",
            "{} 不允許應用程式調整音量",
            "{} 不允许应用调节音量",
        ],
    ),
    (
        "Repeat: {}",
        ["リピート: {}", "重複播放：{}", "重复播放：{}"],
    ),
    (
        "Queued {}",
        [
            "{} をキューに追加しました",
            "已將 {} 加入待播清單",
            "已将 {} 加入播放队列",
        ],
    ),
    (
        "Liked Songs",
        ["お気に入りの曲", "已按讚的歌曲", "已点赞的歌曲"],
    ),
    (
        "Your liked songs",
        ["お気に入りに追加した曲", "你按讚的歌曲", "你点赞的歌曲"],
    ),
    (
        "This track has no artist page",
        [
            "この曲にはアーティストページがありません",
            "這首歌沒有藝人頁面",
            "这首歌没有艺人页面",
        ],
    ),
    (
        "This track has no album page",
        [
            "この曲にはアルバムページがありません",
            "這首歌沒有專輯頁面",
            "这首歌没有专辑页面",
        ],
    ),
    (
        "No chapters left that you can play",
        [
            "再生できるチャプターが残っていません",
            "沒有可以播放的章節了",
            "没有可以播放的章节了",
        ],
    ),
    (
        "Press d to pick a device",
        [
            "d でデバイスを選んでください",
            "按 d 選擇裝置",
            "按 d 选择设备",
        ],
    ),
    (
        "No devices found",
        ["デバイスが見つかりません", "找不到裝置", "找不到设备"],
    ),
    (
        "{} is ready to play",
        ["{} で再生できます", "{} 已可播放", "{} 已可播放"],
    ),
    (
        "Web player went offline; reconnecting…",
        [
            "Web プレーヤーがオフラインになりました。再接続中…",
            "網頁播放器已離線，正在重新連線…",
            "网页播放器已离线，正在重新连接…",
        ],
    ),
    (
        "The web player stopped; starting it again…",
        [
            "Web プレーヤーが停止しました。再起動しています…",
            "網頁播放器已停止，正在重新啟動…",
            "网页播放器已停止，正在重新启动…",
        ],
    ),
    (
        "irie {} is out (you have {})",
        [
            "irie {} が公開されました（現在 {}）",
            "irie {} 已推出（目前為 {}）",
            "irie {} 已发布（当前为 {}）",
        ],
    ),
    ("hide", ["隠す", "隱藏", "隐藏"]),
    (
        "Nothing is playing",
        ["再生中の曲はありません", "目前沒有播放", "当前没有播放"],
    ),
    ("copy", ["コピー", "複製", "复制"]),
    ("copy the lyrics", ["歌詞をコピー", "複製歌詞", "复制歌词"]),
    (
        "Getting the lyrics…",
        ["歌詞を取得中…", "正在取得歌詞…", "正在获取歌词…"],
    ),
    (
        "Copied the lyrics: {} lines",
        [
            "歌詞をコピーしました（{} 行）",
            "已複製歌詞（{} 行）",
            "已复制歌词（{} 行）",
        ],
    ),
    (
        "There are no lyrics to copy",
        [
            "コピーできる歌詞がありません",
            "沒有可複製的歌詞",
            "没有可复制的歌词",
        ],
    ),
    (
        "Couldn't get the lyrics; try again",
        [
            "歌詞を取得できませんでした。もう一度お試しください",
            "無法取得歌詞，請再試一次",
            "无法获取歌词，请重试",
        ],
    ),
    (
        "Couldn't copy: {}",
        ["コピーできませんでした: {}", "無法複製：{}", "无法复制：{}"],
    ),
    (
        "Couldn't save to your config: {}",
        [
            "設定に保存できませんでした: {}",
            "無法儲存到設定檔：{}",
            "无法保存到配置文件：{}",
        ],
    ),
    ("Theme: {}", ["テーマ: {}", "主題：{}", "主题：{}"]),
    (
        "Refreshing audiobooks",
        [
            "オーディオブックを更新中",
            "正在重新整理有聲書",
            "正在刷新有声书",
        ],
    ),
    (
        "Refreshing podcasts",
        [
            "ポッドキャストを更新中",
            "正在重新整理 Podcast",
            "正在刷新播客",
        ],
    ),
    (
        "Refreshing playlists",
        [
            "プレイリストを更新中",
            "正在重新整理播放清單",
            "正在刷新歌单",
        ],
    ),
    (
        "Volume goes from 0 to 100",
        [
            "音量は 0〜100 です",
            "音量範圍為 0 到 100",
            "音量范围为 0 到 100",
        ],
    ),
    (
        "Switching to {}",
        ["{} に切り替え中", "正在切換到 {}", "正在切换到 {}"],
    ),
    (
        "Shuffle on",
        ["シャッフル オン", "隨機播放：開", "随机播放：开"],
    ),
    (
        "Shuffle off",
        ["シャッフル オフ", "隨機播放：關", "随机播放：关"],
    ),
    (
        "{} songs you haven't played lately · new every Monday",
        [
            "最近聴いていない {} 曲 · 毎週月曜に更新",
            "{} 首最近沒聽過的歌 · 每週一更新",
            "{} 首最近没听过的歌 · 每周一更新",
        ],
    ),
    (
        "Last two weeks, up to 3 songs each · B opens the release",
        [
            "過去2週間、各リリース最大3曲 · B でリリースを開く",
            "最近兩週，每張最多 3 首 · 按 B 開啟該發行",
            "最近两周，每张最多 3 首 · 按 B 打开该发行",
        ],
    ),
    (
        "{} popular releases, last two weeks",
        [
            "過去2週間の人気リリース {} 件",
            "最近兩週的 {} 張熱門新作",
            "最近两周的 {} 张热门新作",
        ],
    ),
    (
        "Spotify doesn't know your top artists yet; play some music first",
        [
            "Spotify がまだトップアーティストを把握していません。まず何か聴いてください",
            "Spotify 還不知道你的熱門藝人，先聽點音樂吧",
            "Spotify 还不知道你的热门艺人，先听点音乐吧",
        ],
    ),
    ("1 song", ["1 曲", "1 首歌", "1 首歌"]),
    ("{} songs", ["{} 曲", "{} 首歌", "{} 首歌"]),
    (
        "\"{}\" already has all of those songs",
        [
            "「{}」にはすでに全曲入っています",
            "「{}」已包含所有這些歌曲",
            "“{}”已包含所有这些歌曲",
        ],
    ),
    (
        "Added {} to \"{}\"",
        [
            "{} を「{}」に追加しました",
            "已將 {} 加入「{}」",
            "已将 {} 加入“{}”",
        ],
    ),
    (
        "Created \"{}\" with {}",
        [
            "「{}」を作成しました（{}）",
            "已建立「{}」，共 {}",
            "已创建“{}”，共 {}",
        ],
    ),
    ("volume {}%", ["音量 {}%", "音量 {}%", "音量 {}%"]),
    ("volume fixed", ["音量固定", "音量固定", "音量固定"]),
    (
        "Devices · enter to switch",
        [
            "デバイス · Enter で切り替え",
            "裝置 · 按 Enter 切換",
            "设备 · 按 Enter 切换",
        ],
    ),
    ("Saving…", ["保存中…", "儲存中…", "保存中…"]),
    (
        "Loading your plays…",
        [
            "再生履歴を読み込み中…",
            "正在載入播放紀錄…",
            "正在加载播放记录…",
        ],
    ),
    (
        "{}: {} songs, {}",
        ["{}: {} 曲、{}", "{}：{} 首歌，{}", "{}：{} 首歌，{}"],
    ),
    (
        "irie's record starts {}",
        [
            "irie の記録は {} から",
            "irie 的紀錄從 {} 開始",
            "irie 的记录从 {} 开始",
        ],
    ),
    (
        "Give the playlist a name",
        [
            "プレイリスト名を入力してください",
            "請為播放清單命名",
            "请为歌单命名",
        ],
    ),
    (
        "Adds to your playlist \"{}\"",
        [
            "プレイリスト「{}」に追加します",
            "將加入你的播放清單「{}」",
            "将加入你的歌单“{}”",
        ],
    ),
    (
        "Creates a new private playlist",
        [
            "新しい非公開プレイリストを作成します",
            "將建立新的私人播放清單",
            "将创建新的私密歌单",
        ],
    ),
    (
        "Save what you played · enter to save · esc",
        [
            "再生した曲を保存 · Enter で保存 · Esc",
            "儲存播放過的歌曲 · 按 Enter 儲存 · Esc",
            "保存播放过的歌曲 · 按 Enter 保存 · Esc",
        ],
    ),
    (
        "web player offline",
        [
            "Web プレーヤー オフライン",
            "網頁播放器離線",
            "网页播放器离线",
        ],
    ),
    (
        "♪ {} ready",
        ["♪ {} 準備完了", "♪ {} 已就緒", "♪ {} 已就绪"],
    ),
    (
        "♪ starting {}…",
        ["♪ {} を起動中…", "♪ 正在啟動 {}…", "♪ 正在启动 {}…"],
    ),
    (
        "no active device",
        ["再生中のデバイスなし", "沒有使用中的裝置", "没有活动设备"],
    ),
    ("audiobook", ["オーディオブック", "有聲書", "有声书"]),
    ("podcast", ["ポッドキャスト", "Podcast", "播客"]),
    ("lyrics", ["歌詞", "歌詞", "歌词"]),
    (
        "Now Playing · {}",
        ["再生中 · {}", "正在播放 · {}", "正在播放 · {}"],
    ),
    (
        "Nothing playing",
        ["再生していません", "目前沒有播放", "当前没有播放"],
    ),
    (
        "Pick something from Library ({}), Podcasts ({}) or Search (/).",
        [
            "ライブラリ（{}）、ポッドキャスト（{}）、検索（/）から選んでください。",
            "從音樂庫（{}）、Podcast（{}）或搜尋（/）挑選內容。",
            "从音乐库（{}）、播客（{}）或搜索（/）挑选内容。",
        ],
    ),
    (
        "Playing on another device",
        [
            "別のデバイスで再生中",
            "正在其他裝置上播放",
            "正在其他设备上播放",
        ],
    ),
    (
        "The visualizer reacts to audio played by irie. Press d to listen here.",
        [
            "ビジュアライザーは irie で再生した音に反応します。ここで聴くには d を押してください。",
            "視覺化效果只對 irie 播放的音訊有反應。按 d 在這裡收聽。",
            "可视化效果只对 irie 播放的音频有反应。按 d 在这里收听。",
        ],
    ),
    (
        "♪ playing through irie's web player",
        [
            "♪ irie の Web プレーヤーで再生中",
            "♪ 透過 irie 的網頁播放器播放",
            "♪ 通过 irie 的网页播放器播放",
        ],
    ),
    (
        "Play something to see its lyrics.",
        [
            "何か再生すると歌詞が表示されます。",
            "播放內容即可查看歌詞。",
            "播放内容即可查看歌词。",
        ],
    ),
    ("Loading…", ["読み込み中…", "載入中…", "加载中…"]),
    (
        "Looking for a transcript…",
        [
            "文字起こしを探しています…",
            "正在尋找逐字稿…",
            "正在查找文字稿…",
        ],
    ),
    (
        "Looking up lyrics…",
        ["歌詞を探しています…", "正在搜尋歌詞…", "正在查找歌词…"],
    ),
    (
        "Couldn't reach the lyrics service. Press L twice to retry.",
        [
            "歌詞サービスに接続できませんでした。L を2回押すと再試行します。",
            "無法連線到歌詞服務。按兩次 L 重試。",
            "无法连接歌词服务。按两次 L 重试。",
        ],
    ),
    (
        "transcript: from the podcast",
        [
            "文字起こし: ポッドキャスト提供",
            "逐字稿：來自 Podcast",
            "文字稿：来自播客",
        ],
    ),
    (
        "lyrics: lrclib.net",
        ["歌詞: lrclib.net", "歌詞：lrclib.net", "歌词：lrclib.net"],
    ),
    (
        "(not time-synced)",
        ["（時間同期なし）", "（未與時間同步）", "（未与时间同步）"],
    ),
    (
        "Audiobooks have no transcript. About this book (↑ ↓ to scroll):",
        [
            "オーディオブックには文字起こしがありません。この本について（↑ ↓ でスクロール）:",
            "有聲書沒有逐字稿。關於這本書（↑ ↓ 捲動）：",
            "有声书没有文字稿。关于这本书（↑ ↓ 滚动）：",
        ],
    ),
    (
        "No published transcript. Episode notes (↑ ↓ to scroll):",
        [
            "文字起こしは公開されていません。エピソードの説明（↑ ↓ でスクロール）:",
            "未公開逐字稿。單集說明（↑ ↓ 捲動）：",
            "未公开文字稿。单集说明（↑ ↓ 滚动）：",
        ],
    ),
    (
        "description: Spotify",
        ["説明: Spotify", "簡介：Spotify", "简介：Spotify"],
    ),
    (
        "notes: Spotify",
        ["説明: Spotify", "說明：Spotify", "说明：Spotify"],
    ),
    (
        "♪ Instrumental",
        ["♪ インストゥルメンタル", "♪ 純音樂", "♪ 纯音乐"],
    ),
    (
        "Spotify has no description of this book.",
        [
            "Spotify にこの本の説明はありません。",
            "Spotify 沒有這本書的簡介。",
            "Spotify 没有这本书的简介。",
        ],
    ),
    (
        "No transcript or notes for this episode.",
        [
            "このエピソードには文字起こしも説明もありません。",
            "這一集沒有逐字稿或說明。",
            "这一集没有文字稿或说明。",
        ],
    ),
    (
        "No lyrics found for this track.",
        [
            "この曲の歌詞は見つかりませんでした。",
            "找不到這首歌的歌詞。",
            "找不到这首歌的歌词。",
        ],
    ),
    (
        "Playlists ({})",
        ["プレイリスト（{}）", "播放清單（{}）", "歌单（{}）"],
    ),
    (
        "Enter  open playlist",
        [
            "Enter  プレイリストを開く",
            "Enter  開啟播放清單",
            "Enter  打开歌单",
        ],
    ),
    (
        "P      play playlist",
        [
            "P      プレイリストを再生",
            "P      播放播放清單",
            "P      播放歌单",
        ],
    ),
    (
        "R      refresh",
        ["R      更新", "R      重新整理", "R      刷新"],
    ),
    ("Tracks", ["曲", "歌曲", "歌曲"]),
    (
        "Nothing here.",
        ["何もありません。", "這裡沒有內容。", "这里没有内容。"],
    ),
    ("locked", ["ロック", "已鎖定", "已锁定"]),
    ("played", ["再生済み", "已播放", "已播放"]),
    ("{} left", ["残り {}", "剩餘 {}", "剩余 {}"]),
    ("{} tr", ["{} 曲", "{} 首", "{} 首"]),
    (
        "Popular tracks, then albums",
        [
            "人気曲、続いてアルバム",
            "熱門歌曲，接著是專輯",
            "热门歌曲，然后是专辑",
        ],
    ),
    ("Artist", ["アーティスト", "藝人", "艺人"]),
    (
        "Album / year",
        ["アルバム / 年", "專輯 / 年份", "专辑 / 年份"],
    ),
    ("Episode", ["エピソード", "單集", "单集"]),
    ("Released", ["公開日", "發布日期", "发布日期"]),
    ("Progress", ["進捗", "進度", "进度"]),
    ("Time", ["時間", "時長", "时长"]),
    ("Chapter", ["チャプター", "章節", "章节"]),
    ("Title", ["タイトル", "標題", "标题"]),
    ("Album", ["アルバム", "專輯", "专辑"]),
    ("Search", ["検索", "搜尋", "搜索"]),
    (
        "press / or i to type",
        ["/ または i で入力", "按 / 或 i 輸入", "按 / 或 i 输入"],
    ),
    ("Searching…", ["検索中…", "搜尋中…", "搜索中…"]),
    ("Results", ["結果", "結果", "结果"]),
    ("{} tracks", ["{} 曲", "{} 首", "{} 首"]),
    ("{} eps", ["{} 話", "{} 集", "{} 集"]),
    ("{} ch", ["{} 章", "{} 章", "{} 章"]),
    ("Results ({})", ["結果（{}）", "結果（{}）", "结果（{}）"]),
    ("Now", ["再生中", "正在播放", "正在播放"]),
    (
        "Up next ({})",
        ["次に再生（{}）", "即將播放（{}）", "即将播放（{}）"],
    ),
    ("Profile", ["プロフィール", "個人檔案", "个人资料"]),
    (
        "Top artists · {}",
        ["トップアーティスト · {}", "熱門藝人 · {}", "热门艺人 · {}"],
    ),
    (
        "Top tracks · {} · t to change",
        [
            "トップトラック · {} · t で切り替え",
            "熱門歌曲 · {} · 按 t 切換",
            "热门歌曲 · {} · 按 t 切换",
        ],
    ),
    (
        "Recently played",
        ["最近再生した曲", "最近播放", "最近播放"],
    ),
    ("on {}", ["{} で再生", "在 {}", "在 {}"]),
    (
        "Volume can't be changed",
        ["音量は変更できません", "無法調整音量", "无法调节音量"],
    ),
    ("muted", ["ミュート", "靜音", "静音"]),
    ("Volume", ["音量", "音量", "音量"]),
    // The menu bar.
    ("Play", ["再生", "播放", "播放"]),
    ("Pause", ["一時停止", "暫停", "暂停"]),
    ("Next", ["次へ", "下一首", "下一首"]),
    ("Previous", ["前へ", "上一首", "上一首"]),
    ("Not playing", ["停止中", "未播放", "未播放"]),
    ("shuffle", ["シャッフル", "隨機", "随机"]),
    ("from {}", ["{} から", "來自{}", "来自{}"]),
    (
        "Volume (0-100)",
        ["音量（0〜100）", "音量（0-100）", "音量（0-100）"],
    ),
    (
        "enter to set, esc to cancel",
        [
            "Enter で決定、Esc でキャンセル",
            "按 Enter 設定，Esc 取消",
            "按 Enter 设置，Esc 取消",
        ],
    ),
    (
        "Keys · any key to close",
        [
            "キー操作 · 何かキーを押すと閉じます",
            "按鍵 · 按任意鍵關閉",
            "按键 · 按任意键关闭",
        ],
    ),
    ("track", ["曲", "歌曲", "歌曲"]),
    ("repeat", ["リピート", "重複", "重复"]),
    ("play/pause", ["再生/一時停止", "播放/暫停", "播放/暂停"]),
    ("next/prev", ["次/前", "下一首/上一首", "下一首/上一首"]),
    ("seek", ["シーク", "快轉/倒轉", "快进/快退"]),
    ("volume", ["音量", "音量", "音量"]),
    ("visual", ["表示", "視覺化", "可视化"]),
    ("devices", ["デバイス", "裝置", "设备"]),
    ("play/open", ["再生/開く", "播放/開啟", "播放/打开"]),
    ("play", ["再生", "播放", "播放"]),
    ("queue", ["キューに追加", "加入待播", "加入队列"]),
    (
        "artist/album",
        ["アーティスト/アルバム", "藝人/專輯", "艺人/专辑"],
    ),
    ("new list", ["新しいリスト", "換一份", "换一份"]),
    ("back", ["戻る", "返回", "返回"]),
    ("open", ["開く", "開啟", "打开"]),
    ("play/resume", ["再生/再開", "播放/繼續", "播放/继续"]),
    (
        "play latest",
        ["最新を再生", "播放最新一集", "播放最新一集"],
    ),
    ("continue book", ["続きから", "繼續聽書", "继续听书"]),
    ("refresh", ["更新", "重新整理", "刷新"]),
    ("find", ["探す", "尋找", "查找"]),
    ("play all", ["すべて再生", "全部播放", "全部播放"]),
    (
        "play playlist",
        ["プレイリストを再生", "播放播放清單", "播放歌单"],
    ),
    ("type", ["入力", "輸入", "输入"]),
    (
        "Getting the next song ready…",
        ["次の曲を準備中…", "正在準備下一首…", "正在准备下一首…"],
    ),
    (
        "irie is already open in another window; this one controls it",
        [
            "irie は別のウィンドウで開いています。ここから操作できます",
            "irie 已在另一個視窗開啟；這裡用來控制它",
            "irie 已在另一个窗口打开；这里用来控制它",
        ],
    ),
    (
        "The player moved to irie in another window",
        [
            "プレーヤーは別のウィンドウの irie に移りました",
            "播放器已移到另一個視窗的 irie",
            "播放器已移到另一个窗口的 irie",
        ],
    ),
    (
        "Moving the player to this window…",
        [
            "プレーヤーをこのウィンドウに移しています…",
            "正在將播放器移到這個視窗…",
            "正在将播放器移到这个窗口…",
        ],
    ),
    (
        "The player is in this window now",
        [
            "プレーヤーはこのウィンドウに移りました",
            "播放器現在在這個視窗",
            "播放器现在在这个窗口",
        ],
    ),
    (
        "{} (other window)",
        [
            "{}（別のウィンドウ）",
            "{}（另一個視窗）",
            "{}（另一个窗口）",
        ],
    ),
    (
        "{} (this window)",
        ["{}（このウィンドウ）", "{}（這個視窗）", "{}（这个窗口）"],
    ),
    (
        "Playing from irie in another window",
        [
            "別のウィンドウの irie で再生中",
            "正在另一個視窗的 irie 播放",
            "正在另一个窗口的 irie 播放",
        ],
    ),
    (
        "To see the visualizer here, press d and pick this window.",
        [
            "ここでビジュアライザーを見るには、d を押してこのウィンドウを選んでください。",
            "要在這裡看視覺化效果，請按 d 並選擇這個視窗。",
            "要在这里看可视化效果，请按 d 并选择这个窗口。",
        ],
    ),
    (
        "♥ Added to Liked Songs",
        [
            "♥ お気に入りの曲に追加しました",
            "♥ 已加入已按讚的歌曲",
            "♥ 已添加到已点赞的歌曲",
        ],
    ),
    (
        "Removed from Liked Songs; * adds it back",
        [
            "お気に入りの曲から削除しました。* で元に戻せます",
            "已從已按讚的歌曲移除；按 * 可加回",
            "已从已点赞的歌曲移除；按 * 可加回",
        ],
    ),
    (
        "Spotify can't save this one",
        [
            "これは Spotify に保存できません",
            "Spotify 無法儲存這個項目",
            "Spotify 无法保存这个项目",
        ],
    ),
    (
        "Select or play a song first",
        [
            "先に曲を選ぶか再生してください",
            "請先選擇或播放一首歌",
            "请先选择或播放一首歌",
        ],
    ),
    (
        "{} is already in \"{}\"",
        [
            "{} はすでに「{}」に入っています",
            "{} 已在「{}」中",
            "{} 已在“{}”中",
        ],
    ),
    (
        "You already have a playlist called \"{}\"",
        [
            "「{}」というプレイリストはすでにあります",
            "你已有名為「{}」的播放清單",
            "你已有名为“{}”的歌单",
        ],
    ),
    (
        "Created \"{}\"",
        ["「{}」を作成しました", "已建立「{}」", "已创建“{}”"],
    ),
    (
        "Created \"{}\", but couldn't add the song: {}",
        [
            "「{}」を作成しましたが、曲を追加できませんでした: {}",
            "已建立「{}」，但無法加入歌曲：{}",
            "已创建“{}”，但无法添加歌曲：{}",
        ],
    ),
    ("Name", ["名前", "名稱", "名称"]),
    (
        "Only you can see it",
        ["自分だけに表示されます", "只有你看得到", "只有你能看到"],
    ),
    (
        "New playlist · enter to create · esc",
        [
            "新しいプレイリスト · enter で作成 · esc",
            "新播放清單 · enter 建立 · esc",
            "新歌单 · enter 创建 · esc",
        ],
    ),
    (
        "New playlist…",
        ["新しいプレイリスト…", "新播放清單…", "新歌单…"],
    ),
    (
        "Add {} to · enter · esc",
        [
            "{} の追加先 · enter · esc",
            "將 {} 加入 · enter · esc",
            "将 {} 添加到 · enter · esc",
        ],
    ),
    (
        "add to Liked Songs, or remove",
        [
            "お気に入りの曲に追加 / 削除",
            "加入或移出已按讚的歌曲",
            "加入或移出已点赞的歌曲",
        ],
    ),
    (
        "add to a playlist",
        ["プレイリストに追加", "加入播放清單", "添加到歌单"],
    ),
    (
        "create a playlist",
        ["プレイリストを作成", "建立播放清單", "创建歌单"],
    ),
    ("remove", ["削除", "移除", "移除"]),
    ("move up/down", ["上下に移動", "上移/下移", "上移/下移"]),
    (
        "remove from the queue (Queue)",
        [
            "キューから削除（キュー）",
            "從待播清單移除（待播清單）",
            "从播放队列移除（播放队列）",
        ],
    ),
    (
        "move up / down (Queue)",
        [
            "上 / 下に移動（キュー）",
            "上移 / 下移（待播清單）",
            "上移 / 下移（播放队列）",
        ],
    ),
    (
        "Your queue ({})",
        [
            "あなたのキュー（{}）",
            "你的待播清單（{}）",
            "你的播放队列（{}）",
        ],
    ),
    (
        "Then, from Spotify ({})",
        [
            "その後、Spotify から（{}）",
            "接著由 Spotify 播放（{}）",
            "接着由 Spotify 播放（{}）",
        ],
    ),
    (
        "Removed {}",
        ["{} を削除しました", "已移除 {}", "已移除 {}"],
    ),
    (
        "Removed {}: irie skips it when it comes up",
        [
            "{} を削除しました。順番が来たら irie がスキップします",
            "已移除 {}：輪到時 irie 會跳過",
            "已移除 {}：轮到时 irie 会跳过",
        ],
    ),
    (
        "{} is now in your queue",
        [
            "{} をあなたのキューに移しました",
            "{} 已移到你的待播清單",
            "{} 已移到你的播放队列",
        ],
    ),
    (
        "Spotify keeps this order; K moves a song to your queue",
        [
            "この順番は Spotify が決めています。K であなたのキューに移せます",
            "這個順序由 Spotify 決定；按 K 可移到你的待播清單",
            "此顺序由 Spotify 决定；按 K 可移到你的播放队列",
        ],
    ),
    (
        "Spotify didn't change repeat for this song",
        [
            "Spotify がこの曲のリピートを変更しませんでした",
            "Spotify 沒有變更這首歌的重複播放",
            "Spotify 没有更改这首歌的循环播放",
        ],
    ),
    (
        "Spotify didn't change shuffle for this song",
        [
            "Spotify がこの曲のシャッフルを変更しませんでした",
            "Spotify 沒有變更這首歌的隨機播放",
            "Spotify 没有更改这首歌的随机播放",
        ],
    ),
    (
        "Spotify doesn't allow repeat for what's playing now",
        [
            "再生中の曲では Spotify がリピートを許可していません",
            "Spotify 不允許目前播放的內容重複播放",
            "Spotify 不允许当前播放的内容循环播放",
        ],
    ),
    (
        "Spotify doesn't allow shuffle for what's playing now",
        [
            "再生中の曲では Spotify がシャッフルを許可していません",
            "Spotify 不允許目前播放的內容隨機播放",
            "Spotify 不允许当前播放的内容随机播放",
        ],
    ),
    ("skip to", ["ここまでスキップ", "跳到這首", "跳到这首"]),
    ("switch list", ["リスト切り替え", "切換清單", "切换列表"]),
    ("time range", ["期間", "時間範圍", "时间范围"]),
    (
        "save played songs",
        ["再生した曲を保存", "儲存播放過的歌", "保存播放过的歌"],
    ),
    ("help", ["ヘルプ", "說明", "帮助"]),
    ("quit", ["終了", "離開", "退出"]),
    ("Global", ["全体", "全域", "全局"]),
    ("switch view", ["画面切り替え", "切換畫面", "切换页面"]),
    (
        "play / pause",
        ["再生 / 一時停止", "播放 / 暫停", "播放 / 暂停"],
    ),
    (
        "next / previous track",
        ["次 / 前の曲", "下一首 / 上一首", "下一首 / 上一首"],
    ),
    (
        "seek 10s",
        ["10秒シーク", "快轉/倒轉 10 秒", "快进/快退 10 秒"],
    ),
    ("volume by 5", ["音量 ±5", "音量 ±5", "音量 ±5"]),
    ("volume by 1", ["音量 ±1", "音量 ±1", "音量 ±1"]),
    (
        "type an exact volume",
        ["音量を数値で入力", "輸入精確音量", "输入精确音量"],
    ),
    (
        "shuffle / repeat",
        ["シャッフル / リピート", "隨機 / 重複", "随机 / 重复"],
    ),
    (
        "pick a playback device",
        ["再生デバイスを選ぶ", "選擇播放裝置", "选择播放设备"],
    ),
    (
        "cycle visualizer style",
        [
            "ビジュアライザーを切り替え",
            "切換視覺化樣式",
            "切换可视化样式",
        ],
    ),
    (
        "show lyrics / transcript",
        [
            "歌詞 / 文字起こしを表示",
            "顯示歌詞 / 逐字稿",
            "显示歌词 / 文字稿",
        ],
    ),
    (
        "cycle color theme",
        ["テーマを切り替え", "切換配色主題", "切换配色主题"],
    ),
    (
        "save played songs as a playlist",
        [
            "再生した曲をプレイリストに保存",
            "將播放過的歌存成播放清單",
            "将播放过的歌存为歌单",
        ],
    ),
    ("search", ["検索", "搜尋", "搜索"]),
    ("Lists", ["リスト", "清單", "列表"]),
    ("move", ["移動", "移動", "移动"]),
    ("play / open", ["再生 / 開く", "播放 / 開啟", "播放 / 打开"]),
    (
        "add to queue",
        ["キューに追加", "加入待播清單", "加入播放队列"],
    ),
    (
        "switch list (Profile)",
        [
            "リスト切り替え（プロフィール）",
            "切換清單（個人檔案）",
            "切换列表（个人资料）",
        ],
    ),
    (
        "go to artist / album",
        [
            "アーティスト / アルバムへ",
            "前往藝人 / 專輯",
            "前往艺人 / 专辑",
        ],
    ),
    (
        "play the whole page",
        ["ページ全体を再生", "播放整頁", "播放整页"],
    ),
    ("about", ["概要", "簡介", "简介"]),
    ("transcript", ["文字起こし", "逐字稿", "文字稿"]),
    (
        "No podcasts yet. Follow some in Spotify, or find one with /.",
        [
            "ポッドキャストはまだありません。Spotify でフォローするか / で探してください。",
            "還沒有 Podcast。在 Spotify 追蹤，或按 / 尋找。",
            "还没有播客。在 Spotify 关注，或按 / 查找。",
        ],
    ),
    ("Episodes", ["エピソード", "單集", "单集"]),
    ("Songs", ["曲", "歌曲", "歌曲"]),
    (
        "No audiobooks yet. Save some in Spotify, or find one with /.",
        [
            "オーディオブックはまだありません。Spotify で保存するか / で探してください。",
            "還沒有有聲書。在 Spotify 收藏，或按 / 尋找。",
            "还没有有声书。在 Spotify 收藏，或按 / 查找。",
        ],
    ),
    ("Chapters", ["チャプター", "章節", "章节"]),
    (
        "Enter  open podcast",
        [
            "Enter  ポッドキャストを開く",
            "Enter  開啟 Podcast",
            "Enter  打开播客",
        ],
    ),
    (
        "/      find new podcasts",
        [
            "/      新しいポッドキャストを探す",
            "/      尋找新的 Podcast",
            "/      查找新播客",
        ],
    ),
    (
        "Enter  open a list, then P plays it",
        [
            "Enter  リストを開き、P で再生",
            "Enter  開啟清單，再按 P 播放",
            "Enter  打开列表，再按 P 播放",
        ],
    ),
    (
        "irie makes these from the artists you play. Spotify",
        [
            "irie がよく聴くアーティストから作ります。",
            "irie 依你常聽的藝人產生這些清單。",
            "irie 根据你常听的艺人生成这些列表。",
        ],
    ),
    (
        "doesn't share Discover Weekly with apps like irie.",
        [
            "Spotify は Discover Weekly を外部アプリに公開していません。",
            "Spotify 不向 irie 這類應用提供 Discover Weekly。",
            "Spotify 不向 irie 这类应用提供 Discover Weekly。",
        ],
    ),
    (
        "Enter  open audiobook",
        [
            "Enter  オーディオブックを開く",
            "Enter  開啟有聲書",
            "Enter  打开有声书",
        ],
    ),
    (
        "/      find audiobooks",
        [
            "/      オーディオブックを探す",
            "/      尋找有聲書",
            "/      查找有声书",
        ],
    ),
    (
        "Spotify only plays chapters you've bought or your plan",
        [
            "Spotify で再生できるのは、購入済みかプランに含まれる",
            "Spotify 只播放你已購買或方案包含的章節，",
            "Spotify 只播放你已购买或套餐包含的章节，",
        ],
    ),
    (
        "includes, plus samples. irie marks the rest as locked.",
        [
            "チャプターと試聴のみです。それ以外はロックと表示します。",
            "以及試聽片段。其餘章節 irie 會標示為已鎖定。",
            "以及试听片段。其余章节 irie 会标为已锁定。",
        ],
    ),
    ("username", ["ユーザー名", "使用者名稱", "用户名"]),
    ("plan", ["プラン", "方案", "套餐"]),
    ("country", ["国", "國家/地區", "国家/地区"]),
    ("followers", ["フォロワー", "粉絲", "粉丝"]),
    ("email", ["メール", "電子郵件", "电子邮件"]),
    ("playlists", ["プレイリスト", "播放清單", "歌单"]),
    (
        "liked songs",
        ["お気に入りの曲", "已按讚的歌曲", "已点赞的歌曲"],
    ),
    ("albums", ["アルバム", "專輯", "专辑"]),
    ("shows", ["番組", "節目", "节目"]),
    ("following", ["フォロー中", "追蹤中", "关注中"]),
    ("chapter", ["チャプター", "章節", "章节"]),
    ("episode", ["エピソード", "單集", "单集"]),
    ("artist", ["アーティスト", "藝人", "艺人"]),
    ("album", ["アルバム", "專輯", "专辑"]),
    ("playlist", ["プレイリスト", "播放清單", "歌单"]),
    ("single", ["シングル", "單曲", "单曲"]),
    ("compilation", ["コンピレーション", "合輯", "合辑"]),
    ("show", ["番組", "節目", "节目"]),
    ("collection", ["コレクション", "收藏", "收藏"]),
    ("off", ["オフ", "關閉", "关闭"]),
    ("context", ["すべて", "全部", "全部"]),
    ("Now Playing", ["再生中", "正在播放", "正在播放"]),
    ("Explore", ["発見", "探索", "探索"]),
    ("Library", ["ライブラリ", "音樂庫", "音乐库"]),
    ("Queue", ["キュー", "待播清單", "播放队列"]),
    ("Podcasts", ["ポッドキャスト", "Podcast", "播客"]),
    ("Audiobooks", ["オーディオブック", "有聲書", "有声书"]),
    ("Books", ["本", "有聲書", "有声书"]),
    ("PLAYLIST", ["プレイリスト", "播放清單", "歌单"]),
    ("ALBUM", ["アルバム", "專輯", "专辑"]),
    ("ARTIST", ["アーティスト", "藝人", "艺人"]),
    ("PODCAST", ["ポッドキャスト", "Podcast", "播客"]),
    ("AUDIOBOOK", ["オーディオブック", "有聲書", "有声书"]),
    ("EXPLORE", ["発見", "探索", "探索"]),
    ("From", ["開始", "開始", "开始"]),
    ("To", ["終了", "結束", "结束"]),
    ("Playlist", ["プレイリスト", "播放清單", "歌单"]),
    ("spectrum", ["スペクトラム", "頻譜", "频谱"]),
    ("mirror", ["ミラー", "鏡像", "镜像"]),
    ("oscilloscope", ["オシロスコープ", "示波器", "示波器"]),
    ("cats", ["ねこ", "貓咪", "猫咪"]),
    ("party", ["パーティー", "派對", "派对"]),
    ("dancing", ["ダンス中", "跳舞中", "跳舞中"]),
    ("swaying", ["ゆらゆら", "搖擺中", "摇摆中"]),
    ("listening", ["聞いてる", "聆聽中", "聆听中"]),
    ("reading", ["読書中", "閱讀中", "阅读中"]),
    ("asleep", ["おやすみ中", "睡覺中", "睡觉中"]),
    (
        "Weekly mix",
        ["ウィークリーミックス", "每週合輯", "每周合辑"],
    ),
    (
        "New from your artists",
        [
            "お気に入りアーティストの新曲",
            "你的藝人的新作",
            "你的艺人的新作",
        ],
    ),
    (
        "New on Spotify",
        ["Spotify の新着", "Spotify 新發行", "Spotify 新发行"],
    ),
    ("every Monday", ["毎週月曜", "每週一", "每周一"]),
    ("popular", ["人気", "熱門", "热门"]),
    ("last 4 weeks", ["過去4週間", "最近 4 週", "最近 4 周"]),
    ("last 6 months", ["過去6か月", "最近 6 個月", "最近 6 个月"]),
    ("all time", ["全期間", "所有時間", "所有时间"]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_locales() {
        assert_eq!(Lang::parse("ja_JP.UTF-8"), Some(Lang::Ja));
        assert_eq!(Lang::parse("zh_TW.UTF-8"), Some(Lang::ZhHant));
        assert_eq!(Lang::parse("zh-Hant-HK"), Some(Lang::ZhHant));
        assert_eq!(Lang::parse("zh-Hans"), Some(Lang::ZhHans));
        assert_eq!(Lang::parse("zh_CN"), Some(Lang::ZhHans));
        assert_eq!(Lang::parse("en_US.UTF-8"), Some(Lang::En));
        assert_eq!(Lang::parse("fr_FR"), None);
        assert_eq!(Lang::choose(Some("ja")), Lang::Ja);
    }

    #[test]
    fn fills_in_and_falls_back() {
        set(Lang::Ja);
        assert_eq!(trf("Queued {}", &[&"Zion"]), "Zion をキューに追加しました");
        assert_eq!(tr("not in the table"), "not in the table");
        set(Lang::En);
        assert_eq!(trf("Queued {}", &[&"Zion"]), "Queued Zion");
        assert_eq!(pad("音量", 6), "音量  ");
    }

    /// Every string irie asks for has all three translations, with the same
    /// number of blanks to fill in.
    #[test]
    fn every_string_is_translated() {
        let mut asked = vec![];
        for src in [
            include_str!("app.rs"),
            include_str!("ui.rs"),
            include_str!("explore.rs"),
            include_str!("history.rs"),
        ] {
            let src = src.split("#[cfg(test)]").next().unwrap_or_default();
            for (i, _) in src
                .match_indices("tr(\"")
                .chain(src.match_indices("trf(\""))
            {
                let rest = &src[i..];
                let start = rest.find('"').unwrap() + 1;
                let mut end = start;
                let b = rest.as_bytes();
                while b[end] != b'"' || b[end - 1] == b'\\' {
                    end += 1;
                }
                asked.push(rest[start..end].replace("\\\"", "\""));
            }
        }
        assert!(asked.len() > 100, "found {}", asked.len());
        for s in asked {
            let t = table().get(s.as_str());
            assert!(t.is_some(), "no translation for {s:?}");
        }
        for (en, t) in STRINGS {
            for x in t {
                assert_eq!(x.matches("{}").count(), en.matches("{}").count(), "{en}");
            }
        }
    }
}
