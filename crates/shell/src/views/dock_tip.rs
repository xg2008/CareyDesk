//! Descriptions come from the final actions, including temporary media/notification states.
use crate::{
    state::{Act, Menu, Quick, State, What},
    ui::{Spot, Ui},
};
use smooth_compose::painter::{Align, Shared, TextStyle};
use smooth_core::{config::Island, Rect};

fn lines(title: &str, left: &str, right: &str) -> String {
    let title = title.replace(['\r', '\n'], " ");
    let mut text = format!("{}\n左键点击：{left}", title.trim());
    if !right.is_empty() {
        text.push_str("\n右键点击：");
        text.push_str(right);
    }
    text
}

pub(super) fn application(st: &State, id: &str) -> String {
    if id == crate::dock::FOLDERS {
        return lines("文件 · CareyFiles", "切换或收起文件夹窗口", "打开系统资源管理器、磁盘工具或关闭全部文件夹窗口");
    }
    let right = if crate::careydesk::is_ai_app_id(st, id) {
        "调整分类、固定/取消固定、开关未读红点、查看项目与对话或退出"
    } else {
        "调整分类、固定/取消固定、开关未读红点或退出"
    };
    lines(&st.app_name(id), "打开、前置或再次点击最小化", right)
}

pub(super) fn bind(st: &State, spot: &mut Spot) {
    // Make the right-click fallback in input.rs explicit for keyboard activation as well.
    if matches!(spot.alt, Act::None) {
        spot.alt = Act::Open(What::Menu(Menu::Bar));
    }
    let right = match &spot.alt {
        Act::Open(What::Menu(Menu::Music | Menu::Bar)) => "打开 CareyDesk 菜单，可设置外观或完全退出",
        Act::Open(What::Menu(Menu::Layout)) => "记住当前屏幕布局或进入布置模式",
        Act::Open(What::Menu(Menu::Files)) => "打开系统资源管理器或选择磁盘工具",
        Act::Open(What::Menu(Menu::Cloud)) => "刷新云盘列表并查看安装状态",
        Act::Open(What::Menu(Menu::Bin)) => "打开菜单，可清空回收站或维护磁盘",
        Act::Open(What::Menu(Menu::Clash)) => "打开快捷菜单或完全退出 CareyClash",
        Act::Url(url) if url == "ms-settings:powersleep" => "打开 Windows 电源与电池设置",
        Act::TrayMenu(_) => "打开托盘菜单，可取消固定",
        _ => "",
    };
    let label = spot.label.as_str();
    let title;
    let (name, left) = match &spot.act {
        Act::Open(What::Menu(Menu::Players)) => ("切换默认音乐播放器", "选择播放器或安装新应用"),
        Act::Open(What::Menu(Menu::Cloud)) => ("云端硬盘", "打开本机云盘或安装更多云盘"),
        Act::Music => ("音乐播放器", "打开或选择默认音乐播放器"),
        Act::CopyCode => ("验证码", "复制验证码"),
        Act::Toggle(What::Player { .. }) => ("音乐播放器", "打开或收起歌词和播放控制"),
        Act::Media(_) => (label, label),
        Act::Drawer => ("应用抽屉", "展开或收起全部分类应用"),
        Act::Arrange(_) => ("一键布局", "应用或还原预设窗口布局"),
        Act::Toggle(What::Search) => ("全局搜索", "按名称、拼音或文档正文搜索"),
        Act::Files if crate::dock::has_folders(st) => {
            spot.tip = Some(application(st, crate::dock::FOLDERS));
            return;
        }
        Act::Files => ("文件管理 · CareyFiles", "打开 CareyFiles"),
        Act::Url(url) if url == "shell:RecycleBinFolder" => {
            title = format!("回收站 · {} 项 · {}", st.bin.count, crate::ui::bytes(st.bin.bytes));
            (title.as_str(), "打开回收站")
        }
        Act::Url(_) => ("通知", "打开输出文件"),
        Act::Toggle(What::Widget(Island::Apps)) => ("更多应用", "查看底栏未显示的应用"),
        Act::Tray(_) => (label, "切换应用窗口或执行托盘操作"),
        Act::Open(What::Quick(Quick::Main)) | Act::Toggle(What::Quick(Quick::Main)) => ("后台托盘", "查看后台应用和快捷设置"),
        Act::Toggle(What::Widget(Island::DeskIme)) => ("输入法", "查看输入状态或切换输入法"),
        Act::Toggle(What::Weather) => ("天气", "查看天气详情"),
        Act::Toggle(What::Quick(Quick::Wifi)) => ("网络", "查看网络连接和可用 Wi-Fi"),
        Act::CareyClash => ("CareyClash 代理", "在图标正上方打开或收起 CareyClash 界面"),
        Act::Toggle(What::Quick(Quick::Sound)) => {
            title = format!("声音 · {}{}", super::bar::percent(st.sound.volume), if st.sound.muted { " · 已静音" } else { "" });
            (title.as_str(), "调整音量或切换音频设备")
        }
        Act::Toggle(What::Quick(Quick::Power)) => {
            let Some(b) = st.battery else { return };
            let state = if b.charging {
                "正在充电"
            } else if b.plugged {
                "已接通电源"
            } else {
                "使用电池"
            };
            title = format!("电池 · {}% · {state}", b.percent);
            (title.as_str(), "查看电量和电源模式")
        }
        Act::Toggle(What::Home) => ("日期与时间", "打开日历、实用工具箱、剪贴板与电源"),
        Act::ReturnDesktop => {
            title = if st.cfg.general.desktop_enabled { format!("回桌面 ({})", st.cfg.general.desktop_key) } else { "回桌面".into() };
            (title.as_str(), "悬停预览当前屏幕，点击回桌面，再点还原")
        }
        _ => return,
    };
    // Keep the temporary notification/lyric local to the tooltip, out of accessibility labels.
    let mut text = lines(name, left, right);
    if matches!(spot.act, Act::Music | Act::Url(_) | Act::Toggle(What::Player { .. })) {
        if let Some(extra) = spot.tip.as_deref().filter(|s| !s.is_empty()) {
            text.push('\n');
            text.push_str(&extra.replace(['\r', '\n'], " "));
        }
    }
    spot.tip = Some(text);
}

