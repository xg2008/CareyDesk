//! Stable app identities shared by pin migration, window matching and the dedicated pickers.
//! Only use app names, executable/shortcut leaves and package identities. Window titles,
//! arbitrary parent directories and generic words like "music" are not app identities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Music,
    Cloud,
}

pub fn identify(value: &str) -> Option<(Category, &'static str)> {
    let leaf = value.trim().trim_matches('"').rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    let stem = leaf.strip_suffix(".exe").or_else(|| leaf.strip_suffix(".lnk")).unwrap_or(&leaf);
    let family = stem.split_once('!').map_or(stem, |(family, _)| family.split('_').next().unwrap_or(family));
    let key = family.replace([' ', '-', '_', '.'], "");
    let drive = match key.as_str() {
        "115生活" | "115网盘" | "115浏览器" | "115" | "115life" | "life115" | "115life115desktop" | "115115life" | "115chrome" | "115pc" => "115生活",
        "百度网盘" | "百度云管家" | "baidunetdisk" | "baidubaidunetdisk" | "baiduyunguanjia" => "百度网盘",
        "googledrive" | "google云端硬盘" | "googledrivefs" | "googledrivesync" | "googlegoogledrive" => "Google Drive",
        "onedrive" | "microsoftonedrive" | "microsoftskydrivedesktop" | "microsoftskydrive" => "OneDrive",
        "阿里云盘" | "aliyundrive" | "aliyunpan" | "adrive" | "alibabaadrive" => "阿里云盘",
        "夸克网盘" | "quarkclouddrive" | "quarkdrive" | "alibabaquarkclouddrive" => "夸克网盘",
        "dropbox" | "dropboxdropbox" => "Dropbox",
        "坚果云" | "nutstore" | "nutstoreclient" | "nutstorenutstore" => "坚果云",
        "icloud" | "iclouddrive" | "icloudhome" | "appleincicloud" | "9pktq5699m62" => "iCloud",
        "mega" | "megasync" | "megamegasync" => "MEGA",
        "pikpak" | "pikcloudpikpak" => "PikPak",
        "腾讯微云" | "微云" | "微云同步助手" | "weiyun" | "weiyunapp" | "weiyunsync" | "tencentweiyun" => "腾讯微云",
        "nextcloud" | "nextcloudnextclouddesktop" => "Nextcloud",
        _ => "",
    };
    if !drive.is_empty() {
        return Some((Category::Cloud, drive));
    }
    let music = match key.as_str() {
        "网易云音乐" | "cloudmusic" | "neteasecloudmusic" | "neteasemusic" => "网易云音乐",
        "汽水音乐" | "sodamusic" | "bytedancesodamusic" | "comsodamusic" | "qishui" | "qishuimusic" => "汽水音乐",
        "qq音乐" | "qqmusic" | "tencentqqmusic" => "QQ音乐",
        "酷狗" | "酷狗音乐" | "kugou" | "kugoumusic" | "kgmusic" | "xpfd5w2027r92p" => "酷狗音乐",
        "酷我" | "酷我音乐" | "kuwo" | "kuwomusic" | "kwmusic" | "kwmusicui" | "xp8lgqxchw003h" => "酷我音乐",
        "spotify" | "spotifyspotify" | "spotifyabspotifymusic" => "Spotify",
        "applemusic" | "appleincapplemusic" | "9pfhdd62mxs1" => "Apple Music",
        "foobar2000" | "peterpawlowskifoobar2000" => "foobar2000",
        "aimp" | "aimpaimp" | "aimp3" | "aimp4" | "aimp5" => "AIMP",
        "listen1" | "listen1listen1" => "Listen1",
        "洛雪音乐助手" | "lxmusic" | "lxmusicdesktop" | "lyswhutlxmusicdesktop" => "LX Music",
        "musicbee" => "MusicBee",
        "千千静听" | "千千音乐" | "ttplayer" | "ttplayer64" | "qianqianmusic" => "千千静听",
        "咪咕音乐" | "migumusic" => "咪咕音乐",
        "tidal" | "tidalmusic" => "Tidal",
        "youtubemusic" | "youtubemusicdesktopapp" | "ytmdesktop" => "YouTube Music",
        "itunes" | "appleincitunes" => "iTunes",
        _ => return None,
    };
    Some((Category::Music, music))
}

pub fn managed_tray(key: &str) -> bool {
    let app = key.strip_prefix("app:").and_then(|v| v.rsplit_once(':')).map_or(key, |(app, _)| app);
    identify(app).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_music_identities_only() {
        for name in [
            "网易云音乐.lnk",
            r"X:\Programs\CloudMusic.EXE",
            "com.soda.music",
            "Soda Music",
            "qishui.exe",
            "QQ 音乐",
            "酷狗音乐",
            "KwMusicUI.exe",
            "SpotifyAB.SpotifyMusic_xyz!Spotify",
            "AppleInc.AppleMusic_xyz!App",
            "foobar2000",
            "AIMP",
            "Listen 1",
            "lx-music-desktop",
            "MusicBee",
            "千千静听",
            "TTPlayer.exe",
            "咪咕音乐",
            "TIDAL",
            "YouTube Music",
            "iTunes",
        ] {
            assert!(identify(name).is_some(), "{name}");
        }
        for name in [
            "Bilibili",
            "剪映",
            "腾讯视频",
            "爱奇艺",
            "抖音",
            "Premiere",
            "VLC",
            "PotPlayerMini64.exe",
            "mpv",
            "KMPlayer",
            "YouTube",
            "Music",
            "Spotify Helper",
            "QQMusicVideo",
            "MusicBeeConverter",
            r"X:\Spotify\vlc.exe",
            "网易云音乐 - Chrome",
            "Steam",
            "Edge",
            "微信",
            "T3",
        ] {
            assert!(identify(name).is_none(), "{name}");
        }
    }
}
