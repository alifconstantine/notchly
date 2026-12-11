//! Localized date, clock, tab, and control strings (i18n-ready across EN, ID, ZH-CN, JA).

use chrono::{DateTime, Datelike, Local, Timelike, Weekday};

use crate::notch::{GlassPreset, NotchTab};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Locale {
    #[default]
    En,
    Id,
    ZhCn,
    Ja,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClockSnapshot {
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub time_hm: String,
    pub time_hms: String,
    pub short_date: String,
    pub full_date: String,
}

impl ClockSnapshot {
    pub fn now(locale: Locale) -> Self {
        Self::from_datetime(Local::now(), locale)
    }

    pub fn from_datetime(dt: DateTime<Local>, locale: Locale) -> Self {
        Self::from_datetime_fmt(dt, locale, true)
    }

    pub fn from_datetime_fmt(dt: DateTime<Local>, locale: Locale, use_24h: bool) -> Self {
        let hour = dt.hour();
        let minute = dt.minute();
        let second = dt.second();
        let weekday = dt.weekday();
        let day = dt.day();
        let month = dt.month();
        let year = dt.year();

        let (short_date, full_date) = match locale {
            Locale::En => (
                format!(
                    "{}, {} {}",
                    short_weekday_en(weekday),
                    day,
                    short_month_en(month)
                ),
                format!(
                    "{}, {} {} {}",
                    full_weekday_en(weekday),
                    day,
                    full_month_en(month),
                    year
                ),
            ),
            Locale::Id => (
                format!(
                    "{}, {} {}",
                    short_weekday_id(weekday),
                    day,
                    short_month_id(month)
                ),
                format!(
                    "{}, {} {} {}",
                    full_weekday_id(weekday),
                    day,
                    full_month_id(month),
                    year
                ),
            ),
            Locale::ZhCn => (
                format!("{}月{}日 {}", month, day, short_weekday_zh(weekday)),
                format!(
                    "{}年{}月{}日 {}",
                    year,
                    month,
                    day,
                    full_weekday_zh(weekday)
                ),
            ),
            Locale::Ja => (
                format!("{}月{}日({})", month, day, short_weekday_ja(weekday)),
                format!(
                    "{}年{}月{}日 {}",
                    year,
                    month,
                    day,
                    full_weekday_ja(weekday)
                ),
            ),
        };

        let (time_hm, time_hms) = if use_24h {
            (
                format!("{hour:02}:{minute:02}"),
                format!("{hour:02}:{minute:02}:{second:02}"),
            )
        } else {
            let (is_pm, h12) = match hour {
                0 => (false, 12),
                1..=11 => (false, hour),
                12 => (true, 12),
                _ => (true, hour - 12),
            };
            let suffix = if is_pm { "PM" } else { "AM" };
            (
                format!("{h12}:{minute:02} {suffix}"),
                format!("{h12}:{minute:02}:{second:02} {suffix}"),
            )
        };

        Self {
            hour,
            minute,
            second,
            time_hm,
            time_hms,
            short_date,
            full_date,
        }
    }

    pub fn ms_until_next_minute(dt: DateTime<Local>) -> u32 {
        let secs_left = 60u32.saturating_sub(dt.second());
        let nanos = dt.timestamp_subsec_nanos().min(999_999_999);
        let sub_ms = nanos / 1_000_000;
        secs_left
            .saturating_mul(1000)
            .saturating_sub(sub_ms)
            .max(50)
    }

    pub fn ms_until_next_second(dt: DateTime<Local>) -> u32 {
        let nanos = dt.timestamp_subsec_nanos().min(999_999_999);
        let sub_ms = nanos / 1_000_000;
        1000u32.saturating_sub(sub_ms).max(30)
    }
}

pub struct UiStrings {
    pub tab_media: &'static str,
    pub tab_controls: &'static str,
    pub tab_system: &'static str,
    pub tab_focus: &'static str,
    pub tab_calendar: &'static str,
    pub tab_notes: &'static str,
    pub tab_clipboard: &'static str,
    pub tab_shelf: &'static str,
    pub nothing_playing: &'static str,
    pub media_hint: &'static str,
    pub volume: &'static str,
    pub brightness: &'static str,
    pub wifi: &'static str,
    pub bluetooth: &'static str,
    pub dark_mode: &'static str,
    pub keep_awake: &'static str,
    pub mic: &'static str,
    pub live_glass: &'static str,
    pub glass_look: &'static str,
    pub preset_frosted: &'static str,
    pub preset_clear: &'static str,
    pub on: &'static str,
    pub off: &'static str,
    pub dark: &'static str,
    pub light: &'static str,
    pub live: &'static str,
    pub wallpaper: &'static str,
    pub cpu: &'static str,
    pub memory: &'static str,
    pub battery: &'static str,
    pub network: &'static str,
    pub disk: &'static str,
    pub charging: &'static str,
    pub on_battery: &'static str,
    pub desktop_power: &'static str,
    pub storage_free: &'static str,
    pub uptime: &'static str,
    pub start: &'static str,
    pub pause: &'static str,
    pub reset: &'static str,
    pub focus_title: &'static str,
    pub mode_focus: &'static str,
    pub mode_countdown: &'static str,
    pub mode_stopwatch: &'static str,
    pub focus_none_today: &'static str,
    pub focus_done_today: &'static str,
    pub today: &'static str,
    pub clipboard_empty: &'static str,
    pub clipboard_hint: &'static str,
    pub shelf_empty: &'static str,
    pub shelf_hint: &'static str,
    pub clear: &'static str,
    pub copied: &'static str,
    pub muted: &'static str,
    pub unavailable: &'static str,
    pub settings: &'static str,
}

pub const fn strings(locale: Locale) -> UiStrings {
    match locale {
        Locale::En => UiStrings {
            tab_media: "Media",
            tab_controls: "Controls",
            tab_system: "System",
            tab_focus: "Focus",
            tab_calendar: "Calendar",
            tab_notes: "Notes",
            tab_clipboard: "Clipboard",
            tab_shelf: "Shelf",
            nothing_playing: "Nothing Playing",
            media_hint: "Play music in Spotify, YouTube, or any app",
            volume: "Volume",
            brightness: "Brightness",
            wifi: "Wi-Fi",
            bluetooth: "Bluetooth",
            dark_mode: "Dark Mode",
            keep_awake: "Keep Awake",
            mic: "Microphone",
            live_glass: "Live Glass",
            glass_look: "Glass",
            preset_frosted: "Frosted",
            preset_clear: "Clear",
            on: "On",
            off: "Off",
            dark: "Dark",
            light: "Light",
            live: "Live",
            wallpaper: "Wallpaper",
            cpu: "CPU",
            memory: "MEMORY",
            battery: "BATTERY",
            network: "NETWORK",
            disk: "DISK",
            charging: "Charging",
            on_battery: "On Battery",
            desktop_power: "AC Power",
            storage_free: "free",
            uptime: "UPTIME",
            start: "Start",
            pause: "Pause",
            reset: "Reset",
            focus_title: "Focus",
            mode_focus: "Focus",
            mode_countdown: "Countdown",
            mode_stopwatch: "Stopwatch",
            focus_none_today: "No focus blocks completed today yet.",
            focus_done_today: "focus blocks completed today",
            today: "TODAY",
            clipboard_empty: "Clipboard history is empty",
            clipboard_hint: "Copy any text to save it here — click an item to copy back",
            shelf_empty: "Drop files here to park them",
            shelf_hint: "Drag files onto the Notch — click to open in Explorer",
            clear: "Clear",
            copied: "Copied",
            muted: "Muted",
            unavailable: "n/a",
            settings: "Settings",
        },
        Locale::Id => UiStrings {
            tab_media: "Media",
            tab_controls: "Kontrol",
            tab_system: "Sistem",
            tab_focus: "Fokus",
            tab_calendar: "Kalender",
            tab_notes: "Catatan",
            tab_clipboard: "Papan Klip",
            tab_shelf: "Rak File",
            nothing_playing: "Tidak Ada Media",
            media_hint: "Putar musik di Spotify, YouTube, atau pemutar lain",
            volume: "Volume",
            brightness: "Kecerahan",
            wifi: "Wi-Fi",
            bluetooth: "Bluetooth",
            dark_mode: "Mode Gelap",
            keep_awake: "Tetap Nyala",
            mic: "Mikrofon",
            live_glass: "Live Glass",
            glass_look: "Kaca",
            preset_frosted: "Frosted",
            preset_clear: "Clear",
            on: "Aktif",
            off: "Mati",
            dark: "Gelap",
            light: "Terang",
            live: "Langsung",
            wallpaper: "Wallpaper",
            cpu: "CPU",
            memory: "MEMORI",
            battery: "BATERAI",
            network: "JARINGAN",
            disk: "DISK",
            charging: "Mengisi",
            on_battery: "Baterai",
            desktop_power: "Listrik AC",
            storage_free: "tersisa",
            uptime: "AKTIF",
            start: "Mulai",
            pause: "Jeda",
            reset: "Reset",
            focus_title: "Fokus",
            mode_focus: "Fokus",
            mode_countdown: "Hitung Mundur",
            mode_stopwatch: "Stopwatch",
            focus_none_today: "Belum ada sesi fokus selesai hari ini.",
            focus_done_today: "sesi fokus selesai hari ini",
            today: "HARI INI",
            clipboard_empty: "Riwayat papan klip kosong",
            clipboard_hint: "Salin teks apa saja — klik item untuk menyalin ulang",
            shelf_empty: "Seret file ke sini untuk disimpan sementara",
            shelf_hint: "Tarik file ke Notch — klik untuk membuka di Explorer",
            clear: "Hapus",
            copied: "Disalin",
            muted: "Bisu",
            unavailable: "t/a",
            settings: "Pengaturan",
        },
        Locale::ZhCn => UiStrings {
            tab_media: "媒体",
            tab_controls: "控制",
            tab_system: "系统",
            tab_focus: "专注",
            tab_calendar: "日历",
            tab_notes: "便签",
            tab_clipboard: "剪贴板",
            tab_shelf: "文件架",
            nothing_playing: "未在播放",
            media_hint: "在 Spotify、浏览器或播放器中播放音乐",
            volume: "音量",
            brightness: "亮度",
            wifi: "Wi-Fi",
            bluetooth: "蓝牙",
            dark_mode: "深色模式",
            keep_awake: "保持唤醒",
            mic: "麦克风",
            live_glass: "实时玻璃",
            glass_look: "玻璃质感",
            preset_frosted: "磨砂",
            preset_clear: "通透",
            on: "开启",
            off: "关闭",
            dark: "深色",
            light: "浅色",
            live: "实时",
            wallpaper: "壁纸",
            cpu: "处理器",
            memory: "内存",
            battery: "电池",
            network: "网络",
            disk: "磁盘",
            charging: "充电中",
            on_battery: "电池供电",
            desktop_power: "交流电源",
            storage_free: "可用",
            uptime: "运行时间",
            start: "开始",
            pause: "暂停",
            reset: "重置",
            focus_title: "专注",
            mode_focus: "专注",
            mode_countdown: "倒计时",
            mode_stopwatch: "秒表",
            focus_none_today: "今天尚未完成专注时段。",
            focus_done_today: "个专注时段已完成",
            today: "今天",
            clipboard_empty: "剪贴板历史为空",
            clipboard_hint: "复制任意文本即可保存，点击条目重新复制",
            shelf_empty: "拖放文件到此处暂存",
            shelf_hint: "拖入文件后点击即可打开",
            clear: "清空",
            copied: "已复制",
            muted: "静音",
            unavailable: "不可用",
            settings: "设置",
        },
        Locale::Ja => UiStrings {
            tab_media: "メディア",
            tab_controls: "コントロール",
            tab_system: "システム",
            tab_focus: "集中",
            tab_calendar: "カレンダー",
            tab_notes: "メモ",
            tab_clipboard: "クリップ",
            tab_shelf: "シェルフ",
            nothing_playing: "再生なし",
            media_hint: "Spotify やブラウザで音楽を再生",
            volume: "音量",
            brightness: "明るさ",
            wifi: "Wi-Fi",
            bluetooth: "Bluetooth",
            dark_mode: "ダーク",
            keep_awake: "スリープ防止",
            mic: "マイク",
            live_glass: "ライブガラス",
            glass_look: "ガラス",
            preset_frosted: "フロスト",
            preset_clear: "クリア",
            on: "オン",
            off: "オフ",
            dark: "ダーク",
            light: "ライト",
            live: "ライブ",
            wallpaper: "壁紙",
            cpu: "CPU",
            memory: "メモリ",
            battery: "バッテリー",
            network: "ネットワーク",
            disk: "ディスク",
            charging: "充電中",
            on_battery: "バッテリー",
            desktop_power: "AC電源",
            storage_free: "空き",
            uptime: "稼働時間",
            start: "開始",
            pause: "一時停止",
            reset: "リセット",
            focus_title: "集中",
            mode_focus: "集中",
            mode_countdown: "タイマー",
            mode_stopwatch: "ストップウォッチ",
            focus_none_today: "今日の集中ブロックはまだありません。",
            focus_done_today: "ブロック完了",
            today: "今日",
            clipboard_empty: "クリップボード履歴は空です",
            clipboard_hint: "テキストをコピーすると保存されます",
            shelf_empty: "ファイルをドロップして一時保管",
            shelf_hint: "クリックでエクスプローラー表示",
            clear: "消去",
            copied: "コピー済",
            muted: "ミュート",
            unavailable: "n/a",
            settings: "設定",
        },
    }
}

pub const fn tab_label(locale: Locale, tab: NotchTab) -> &'static str {
    let s = strings(locale);
    match tab {
        NotchTab::Media => s.tab_media,
        NotchTab::System => s.tab_system,
        NotchTab::Controls => s.tab_controls,
        NotchTab::Focus => s.tab_focus,
        NotchTab::Calendar => s.tab_calendar,
        NotchTab::Notes => s.tab_notes,
        NotchTab::Clipboard => s.tab_clipboard,
        NotchTab::Shelf => s.tab_shelf,
    }
}

