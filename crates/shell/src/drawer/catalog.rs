//! Classification shared by the drawer and the dock. Only the scan workers read PE resources.
use super::{automatic, App, Island, State};
use Island::*;

type Class = (Island, usize);
pub type Classes = std::collections::HashMap<String, Class>;

// Keep the v1.01 ranks in automatic(). Additional products never create implicit pins.
const BRANDS: &[(Island, &str)] = &[
    (DeskCloud, "夸克网盘|quark cloud|quark drive|quarkpan|百度云|onedrive|dropbox|阿里云盘|阿里云|aliyundrive|alipan|迅雷|thunder|xunlei|坚果云|nutstore|icloud|mega|megasync|pikpak|localsend|syncthing|resilio sync|terabox|box drive|filezilla|winscp|123云盘|天翼云盘|移动云盘|微云|weiyun|蓝奏云|腾讯微云|idman|baidunetdisk|google drive|googledrivefs|百度网盘|115生活"),
    (DeskAi, "marvis|马维斯|gemini|antigravity|chatgpt|codex|claude|kiro|t3 code|t3code|openclaw|qclaw|workbuddy|minimax|海螺ai|hailuo|kimi|moonshot|deepseek|doubao|豆包|yuanbao|腾讯元宝|qwen|tongyi|通义千问|千问|wenxin|yiyan|文心一言|文心助手|zhipu|chatglm|智谱清言|智谱|coze|扣子|dify|manus|devin|cursor|windsurf|trae|cline|roo code|roocode|perplexity|grok|notebooklm|ollama|lm studio|lmstudio|cherry studio|cherrystudio|chatbox|jan|anythingllm|msty|poe|copilot|comfyui|midjourney|runway|kling|可灵|jimeng|即梦|vidu|suno|udio|opencode|flow|openai|anthropic|aider|open webui|deepseekchat|chatwise|gpt4all|n8n|langflow|open interpreter|open-interpreter|openhands|autogpt|codebuddy|通义灵码|元宝|纳米ai|秘塔ai|讯飞星火|腾讯ima|ima.copilot|notebook lm|google ai studio|hugging face|stability ai|stable diffusion|豆包电脑版"),
    (DeskGames, "steam|epic|riot|米哈游|mihoyo|hoyoplay|ea|eadesktop|origin|gog|galaxyclient|playnite|playnite.desktopapp|xbox|gamingapp|ubisoftconnect|uplay|rockstar games|rockstar games launcher|堡垒之夜|fortnite|overwatch|守望先锋|魔兽世界|world of warcraft|炉石传说|hearthstone|cs2|绝地求生|三角洲行动|delta force|王者荣耀|星际争霸|gta5|elden ring|艾尔登法环|米哈游启动器|steamapps"),
    (DeskMedia, "bilibili|potplayer|capcut|酷我|kuwo|kwmusic|网易云|spotify|apple music|applemusic|itunes|foobar2000|potplayermini64|vlc|mpv|b站|剪映专业版|premiere|davinci|resolve|obs|obs64|obs32|ffmpeg|audacity|audition|after effects|afterfx|final cut|handbrake|kmplayer|爱剪辑|腾讯影音|酷狗音乐|芒果tv|mgtv|迅雷影音|网易云音乐|youtube|netflix|tidal|musicbee|aimp|wmplayer|mpc-hc64|mpc-hc|plex|快手|kuaishou|splayer"),
    (DeskWeb, "chrome|msedge|edge|firefox|brave|arc|opera|vivaldi|qq浏览器|qqbrowser|夸克|quark|zen|zen browser|360极速|360安全浏览器|360se|360chrome|waterfox|chromium|safari|tor browser|yandex browser|搜狗浏览器|猎豹浏览器|傲游|maxthon|librewolf|uc浏览器"),
    (DeskChat, "telegram|lark|feishu|qq|qqnt|tim|slack|discord|teams|msteams|zoom|腾讯会议|wemeet|wemeetapp|whatsapp|line|signal|skype|webex|飞书会议|钉钉会议|微信会议|钉钉|kook|yy|viber|element|messenger|wechatwork|腾讯qq|腾讯tim|腾讯文档会议|dingtalk|threema"),
    (DeskWork, "vs code|visual studio|code|code-insiders|devenv|vscode|jetbrains|intellij|idea64|pycharm|pycharm64|webstorm|webstorm64|goland|goland64|rustrover|rustrover64|clion|clion64|phpstorm|phpstorm64|rider|rider64|rubymine|rubymine64|datagrip|datagrip64|dataspell|dataspell64|aqua64|writerside|fleet|android studio|studio64|terminal|windowsterminal|wt|powershell|pwsh|cmd|git|git bash|github|github desktop|githubdesktop|gitkraken|docker|postman|insomnia|sublime text|notepad++|notepad|vim|neovim|dbeaver|navicat|putty|winsdk|wps|wpsoffice|et|wpp|金山文档|office|microsoft 365|word|winword|excel|powerpoint|powerpnt|outlook|onenote|access|visio|project|libreoffice|acrobat|pdfgear|notion|obsidian|typora|figma|photoshop|illustrator|indesign|blender|gimp|inkscape|canva|sketch|coreldraw|autocad|everything|powertoys|7-zip|7zfm|7z|winrar|bandizip|snipaste|sharex|utools|listary|geek uninstaller|ditto|rufus|taskmgr|regedit|wallpaper engine"),
];