const PAD: f32 = 14.;
const GAP: f32 = 4.;

fn font(i: usize) -> (f32, u16) {
    if i == 0 {
        (14., 700)
    } else {
        (12.5, 400)
    }
}

fn rows<'a>(sh: &'a Shared, text: &'a str, width: f32) -> impl Iterator<Item = (&'a str, f32, u16, f32)> + 'a {
    text.lines().enumerate().map(move |(i, line)| {
        let (size, weight) = font(i);
        let h = sh.measure(line, size, weight, Some(width)).1.ceil() + 1.;
        (line, size, weight, h)
    })
}

pub(super) fn size(sh: &Shared, text: &str, max_width: f32) -> (f32, f32) {
    let longest = text
        .lines()
        .enumerate()
        .map(|(i, line)| {
            let (size, weight) = font(i);
            sh.measure(line, size, weight, None).0.ceil()
        })
        .fold(0., f32::max);
    let width = (longest + 3.).min(480.).min((max_width - 2. * PAD).floor()).max(1.);
    let height = rows(sh, text, width).map(|(_, _, _, h)| h + GAP).sum::<f32>() + 20. - GAP;
    (width + 2. * PAD, height)
}

pub(super) fn draw(ui: &Ui, text: &str, area: Rect) {
    let mut content = area.inset(PAD, 10.);
    for (i, (line, size, weight, height)) in rows(ui.p.shared(), text, content.w).enumerate() {
        let color = if i == 0 { ui.c.text } else { ui.c.dim };
        ui.p.text(line, content.cut_top(height), TextStyle { size, weight, color, align: Align::Left, wrap: true });
        content.cut_top(GAP);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_names_and_actions_wrap_without_losing_height() {
        use windows::Win32::System::WinRT::*;
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED).unwrap();
        }
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }).unwrap()
        };
        let gfx = smooth_compose::Gfx::new().unwrap();
        let text = lines(&"后台应用".repeat(10), "打开应用窗口", "调整分类、固定/取消固定、开关未读红点或退出");
        // Measure a genuinely unwrapped baseline. The normal size function caps long titles at 480 DIPs.
        let unwrapped = text
            .lines()
            .enumerate()
            .map(|(i, line)| {
                let (font, weight) = font(i);
                gfx.shared.measure(line, font, weight, None).1.ceil() + 1. + GAP
            })
            .sum::<f32>()
            + 20.
            - GAP;
        for step in 0..=8 {
            let scale = 1. + step as f32 * 0.25;
            let (w, h) = size(&gfx.shared, &text, 480. / scale);
            assert!(w * scale <= 480. && h > unwrapped, "{scale}x {w} x {h}, unwrapped {unwrapped}");
            let mut used = 20.;
            for (line, font, weight, height) in rows(&gfx.shared, &text, w - 2. * PAD) {
                let (width, measured) = gfx.shared.measure(line, font, weight, Some(w - 2. * PAD));
                assert!(width <= w - 2. * PAD + 0.01 && measured < height, "{scale}x: {width} / {w}, {measured} / {height}");
                used += height + GAP;
            }
            assert_eq!(used - GAP, h);

            // Exercise the real DirectWrite layout on each material. Every row must
            // contain foreground ink inside the padding, including the last action.
            use smooth_core::config::{MaterialMode, MaterialTheme};
            let mut st = crate::render::demo(true, None, None);
            st.cfg.bar.material_mode = MaterialMode::Manual(MaterialTheme::ALL[step % 3]);
            let ctx = crate::ui::Ctx { monitor: 1, apps: 0, w: 480. / scale + 16., h: 900. };
            let stride = (w * scale).ceil() as u32;
            let pixels = gfx
                .offscreen(stride, (h * scale).ceil() as u32, scale, |p| {
                    crate::views::draw(&mut Ui::new(p, &st, ctx), &What::Tip(text.clone()));
                })
                .unwrap();
            let dark = crate::tactile3d::palette(st.material()).dark;
            let mut y = 10.;
            for (_, _, _, height) in rows(&gfx.shared, &text, w - 2. * PAD) {
                let row = (y * scale).floor() as u32..((y + height) * scale).ceil() as u32;
                let ink = row
                    .flat_map(|i| ((PAD * scale) as u32..stride - (PAD * scale) as u32).map(move |x| ((i * stride + x) * 4) as usize))
                    .filter(|&i| if dark { pixels[i + 1] > 150 } else { pixels[i + 1] < 130 })
                    .count();
                assert!(ink > 20, "missing text at {y} on {:?} at {scale}x", st.material());
                y += height + GAP;
            }
        }
    }
}