pub fn month_year_label(locale: Locale, year: i32, month: u32) -> String {
    match locale {
        Locale::En => format!("{} {year}", full_month_en(month)),
        Locale::Id => format!("{} {year}", full_month_id(month)),
        Locale::ZhCn => format!("{year}年{month}月"),
        Locale::Ja => format!("{year}年{month}月"),
    }
}

pub const fn weekday_initials(locale: Locale) -> [&'static str; 7] {
    match locale {
        Locale::En => ["S", "M", "T", "W", "T", "F", "S"],
        Locale::Id => ["M", "S", "S", "R", "K", "J", "S"],
        Locale::ZhCn => ["日", "一", "二", "三", "四", "五", "六"],
        Locale::Ja => ["日", "月", "火", "水", "木", "金", "土"],
    }
}

pub const fn preset_label(locale: Locale, preset: GlassPreset) -> &'static str {
    let s = strings(locale);
    match preset {
        GlassPreset::Frosted => s.preset_frosted,
        GlassPreset::Clear => s.preset_clear,
    }
}

const fn short_weekday_en(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "Mon",
        Weekday::Tue => "Tue",
        Weekday::Wed => "Wed",
        Weekday::Thu => "Thu",
        Weekday::Fri => "Fri",
        Weekday::Sat => "Sat",
        Weekday::Sun => "Sun",
    }
}