// Short names such as Jan, Line, Arc, Poe and Udio must not match inside other words.
fn contains(text: &str, key: &str) -> bool {
    if !key.is_ascii() {
        return text.contains(key);
    }
    text.match_indices(key).any(|(i, _)| {
        let word = |b: &u8| b.is_ascii_alphanumeric();
        !text.as_bytes()[..i].last().is_some_and(word) && !text.as_bytes().get(i + key.len()).is_some_and(word)
    })
}

pub(super) fn brand(fields: &[&str]) -> Option<Class> {
    for field in fields.iter().filter(|s| !s.is_empty()) {
        // A specific product (迅雷影音) beats a shorter family name (迅雷).
        let best = BRANDS.iter().flat_map(|&(slot, terms)| terms.split('|').map(move |key| (slot, key))).filter(|(_, key)| contains(field, key)).max_by_key(|(_, key)| key.len());
        if let Some((slot, _)) = best {
            return Some((slot, 20));
        }
    }
    None
}

const ROLES: &[(Island, &str)] = &[
    (DeskAi, "智能体|ai助手|ai 助手|大模型|人工智能|智能助手|ai|agent|agents|aiagent|assistant ai|chatbot|llm|gpt|inference|生成式"),
    (DeskCloud, "网盘|云盘|同步盘|文件传输|cloud storage|cloud drive|file sync|file transfer|sync client|网际快车|download manager"),
    (DeskWeb, "浏览器|browser|web browser|webbrowser"),
    (DeskMedia, "音乐|播放器|视频剪辑|录屏|影音|音频|视频|music|video|audio|player|streaming|podcast|media editor"),
    (DeskGames, "游戏|电竞|games|game|gaming|gamecenter|game launcher|steamapps"),
    (DeskChat, "聊天|即时通讯|会议|协作沟通|messenger|chat|conferencing|meeting|meetings|messaging|voip"),
    (
        DeskWork,
        "办公|开发工具|设计工具|效率|实用工具|编辑器|ide|editor|developer tools|utilities|utility|office suite|productivity|design|spreadsheet|file manager|graphics|compression|debugger|compiler",
    ),
];

pub(super) fn purpose(text: &str) -> Option<Class> {
    let lower = text.to_lowercase();
    // Compound executable names often omit spaces, e.g. NovaBrowser.exe.
    let stem = lower.rsplit(['/', '\\']).next().unwrap_or_default().trim_end_matches(".exe");
    for (suffix, slot) in [
        ("browser", DeskWeb),
        ("aiagent", DeskAi),
        ("aichat", DeskAi),
        ("chatbot", DeskAi),
        ("llm", DeskAi),
        ("cloudsync", DeskCloud),
        ("mediaplayer", DeskMedia),
        ("messenger", DeskChat),
        ("gameclient", DeskGames),
    ] {
        if stem.ends_with(suffix) {
            return Some((slot, 30));
        }
    }
    ROLES.iter().find(|(_, keys)| keys.split('|').any(|k| contains(&lower, k))).map(|(slot, _)| (*slot, 30))
}