const fn full_weekday_en(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "Monday",
        Weekday::Tue => "Tuesday",
        Weekday::Wed => "Wednesday",
        Weekday::Thu => "Thursday",
        Weekday::Fri => "Friday",
        Weekday::Sat => "Saturday",
        Weekday::Sun => "Sunday",
    }
}

const fn short_month_en(m: u32) -> &'static str {
    match m {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    }
}

const fn full_month_en(m: u32) -> &'static str {
    match m {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        _ => "December",
    }
}

const fn short_weekday_id(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "Sen",
        Weekday::Tue => "Sel",
        Weekday::Wed => "Rab",
        Weekday::Thu => "Kam",
        Weekday::Fri => "Jum",
        Weekday::Sat => "Sab",
        Weekday::Sun => "Min",
    }
}

const fn full_weekday_id(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "Senin",
        Weekday::Tue => "Selasa",
        Weekday::Wed => "Rabu",
        Weekday::Thu => "Kamis",
        Weekday::Fri => "Jumat",
        Weekday::Sat => "Sabtu",
        Weekday::Sun => "Minggu",
    }
}

const fn short_month_id(m: u32) -> &'static str {
    match m {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "Mei",
        6 => "Jun",
        7 => "Jul",
        8 => "Agu",
        9 => "Sep",
        10 => "Okt",
        11 => "Nov",
        _ => "Des",
    }
}

const fn full_month_id(m: u32) -> &'static str {
    match m {
        1 => "Januari",
        2 => "Februari",
        3 => "Maret",
        4 => "April",
        5 => "Mei",
        6 => "Juni",
        7 => "Juli",
        8 => "Agustus",
        9 => "September",
        10 => "Oktober",
        11 => "November",
        _ => "Desember",
    }
}

const fn short_weekday_zh(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "周一",
        Weekday::Tue => "周二",
        Weekday::Wed => "周三",
        Weekday::Thu => "周四",
        Weekday::Fri => "周五",
        Weekday::Sat => "周六",
        Weekday::Sun => "周日",
    }
}

const fn full_weekday_zh(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "星期一",
        Weekday::Tue => "星期二",
        Weekday::Wed => "星期三",
        Weekday::Thu => "星期四",
        Weekday::Fri => "星期五",
        Weekday::Sat => "星期六",
        Weekday::Sun => "星期日",
    }
}

const fn short_weekday_ja(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "月",
        Weekday::Tue => "火",
        Weekday::Wed => "水",
        Weekday::Thu => "木",
        Weekday::Fri => "金",
        Weekday::Sat => "土",
        Weekday::Sun => "日",
    }
}

const fn full_weekday_ja(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "月曜日",
        Weekday::Tue => "火曜日",
        Weekday::Wed => "水曜日",
        Weekday::Thu => "木曜日",
        Weekday::Fri => "金曜日",
        Weekday::Sat => "土曜日",
        Weekday::Sun => "日曜日",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn formats_dates_across_locales() {
        let dt = Local.with_ymd_and_hms(2026, 12, 11, 10, 35, 9).unwrap();
        let en = ClockSnapshot::from_datetime(dt, Locale::En);
        assert_eq!(en.time_hm, "10:35");
        assert_eq!(en.time_hms, "10:35:09");
        assert_eq!(en.short_date, "Fri, 11 Dec");

        let id = ClockSnapshot::from_datetime(dt, Locale::Id);
        assert_eq!(id.short_date, "Jum, 11 Des");

        let zh = ClockSnapshot::from_datetime(dt, Locale::ZhCn);
        assert_eq!(zh.short_date, "12月11日 周五");

        let ja = ClockSnapshot::from_datetime(dt, Locale::Ja);
        assert_eq!(ja.short_date, "12月11日(金)");
    }
}