fn infer(fields: &[String; 3], target: &str, menu: &str, place: &str) -> Class {
    let [desc, product, company] = fields.each_ref().map(|s| s.to_lowercase());
    // Publisher is weaker evidence than product identity. Avoid matching a user's home folder.
    let folders = |path: &str| {
        path.rsplit(['/', '\\'])
            .take_while(|part| !["users", "appdata", "programs", "program files", "desktop"].iter().any(|k| part.eq_ignore_ascii_case(k)))
            .take(4)
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let path = format!("{} {} {}", folders(target), folders(menu), folders(place));
    brand(&[&product, &desc])
        .or_else(|| purpose(&format!("{product} {desc}")))
        .or_else(|| brand(&[&path]))
        .or_else(|| purpose(&path))
        .or_else(|| brand(&[&company]))
        .or_else(|| purpose(&company))
        .unwrap_or((Apps, 0))
}

fn classify(name: &str, id: &str, exe: &str, menu: &str, place: &str) -> Class {
    let known = automatic(name, id, exe);
    if known.0 != Apps {
        return known;
    }
    let fields = smooth_platform::wins::version_info(exe);
    purpose(id.rsplit(['/', '\\']).next().unwrap_or_default()).unwrap_or_else(|| infer(&fields, exe, menu, place))
}

pub fn scan(apps: &[App]) -> Classes {
    apps.iter().map(|a| (a.id.clone(), classify(&a.name, &a.id, &a.target, &a.menu_path, &a.place))).collect()
}

pub fn running_class(name: &str, exe: &str) -> Class {
    classify(name, exe, exe, "", "")
}

pub(super) fn wallpaper(name: &str, id: &str, target: &str) -> bool {
    [name, id, target].iter().any(|s| {
        let lower = s.trim().to_ascii_lowercase().replace('/', "\\");
        let leaf = lower.rsplit('\\').next().unwrap_or_default();
        let title = leaf.strip_suffix(".lnk").or_else(|| leaf.strip_suffix(".url")).unwrap_or(leaf);
        matches!(lower.as_str(), "steam:431960" | "steam:\\\\rungameid\\431960" | "steam:\\\\run\\431960")
            || matches!(title, "wallpaper engine" | "wallpaper engine：壁纸引擎" | "wallpaper engine: 壁纸引擎" | "wallpaper engine.exe")
            || matches!(leaf, "wallpaper32.exe" | "wallpaper64.exe" | "ui32.exe" | "launcher.exe") && lower.split('\\').any(|p| p == "wallpaper_engine")
    })
}

pub fn wallpaper_pin(st: &State, id: &str) -> bool {
    wallpaper("", id, "") || st.app(id).is_some_and(|a| wallpaper(&a.name, id, &a.target)) || st.shortcuts.iter().any(|s| (s.id == id || s.file == id) && wallpaper(&s.file, id, &s.program))
}

pub fn dock_locked(st: &State, id: &str) -> bool {
    use smooth_core::dedicated::identify;
    wallpaper_pin(st, id)
        || identify(id).is_some()
        || st.app(id).is_some_and(|a| identify(&a.target).is_some() || identify(&a.name).is_some())
        || st.shortcuts.iter().any(|s| (s.id == id || s.file == id) && (identify(&s.program).is_some() || identify(&s.file).is_some()))
        || st.wins.iter().any(|w| {
            st.owner.get(&w.hwnd).is_some_and(|v| v == id)
                && (identify(&w.exe).is_some() || identify(&w.aumid).is_some() || wallpaper(&w.title, &w.aumid, &w.exe))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_dictionary_and_short_names() {
        let mut misses = vec![];
        for &(slot, terms) in BRANDS {
            for name in terms.split('|') {
                let actual = automatic(name, "", "").0;
                if actual != slot {
                    misses.push((name, slot, actual));
                }
            }
        }
        assert!(misses.is_empty(), "{misses:?}");
        for name in ["January", "Baseline", "Arctic", "Poetry", "Studio", "Timeline", "Workflow", "Unrelated"] {
            assert_eq!(automatic(name, "", "").0, Apps, "{name}");
        }
        for (id, target) in [("Tencent.Marvis", ""), ("", r"X:\Tencent\Marvis\Application\1.0\Marvis.exe")] {
            assert_eq!(automatic("app", id, target).0, DeskAi);
        }
    }

    #[test]
    fn unknown_apps_use_metadata_menu_and_install_directory() {
        for (slot, term) in [
            (DeskGames, "Arcade Games"),
            (DeskAi, "智能体工作台"),
            (DeskCloud, "Cloud Storage"),
            (DeskMedia, "Music Player"),
            (DeskWeb, "Web Browser"),
            (DeskChat, "Messaging"),
            (DeskWork, "Developer Tools"),
            (Apps, "Zeta"),
        ] {
            for i in 0..3 {
                let mut fields = [String::new(), String::new(), String::new()];
                fields[i] = term.into();
                assert_eq!(infer(&fields, "app.exe", "", "").0, slot, "{term} {i}");
            }
            let path = format!(r"X:\Programs\{term}\Zeta\app.exe");
            assert_eq!(infer(&Default::default(), &path, "", "").0, slot);
            assert_eq!(infer(&Default::default(), "", &path, "").0, slot);
            assert_eq!(infer(&Default::default(), "", "", &path).0, slot);
        }
    }

    #[test]
    fn wallpaper_never_takes_a_dock_slot_or_removes_unrelated_launchers() {
        for exe in ["wallpaper32.exe", "Wallpaper64.exe", "ui32.exe", "launcher.exe"] {
            assert!(wallpaper("", "", &format!(r"X:\Steam\wallpaper_engine\bin\{exe}")));
            assert!(!wallpaper("", "", &format!(r"X:\Other\{exe}")));
        }
        for id in ["steam://rungameid/431960", "Wallpaper Engine：壁纸引擎", "Wallpaper Engine.lnk"] {
            assert!(wallpaper("", id, ""));
        }
        let mut st = crate::render::demo(true, None, None);
        st.apps = vec![App { id: "old".into(), name: "Wallpaper Engine".into(), ..Default::default() }];
        st.cfg.bar.pins = Some(vec!["steam".into(), "old".into(), "favorite".into()]);
        let kept: Vec<_> = st.pins().iter().filter(|id| !wallpaper_pin(&st, id)).map(String::as_str).collect();
        assert_eq!(kept, ["steam", "favorite"]);
        assert!(!super::super::default_pins(&st).contains(&"old".into()));
        st.tasks = vec![smooth_core::tasks::Task { id: "old".into(), pinned: true, windows: vec![44] }];
        assert!(crate::views::bar::tasks(&st, 1).is_empty());
        assert!(super::super::list(&st, false).iter().any(|(_, row)| row.contains(&"old")));
    }

    #[test]
    fn new_installs_and_manual_overrides_agree_in_both_views() {
        let mut st = crate::render::demo(true, None, None);
        st.apps = vec![App { id: "zeta".into(), name: "Zeta".into(), menu_path: r"Programs\AI Agents\Zeta.lnk".into(), ..Default::default() }];
        st.drawer.installed = scan(&st.apps);
        st.cfg.bar.pins = Some(vec![]);
        for expected in ["AI 软件", "游戏"] {
            let names = super::super::groups(&st);
            assert_eq!(names[super::super::group(&st, &names, "zeta")], expected);
            assert_eq!(super::super::list(&st, false), [(expected.to_owned(), vec!["zeta"])]);
            st.cfg.bar.drawer_groups.insert("zeta".into(), "游戏".into());
        }
    }
}
